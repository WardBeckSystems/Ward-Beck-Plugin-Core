// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The shared brushes: colour, gradients and shading as the website's CSS (Cascading Style Sheets) / SVG (Scalable Vector
//! Graphics) draws them, the WBS (Ward-Beck Systems) logo, the screw of the XTM (Ward-Beck XTM console) and the
//! engraving's font.

use crate::egui::epaint::{Mesh, Vertex, WHITE_UV};
use crate::egui::text::{LayoutJob, TextFormat};
use crate::egui::{self, Align2, Color32, Context, FontFamily, FontId, Painter, Pos2, Rect, Stroke, Vec2};
use crate::logo;

pub(super) const INK: u32 = 0xe6eaee;

/// The font every engraving is set in: a bold grotesque metric-compatible with the website's Helvetica / Arial.
const BOLD: &str = "wbs-bold";
static BOLD_FONT_FILE: &[u8] = include_bytes!("../../../fonts/LiberationSans-Bold.ttf");

// ---------------------------------------------------------------------------------------------
// Colour and shading

pub(super) fn colour_of(code: u32) -> Color32 {
    Color32::from_rgb((code >> 16) as u8, (code >> 8) as u8, code as u8)
}

/// A colour with alpha, premultiplied in gamma space as the browser blends it (egui's own `from_rgba_unmultiplied`
/// premultiplies in linear space, which the renderer then blends in gamma: a faint white would come out bright).
pub(super) fn rgba(code: u32, alpha: f32) -> Color32 {
    let alpha = alpha.clamp(0.0, 1.0);
    let premultiply = |channel: u32| ((channel & 0xff) as f32 * alpha).round() as u8;
    Color32::from_rgba_premultiplied(premultiply(code >> 16), premultiply(code >> 8), premultiply(code), (alpha * 255.0).round() as u8)
}

/// Between two (premultiplied) colours.
pub(super) fn mix_colours(from: Color32, to: Color32, fraction: f32) -> Color32 {
    let fraction = fraction.clamp(0.0, 1.0);
    let mix_channel = |from_channel: u8, to_channel: u8| (from_channel as f32 + (to_channel as f32 - from_channel as f32) * fraction).round() as u8;
    Color32::from_rgba_premultiplied(
        mix_channel(from.r(), to.r()),
        mix_channel(from.g(), to.g()),
        mix_channel(from.b(), to.b()),
        mix_channel(from.a(), to.a()),
    )
}

/// A gradient's colour at `position` (stops in order, as the style sheet / vector drawing gives them).
pub(super) fn gradient_at(gradient_stops: &[(f32, Color32)], position: f32) -> Color32 {
    if position <= gradient_stops[0].0 {
        return gradient_stops[0].1;
    }
    for pair in gradient_stops.windows(2) {
        if position <= pair[1].0 {
            return mix_colours(pair[0].1, pair[1].1, (position - pair[0].0) / (pair[1].0 - pair[0].0).max(1e-6));
        }
    }
    gradient_stops[gradient_stops.len() - 1].1
}

pub(super) fn brightness(colour: Color32, factor: f32) -> Color32 {
    let scale_channel = |channel: u8| (channel as f32 * factor).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(scale_channel(colour.r()), scale_channel(colour.g()), scale_channel(colour.b()), colour.a())
}

/// Fills the region inside `outline` (star-shaped round `centre`) with a colour for each point: rings from the centre
/// out to the outline, the colour worked out at every vertex.
pub(super) fn shade(painter: &Painter, centre: Pos2, outline: &[Pos2], rings: usize, colour_at: &dyn Fn(Pos2) -> Color32) {
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex { pos: centre, uv: WHITE_UV, color: colour_at(centre) });
    let outline_count = outline.len() as u32;
    for ring in 1..=rings {
        let fraction = ring as f32 / rings as f32;
        for outline_point in outline {
            let point = centre + (*outline_point - centre) * fraction;
            mesh.vertices.push(Vertex { pos: point, uv: WHITE_UV, color: colour_at(point) });
        }
    }
    for segment in 0..outline_count {
        let next_segment = (segment + 1) % outline_count;
        mesh.add_triangle(0, 1 + segment, 1 + next_segment);
    }
    for ring in 1..rings as u32 {
        let inner_ring_start = 1 + (ring - 1) * outline_count;
        let outer_ring_start = 1 + ring * outline_count;
        for segment in 0..outline_count {
            let next_segment = (segment + 1) % outline_count;
            mesh.add_triangle(inner_ring_start + segment, outer_ring_start + segment, outer_ring_start + next_segment);
            mesh.add_triangle(inner_ring_start + segment, outer_ring_start + next_segment, inner_ring_start + next_segment);
        }
    }
    painter.add(mesh);
}

fn circle_points(centre: Pos2, radius: f32, point_count: usize) -> Vec<Pos2> {
    (0..point_count)
        .map(|step| {
            let angle = step as f32 / point_count as f32 * std::f32::consts::TAU;
            centre + Vec2::new(angle.sin(), -angle.cos()) * radius
        })
        .collect()
}

fn segment_count(radius_pixels: f32) -> usize {
    ((radius_pixels * 1.6) as usize).clamp(24, 160)
}

pub(super) fn shade_circle(painter: &Painter, centre: Pos2, radius: f32, colour_at: &dyn Fn(Pos2) -> Color32) {
    if radius <= 0.0 {
        return;
    }
    shade(painter, centre, &circle_points(centre, radius, segment_count(radius)), ((radius / 2.0) as usize).clamp(6, 40), colour_at);
}

/// A vector drawing's radial gradient (objectBoundingBox, centre at half the box, radius half the box) with its focal
/// point at (`focus_across`, `focus_down`) of the box: the colour at `point` of the circle (`centre`, `radius`).
pub(super) fn focal(point: Pos2, centre: Pos2, radius: f32, focus_across: f32, focus_down: f32, gradient_stops: &[(f32, Color32)]) -> Color32 {
    let focus = Vec2::new((focus_across - 0.5) * 2.0, (focus_down - 0.5) * 2.0);
    let offset = (point - centre) / radius - focus;
    let offset_squared = offset.dot(offset);
    if offset_squared < 1e-9 {
        return gradient_at(gradient_stops, 0.0);
    }
    let focus_along_offset = focus.dot(offset);
    let discriminant = (focus_along_offset * focus_along_offset - offset_squared * (focus.dot(focus) - 1.0)).max(0.0);
    let reach = (-focus_along_offset + discriminant.sqrt()) / offset_squared;
    gradient_at(gradient_stops, if reach > 0.0 { 1.0 / reach } else { 1.0 })
}

/// A style sheet's `radial-gradient(circle at X% Y%, …)` over a square box (`centre`, `radius`): farthest-corner sized.
pub(super) fn css_radial(point: Pos2, centre: Pos2, radius: f32, at: (f32, f32), gradient_stops: &[(f32, Color32)]) -> Color32 {
    let gradient_centre = Pos2::new(centre.x - radius + 2.0 * radius * at.0, centre.y - radius + 2.0 * radius * at.1);
    let corner_across = at.0.max(1.0 - at.0) * 2.0 * radius;
    let corner_down = at.1.max(1.0 - at.1) * 2.0 * radius;
    gradient_at(gradient_stops, (point - gradient_centre).length() / (corner_across * corner_across + corner_down * corner_down).sqrt())
}

/// A soft round shadow: `colour` at the full alpha inside radius less blur, gone at radius plus blur.
pub(super) fn soft_circle(painter: &Painter, centre: Pos2, radius: f32, blur: f32, colour: Color32) {
    let outer = radius + blur;
    shade_circle(painter, centre, outer, &|point| {
        let distance = (point - centre).length();
        let fade = ((outer - distance) / (2.0 * blur).max(1e-3)).clamp(0.0, 1.0);
        colour.gamma_multiply(fade * fade * (3.0 - 2.0 * fade))
    });
}

/// A linear gradient over a rectangle, across (left → right) or down.
pub(super) fn linear_rectangle(painter: &Painter, rectangle: Rect, gradient_stops: &[(f32, Color32)], across: bool) {
    let mut mesh = Mesh::default();
    for (stop_index, (position, colour)) in gradient_stops.iter().enumerate() {
        let (start, end) = if across {
            (
                Pos2::new(rectangle.left() + rectangle.width() * position, rectangle.top()),
                Pos2::new(rectangle.left() + rectangle.width() * position, rectangle.bottom()),
            )
        } else {
            (
                Pos2::new(rectangle.left(), rectangle.top() + rectangle.height() * position),
                Pos2::new(rectangle.right(), rectangle.top() + rectangle.height() * position),
            )
        };
        mesh.vertices.push(Vertex { pos: start, uv: WHITE_UV, color: *colour });
        mesh.vertices.push(Vertex { pos: end, uv: WHITE_UV, color: *colour });
        if stop_index > 0 {
            let vertex_index = (stop_index as u32) * 2;
            mesh.add_triangle(vertex_index - 2, vertex_index - 1, vertex_index);
            mesh.add_triangle(vertex_index - 1, vertex_index + 1, vertex_index);
        }
    }
    painter.add(mesh);
}

/// The WBS logo (lib/wbs-logo.ts, 74 × 21.6 units) through `at`, in `colour`.
pub(super) fn draw_logo(painter: &Painter, at: &dyn Fn((f32, f32)) -> Pos2, colour: Color32) {
    let mut mesh = Mesh::default();
    for (inner_point, outer_point) in logo::INNER.iter().zip(logo::OUTER) {
        mesh.vertices.push(Vertex { pos: at(*inner_point), uv: WHITE_UV, color: colour });
        mesh.vertices.push(Vertex { pos: at(*outer_point), uv: WHITE_UV, color: colour });
    }
    let point_count = logo::INNER.len() as u32;
    for point in 0..point_count {
        let next_point = (point + 1) % point_count;
        mesh.add_triangle(2 * point, 2 * point + 1, 2 * next_point);
        mesh.add_triangle(2 * next_point, 2 * point + 1, 2 * next_point + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
    for letter in logo::LETTERS {
        painter.add(egui::Shape::convex_polygon(letter.iter().map(|corner| at(*corner)).collect(), colour, Stroke::NONE));
    }
}

/// The mini black Robertson cheese head in its aluminium-edged hole (the XTM's `--wbs-screw`, an 18-unit drawing),
/// `size` across on screen.
pub fn robertson(painter: &Painter, centre: Pos2, size: f32) {
    let scale = size / 18.0;
    let rim = [(0.0, colour_of(0xeef0f2)), (0.5, colour_of(0xa9afb5)), (1.0, colour_of(0xd7dbdf))];
    let rim_radius = 8.4 * scale;
    // the rim: a linear gradient corner to corner of its box
    shade_circle(painter, centre, rim_radius, &|point| {
        let position = ((point.x - (centre.x - rim_radius)) + (point.y - (centre.y - rim_radius))) / (4.0 * rim_radius);
        gradient_at(&rim, position)
    });
    painter.circle_filled(centre, 6.9 * scale, colour_of(0x050607));
    let head_radius = 6.0 * scale;
    let head = [(0.0, colour_of(0x4a5056)), (0.6, colour_of(0x1b1e21)), (1.0, colour_of(0x0b0c0d))];
    shade_circle(painter, centre, head_radius, &|point| {
        // objectBoundingBox: (−0.3, −0.35), radius 1.1 of the head's box
        let box_across = (point.x - (centre.x - head_radius)) / (2.0 * head_radius);
        let box_down = (point.y - (centre.y - head_radius)) / (2.0 * head_radius);
        gradient_at(&head, ((box_across + 0.3).powi(2) + (box_down + 0.35).powi(2)).sqrt() / 1.1)
    });
    let (sine, cosine) = 14f32.to_radians().sin_cos();
    let turned = |across: f32, down: f32| centre + Vec2::new(across * cosine - down * sine, across * sine + down * cosine) * scale;
    let half_slot = 1.9;
    painter.add(egui::Shape::convex_polygon(
        vec![turned(-half_slot, -half_slot), turned(half_slot, -half_slot), turned(half_slot, half_slot), turned(-half_slot, half_slot)],
        Color32::BLACK,
        Stroke::NONE,
    ));
    let lit = Stroke::new(0.4 * scale, colour_of(0x5b6268));
    painter.line_segment([turned(half_slot, -1.6), turned(half_slot, half_slot)], lit);
    painter.line_segment([turned(half_slot, half_slot), turned(-1.6, half_slot)], lit);
}

// ---------------------------------------------------------------------------------------------
// Fonts

/// Puts the engraving's font into egui (call from the editor's build closure; `show` calls it too).
pub fn setup(context: &Context) {
    let mut font_definitions = egui::FontDefinitions::default();
    font_definitions.font_data.insert(BOLD.into(), std::sync::Arc::new(egui::FontData::from_static(BOLD_FONT_FILE)));
    font_definitions.families.insert(FontFamily::Name(BOLD.into()), vec![BOLD.into(), "Ubuntu-Light".into()]);
    context.set_fonts(font_definitions);
}

pub(super) fn has_bold(context: &Context) -> bool {
    context.fonts(|fonts| fonts.families().iter().any(|family| *family == FontFamily::Name(BOLD.into())))
}

fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Text centred on `centre` with `spacing` between letters.
pub(super) fn text_at(painter: &Painter, centre: Pos2, text: &str, size: f32, spacing: f32, colour: Color32, align: Align2) -> Rect {
    let job = LayoutJob::single_section(text.to_string(), TextFormat { font_id: bold(size), color: colour, extra_letter_spacing: spacing, ..Default::default() });
    let galley = painter.ctx().fonts(|fonts| fonts.layout_job(job));
    let placed = align.anchor_size(centre, galley.size());
    painter.galley(placed.min, galley, colour);
    placed
}

pub(super) fn text_width(context: &Context, text: &str, size: f32, spacing: f32) -> f32 {
    let job = LayoutJob::single_section(text.to_string(), TextFormat { font_id: bold(size), extra_letter_spacing: spacing, ..Default::default() });
    context.fonts(|fonts| fonts.layout_job(job)).size().x
}

/// a true minus sign, never a hyphen (the style guide)
pub(super) fn minus(text: &str) -> String {
    text.strip_prefix('-').map_or_else(|| text.to_string(), |rest| format!("−{rest}"))
}

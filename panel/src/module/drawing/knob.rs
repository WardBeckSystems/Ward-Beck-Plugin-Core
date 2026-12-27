// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The knobs: turning one (drag, scroll, double-click) and painting it, as on the XTM (Ward-Beck XTM console).

use super::paint::{colour_of, focal, gradient_at, minus, rgba, shade, shade_circle, text_at, INK};
use super::super::layout::{Knob, PanelMillimetres};
use super::super::state::{id_of, put, set, setting, setting_at, travel_of, Bind, Wiring};
use crate::egui::epaint::{Mesh, PathShape, PathStroke, Vertex, WHITE_UV};
use crate::egui::{self, Align2, Color32, Id, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
use crate::map;
use nih_plug::prelude::ParamSetter;

fn angle(knob: &Knob, travel: f32) -> f32 {
    let (start, end) = knob.arc.unwrap_or((-150.0, 150.0));
    (start + (end - start) * travel.clamp(0.0, 1.0)).to_radians()
}

/// [highlight, body, edge] of a cap (the plugin kit's `Cap`, the XTM's CAPS)
fn cap_colours(cap: &str) -> [Color32; 3] {
    match cap {
        "green" => [colour_of(0x34d07d), colour_of(0x169853), colour_of(0x0b5c31)],
        "yellow" => [colour_of(0xffea4d), colour_of(0xe5b800), colour_of(0x9c7a00)],
        "amber" => [colour_of(0xffbf5a), colour_of(0xe88a00), colour_of(0x9c5a00)],
        "red" => [colour_of(0xff664d), colour_of(0xd93218), colour_of(0x871908)],
        "white" => [colour_of(0xffffff), colour_of(0xdce0e4), colour_of(0x9da3a9)],
        _ => [colour_of(0x4d525a), colour_of(0x22252a), colour_of(0x101215)],
    }
}

fn pointer_colour(cap: &str) -> Color32 {
    match cap {
        "yellow" | "amber" | "white" => colour_of(0x181b1e),
        "black" => colour_of(0xf3f5f8),
        _ => Color32::WHITE,
    }
}

const SKIRT: [(f32, u32); 3] = [(0.0, 0x3c4047), (0.65, 0x1d1f23), (1.0, 0x0b0c0e)];

fn skirt_stops() -> [(f32, Color32); 3] {
    SKIRT.map(|(position, code)| (position, colour_of(code)))
}

/// The Elma skirt's ribbed edge (`ribbedEdge`): `rib_count` small rounded ribs round `radius`, grooves `depth` in.
fn ribbed(centre: Pos2, radius: f32, rib_count: usize, depth: f32, turn: f32) -> Vec<Pos2> {
    let point_at = |distance: f32, angle: f32| centre + Vec2::new((angle + turn).sin(), -(angle + turn).cos()) * distance;
    let mut out = Vec::new();
    for rib in 0..rib_count {
        let full_turn = std::f32::consts::TAU;
        let rib_start = rib as f32 / rib_count as f32 * full_turn;
        let rib_end = (rib as f32 + 0.6) / rib_count as f32 * full_turn;
        let groove_end = (rib as f32 + 1.0) / rib_count as f32 * full_turn;
        for step in 0..4 {
            out.push(point_at(radius, rib_start + (rib_end - rib_start) * step as f32 / 4.0));
        }
        // the groove: a quadratic through a control point `2·depth` in
        let groove_start_point = point_at(radius, rib_end);
        let control_point = point_at(radius * (1.0 - 2.0 * depth), (rib_end + groove_end) / 2.0);
        let groove_end_point = point_at(radius, groove_end);
        for step in 0..4 {
            let fraction = step as f32 / 4.0;
            let curve_point = groove_start_point.to_vec2() * (1.0 - fraction) * (1.0 - fraction)
                + control_point.to_vec2() * 2.0 * fraction * (1.0 - fraction)
                + groove_end_point.to_vec2() * fraction * fraction;
            out.push(curve_point.to_pos2());
        }
    }
    out
}

pub(super) fn knob(ui: &mut Ui, setter: &ParamSetter, wiring: &dyn Wiring, panel: &PanelMillimetres, knob_part: &Knob, id: Id) -> Response {
    let centre = panel.at(knob_part.at);
    let radius = panel.pixels(knob_part.diameter / 2.0);
    let bind = wiring.bind(&knob_part.key);
    let hit_size = if knob_part.on_ring { radius * 2.0 } else { radius * 2.3 };
    let response = ui.interact(
        Rect::from_center_size(centre, Vec2::splat(hit_size)),
        id,
        if bind.is_some() { Sense::click_and_drag() } else { Sense::hover() },
    );
    // the setting now (a word switch: its position), and what the knob turns
    let local_id = id_of(&knob_part.key, id);
    let setting_now = match &bind {
        Some(binding) => setting(binding, ui, local_id),
        None => 0f32.clamp(knob_part.minimum.min(knob_part.maximum), knob_part.maximum.max(knob_part.minimum)),
    };
    if let Some(binding) = &bind {
        let drag_travel_id = id.with("t");
        if response.drag_started() {
            ui.ctx().data_mut(|storage| storage.insert_temp(drag_travel_id, travel_of(knob_part, setting_now)));
        }
        if response.dragged() {
            let fine = ui.input(|input| input.modifiers.shift);
            let travel = ui.ctx().data(|storage| storage.get_temp::<f32>(drag_travel_id)).unwrap_or(travel_of(knob_part, setting_now))
                - response.drag_delta().y * if fine { 0.0008 } else { 0.004 };
            let travel = travel.clamp(0.0, 1.0);
            ui.ctx().data_mut(|storage| storage.insert_temp(drag_travel_id, travel));
            let new_setting = setting_at(knob_part, travel);
            if (new_setting - setting_now).abs() > 1e-6 {
                put(binding, ui, setter, local_id, new_setting);
            }
        }
        if response.double_clicked() {
            if let Bind::Param { parameter_pointer, .. } = binding {
                // SAFETY: as `set`
                set(setter, *parameter_pointer, unsafe { parameter_pointer.default_normalized_value() });
            }
        }
        if response.hovered() {
            let scroll = ui.input(|input| input.raw_scroll_delta.y);
            if scroll != 0.0 {
                let new_setting = match knob_part.step {
                    Some(step) if step > 0.0 => {
                        let direction = if knob_part.reverse { -scroll.signum() } else { scroll.signum() };
                        (setting_now + direction * step).clamp(knob_part.minimum.min(knob_part.maximum), knob_part.maximum.max(knob_part.minimum))
                    }
                    _ => setting_at(knob_part, travel_of(knob_part, setting_now) + scroll.signum() * 0.01),
                };
                put(binding, ui, setter, local_id, new_setting);
            }
        }
    }
    let setting_now = match &bind {
        Some(binding) => setting(binding, ui, local_id),
        None => setting_now,
    };
    let travel = travel_of(knob_part, setting_now);
    paint_knob(ui.painter(), panel, knob_part, centre, travel);
    let said = match &bind {
        Some(Bind::Param { parameter_pointer, .. }) => unsafe {
            parameter_pointer.normalized_value_to_string(parameter_pointer.modulated_normalized_value(), true)
        },
        Some(_) => knob_part
            .values
            .as_ref()
            .and_then(|values| values.get(setting_now.round() as usize).cloned())
            .unwrap_or_else(|| format!("{setting_now}")),
        None => "the Audio Tap's (not in the plugin)".into(),
    };
    if map::on() {
        map::note(ui.ctx(), "knob", &knob_part.label, &said, response.rect);
    }
    response.on_hover_text(format!("{}: {said}", knob_part.label))
}

/// The faces that keep their own knobs (as on the XTM, insert-panel.ts OWN_KNOBS: "excep the M402 406", "and 401",
/// the M404's Marconi knobs); every other face turns the barrel Elma.
pub(super) const OWN_KNOB_FACES: [&str; 4] = ["M401", "M402", "M404", "M406"];
thread_local! {
    /// The face being drawn keeps its own knobs (set by `module` for each face).
    pub(super) static OWN_KNOBS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn paint_knob(painter: &Painter, panel: &PanelMillimetres, knob: &Knob, centre: Pos2, travel: f32) {
    let radius = panel.pixels(knob.diameter / 2.0);
    let legend_radius = panel.pixels(knob.scale_radius.unwrap_or(knob.diameter / 2.0 + 3.5));
    let ink = colour_of(INK);
    let direction_of = |angle: f32| Vec2::new(angle.sin(), -angle.cos());
    // ticks and legends
    let tick_count = knob.ticks.unwrap_or(11);
    let (tick_inner, tick_outer) = if knob.scale_radius.is_some() {
        (legend_radius - panel.pixels(2.4), legend_radius - panel.pixels(1.2))
    } else {
        (radius + panel.pixels(0.6), radius + panel.pixels(1.7))
    };
    if tick_count > 1 {
        let tick_stroke = Stroke::new(panel.pixels(0.3), ink);
        for tick in 0..tick_count {
            let direction = direction_of(angle(knob, tick as f32 / (tick_count - 1) as f32));
            painter.line_segment([centre + direction * tick_inner, centre + direction * tick_outer], tick_stroke);
        }
    }
    let font_size = panel.pixels(if knob.small { 2.55 } else { 3.01 });
    for (value, legend) in &knob.scale {
        let direction = direction_of(angle(knob, travel_of(knob, *value)));
        text_at(painter, centre + direction * legend_radius, &minus(legend), font_size, 0.0, ink, Align2::CENTER_CENTER);
    }
    let pointer_angle = angle(knob, travel);
    let pointer_direction = direction_of(pointer_angle);
    let cap = knob.cap.as_deref().unwrap_or("black");
    let [highlight, body, edge] = cap_colours(cap);
    let cap_stops = [(0.0, highlight), (0.65, body), (1.0, edge)];
    let highlight_stroke = Stroke::new(panel.pixels(0.12), rgba(0x5a5f66, 0.5));
    let draw_pointer = |length: f32| {
        painter.add(egui::Shape::LineSegment {
            points: [centre, centre + pointer_direction * radius * length],
            stroke: Stroke::new(panel.pixels(0.45), pointer_colour(cap)),
        });
        painter.circle_filled(centre, panel.pixels(0.225), pointer_colour(cap));
        painter.circle_filled(centre + pointer_direction * radius * length, panel.pixels(0.225), pointer_colour(cap));
    };
    if knob.on_ring {
        shade_circle(painter, centre, radius, &|point| focal(point, centre, radius, 0.35, 0.3, &cap_stops));
        painter.circle_stroke(centre, radius, Stroke::new(panel.pixels(0.2), colour_of(0x0a0b0d)));
        painter.circle_stroke(centre, radius * 0.96, highlight_stroke);
        draw_pointer(0.9);
        return;
    }
    // the shadow under it
    painter.circle_filled(centre + Vec2::new(panel.pixels(0.35), panel.pixels(0.8)), radius + panel.pixels(0.3), rgba(0, 0.28));
    let skirt = skirt_stops();
    if knob.wing {
        // the tabs (the guide's 200-unit knob: tab ±8 at 84 to ±5 at 56), the white pointer on the reading one
        let side = Vec2::new(-pointer_direction.y, pointer_direction.x);
        let wing_stops = [(0.0, colour_of(0x15171a)), (0.35, colour_of(0x3a3d43)), (1.0, colour_of(0x0e0f12))];
        for side_sign in [1.0f32, -1.0] {
            let tab_point = |across: f32, along: f32| centre + pointer_direction * (along * side_sign * radius) + side * (across * radius);
            let tab = [tab_point(-0.118, 1.235), tab_point(0.118, 1.235), tab_point(0.074, 0.824), tab_point(-0.074, 0.824)];
            let mut mesh = Mesh::default();
            for corner in &tab {
                // across the tab: its own across position, left → right
                let across = (*corner - centre).dot(side) / radius;
                mesh.vertices.push(Vertex { pos: *corner, uv: WHITE_UV, color: gradient_at(&wing_stops, (across + 0.118) / 0.236) });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(mesh);
            painter.add(PathShape::closed_line(tab.to_vec(), Stroke::new(panel.pixels(0.2), colour_of(0x090a0c))));
        }
        painter.line_segment(
            [centre + pointer_direction * radius * 0.868, centre + pointer_direction * radius * 1.206],
            Stroke::new(panel.pixels(0.4), colour_of(0xf3f5f8)),
        );
        painter.line_segment(
            [centre - pointer_direction * radius * 0.868, centre - pointer_direction * radius * 1.206],
            Stroke::new(panel.pixels(0.2), colour_of(0x484b52)),
        );
        shade_circle(painter, centre, radius, &|point| focal(point, centre, radius, 0.4, 0.35, &skirt));
        painter.circle_stroke(centre, radius, Stroke::new(panel.pixels(0.3), colour_of(0x08090b)));
        painter.circle_stroke(centre, radius * 0.972, highlight_stroke);
        painter.circle_filled(centre, radius * 0.705, colour_of(0x141619));
        painter.circle_stroke(centre, radius * 0.705, Stroke::new(panel.pixels(0.22), colour_of(0x090a0c)));
        return;
    }
    if !OWN_KNOBS.with(|own_knobs| own_knobs.get()) {
        // the barrel Elma on every knob, its double wing on a gain or a pan (user, 2026-12-14: the plugin
        // needs the Elma style knobs); the M401 / M402 / M404 / M406 faces keep their own, as on the XTM
        let [highlight, body, edge] = cap_colours(cap);
        crate::elma_knob(
            painter,
            centre,
            radius,
            pointer_angle,
            [highlight, body, edge, pointer_colour(cap)],
            crate::is_gain(&knob.key, knob.unit.as_deref().unwrap_or("")),
            panel.pixels(1.0),
        );
        return;
    }
    // the ribbed skirt, turning with the knob (its light too: the gradient is on the turned outline)
    let ribs = ((knob.diameter / 2.0 * 5.0).round() as usize).max(18);
    let outline = ribbed(centre, radius, ribs, 0.06, pointer_angle);
    let (sine, cosine) = pointer_angle.sin_cos();
    shade(painter, centre, &outline, ((radius / 2.0) as usize).clamp(6, 30), &|point| {
        // into the outline's own (unturned) box
        let offset = point - centre;
        let unturned = Pos2::new(centre.x + offset.x * cosine + offset.y * sine, centre.y - offset.x * sine + offset.y * cosine);
        focal(unturned, centre, radius, 0.4, 0.35, &skirt)
    });
    painter.add(PathShape::closed_line(outline, PathStroke::new(panel.pixels(0.3), colour_of(0x08090b))));
    painter.circle_filled(centre, radius * 0.8, colour_of(0x141619));
    painter.circle_stroke(centre, radius * 0.8, Stroke::new(panel.pixels(0.22), colour_of(0x090a0c)));
    shade_circle(painter, centre, radius * 0.68, &|point| focal(point, centre, radius * 0.68, 0.35, 0.3, &cap_stops));
    painter.circle_stroke(centre, radius * 0.68, Stroke::new(panel.pixels(0.2), colour_of(0x0a0b0d)));
    painter.circle_stroke(centre, radius * 0.66, highlight_stroke);
    draw_pointer(0.66);
}

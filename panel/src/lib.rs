// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Ward-Beck module front panels for plugin editors.
//!
//! [`Rack`] (the `module` folder) draws a module's face as the XTM (xtm.wbsps.ca) draws it, from the face.json the XTM (Ward-Beck XTM console) writes
//! beside each plugin crate (its `tools/plugin-faces.mjs`): the module plugins use it. [`Face`] below is the earlier
//! kit, after the concept rack drawing, still used by the plugins that are not a module's (SONIC, the MXL (Media eXchange Layer) bridge).
//!
//! A `Face` module is laid out the way the rack drawing (art/concept-rack-gemini.svg) draws it: along its length
//! `x` (0 at the thumb-screw end … `len` at the WBS (Ward-Beck Systems) badge) and across its width `y` (0 … 159). On screen
//! the module stands upright as it does in the console: the WBS badge at the top, the lettering level.
//! Everything is drawn with egui shapes (no images), so it is sharp at any size.

pub mod check_in;
#[cfg(test)]
mod face_tests;
mod logo;
mod map;
pub mod module;
#[cfg(test)]
mod test_screen;

pub use check_in::{format_of, CheckIn};
pub use module::{robertson, setup, Bind, FaceDefinition, Rack, Wiring};

pub use nih_plug_egui;
pub use nih_plug_egui::egui;
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
use nih_plug::prelude::{BoolParam, Param, ParamSetter};

/// Where the WBS logo on every panel leads.
pub const WARD_BECK_URL: &str = "https://ward-beck.ca";

/// Opens `url` in the default browser (detached; errors ignored).
pub fn open_url(url: &str) {
    use std::process::Command;
    #[cfg(target_os = "windows")]
    let spawn_result = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "macos")]
    let spawn_result = Command::new("open").arg(url).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let spawn_result = Command::new("xdg-open").arg(url).spawn();
    let _ = spawn_result;
}

/// Panel width across the module in drawing units.
pub const WIDTH: f32 = 159.0;

// ---------------------------------------------------------------------------------------------
// Colours (from the rack drawing)

pub mod ink {
    use super::Color32;
    pub const RACK: Color32 = Color32::from_rgb(0x05, 0x05, 0x06);
    pub const LABEL: Color32 = Color32::from_rgb(0xe6, 0xea, 0xee);
    pub const SUB: Color32 = Color32::from_rgb(0xdc, 0xe1, 0xe6);
    pub const TINY: Color32 = Color32::from_rgb(0xcf, 0xd5, 0xdb);
    pub const TICK: Color32 = Color32::from_rgb(0xd5, 0xdb, 0xe0);
    pub const BRAND: Color32 = Color32::from_rgb(0xee, 0xf1, 0xf4);
    pub const DARK: Color32 = Color32::from_rgb(0x11, 0x13, 0x15);
}

/// Knob cap colours (Elma-style caps on the drawing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Green,
    Yellow,
    Amber,
    Red,
    Black,
    White,
}

impl Cap {
    /// (highlight, body, edge, pointer)
    fn colours(self) -> [Color32; 4] {
        let colour_from = Color32::from_rgb;
        match self {
            Cap::Green => [colour_from(0x34, 0xd0, 0x7d), colour_from(0x16, 0x98, 0x53), colour_from(0x0b, 0x5c, 0x31), Color32::WHITE],
            Cap::Yellow => [colour_from(0xff, 0xea, 0x4d), colour_from(0xe5, 0xb8, 0x00), colour_from(0x9c, 0x7a, 0x00), colour_from(0x18, 0x1b, 0x1e)],
            Cap::Amber => [colour_from(0xff, 0xbf, 0x5a), colour_from(0xe8, 0x8a, 0x00), colour_from(0x9c, 0x5a, 0x00), colour_from(0x18, 0x1b, 0x1e)],
            Cap::Red => [colour_from(0xff, 0x66, 0x4d), colour_from(0xd9, 0x32, 0x18), colour_from(0x87, 0x19, 0x08), Color32::WHITE],
            Cap::Black => [colour_from(0x4d, 0x52, 0x5a), colour_from(0x22, 0x25, 0x2a), colour_from(0x10, 0x12, 0x15), colour_from(0xf3, 0xf5, 0xf8)],
            Cap::White => [colour_from(0xff, 0xff, 0xff), colour_from(0xdc, 0xe0, 0xe4), colour_from(0x9d, 0xa3, 0xa9), colour_from(0x18, 0x1b, 0x1e)],
        }
    }
}

/// Push-button cap colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Red,
    White,
}

/// LED colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Led {
    Red,
    Green,
    Amber,
}

impl Led {
    /// (hot centre, body, dark rim)
    fn colours(self) -> [Color32; 3] {
        let colour_from = Color32::from_rgb;
        match self {
            Led::Red => [colour_from(0xff, 0x8a, 0x75), colour_from(0xd4, 0x1e, 0x08), colour_from(0x5e, 0x09, 0x00)],
            Led::Green => [colour_from(0x75, 0xff, 0xad), colour_from(0x12, 0xa8, 0x4e), colour_from(0x05, 0x4a, 0x20)],
            Led::Amber => [colour_from(0xff, 0xe8, 0x75), colour_from(0xd9, 0x9b, 0x00), colour_from(0x66, 0x47, 0x00)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Large,
    Small,
}

/// Where a knob sits on its module, and how big it is: `along` and `across` in drawing units (as `Face::screen_point`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KnobGeometry {
    pub along: f32,
    pub across: f32,
    pub size: Size,
}

/// What a knob looks like: its cap's colour, the `scale` = (normalised position, legend) printed round it, and the
/// number of `ticks` on that scale (under 2: none).
#[derive(Clone, Copy, Debug)]
pub struct KnobStyle<'legends> {
    pub cap: Cap,
    pub scale: &'legends [(f32, &'legends str)],
    pub ticks: usize,
}

/// How a knob is drawn (`Face::dial`): `arc` its travel in degrees from 12 o'clock (the scale's 0 … 1), `wing` the
/// winged outer ring of a concentric switch, `on_ring` the small knob on it, `legend_r` the legends' radius (drawing
/// units: an `on_ring` knob's scale sits outside its ring), `small` the legends a size down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dial {
    pub arc: (f32, f32),
    pub wing: bool,
    pub on_ring: bool,
    pub legend_radius: Option<f32>,
    pub small: bool,
}
impl Default for Dial {
    fn default() -> Self {
        Dial { arc: (-135.0, 135.0), wing: false, on_ring: false, legend_radius: None, small: false }
    }
}

// ---------------------------------------------------------------------------------------------
// Drawing helpers

fn mix_colours(from: Color32, to: Color32, fraction: f32) -> Color32 {
    let fraction = fraction.clamp(0.0, 1.0);
    let mix_channel = |from_channel: u8, to_channel: u8| (from_channel as f32 + (to_channel as f32 - from_channel as f32) * fraction).round() as u8;
    Color32::from_rgba_unmultiplied(mix_channel(from.r(), to.r()), mix_channel(from.g(), to.g()), mix_channel(from.b(), to.b()), mix_channel(from.a(), to.a()))
}

/// A circle filled like an SVG (Scalable Vector Graphics) radial gradient lit from the top left: `stops` run from the
/// highlight (0) to the rim (1).
fn radial(painter: &Painter, centre: Pos2, radius: f32, stops: &[(f32, Color32)], light: Vec2) {
    const RING_COUNT: usize = 18;
    for ring_index in 0..RING_COUNT {
        let ring_fraction = ring_index as f32 / RING_COUNT as f32; // 0 = rim … 1 = centre
        let ring_radius = radius * (1.0 - ring_fraction);
        let position = 1.0 - ring_fraction;
        let mut colour = stops[0].1;
        for stop_pair in stops.windows(2) {
            if position >= stop_pair[0].0 && position <= stop_pair[1].0 {
                colour = mix_colours(stop_pair[0].1, stop_pair[1].1, (position - stop_pair[0].0) / (stop_pair[1].0 - stop_pair[0].0).max(1e-6));
            }
        }
        if position > stops[stops.len() - 1].0 {
            colour = stops[stops.len() - 1].1;
        }
        painter.circle_filled(centre + light * radius * ring_fraction, ring_radius, colour);
    }
}

/// A rectangle with a gradient across it (`along_x` = colour changes left → right on screen).
fn gradient_rectangle(painter: &Painter, rectangle: Rect, stops: &[(f32, Color32)], along_x: bool) {
    let mut mesh = Mesh::default();
    for (stop_index, (position, colour)) in stops.iter().enumerate() {
        let (start, end) = if along_x {
            (Pos2::new(rectangle.left() + rectangle.width() * position, rectangle.top()), Pos2::new(rectangle.left() + rectangle.width() * position, rectangle.bottom()))
        } else {
            (Pos2::new(rectangle.left(), rectangle.top() + rectangle.height() * position), Pos2::new(rectangle.right(), rectangle.top() + rectangle.height() * position))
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

fn shadow(painter: &Painter, centre: Pos2, radius: f32, pixel: f32) {
    for ring_index in 0..5 {
        let alpha = 38 - ring_index * 7;
        painter.circle_filled(centre + Vec2::new(1.0, 2.5) * pixel, radius + ring_index as f32 * 0.9 * pixel, Color32::from_black_alpha(alpha as u8));
    }
}

/// The module plate, darker than the old rack grey: near black (user, 2026-12-14: "a darker black bg").
pub const PLATE: [(f32, (u8, u8, u8)); 4] = [(0.0, (0x1c, 0x1e, 0x21)), (0.06, (0x14, 0x16, 0x18)), (0.94, (0x10, 0x11, 0x13)), (1.0, (0x0a, 0x0b, 0x0c))];

/// Tells if a control turns a gain or a pan (a level up and down): its unit is decibels, or its name says gain, level,
/// volume, pan or balance. Why: those turn on the Elma double wing, as on the XTM (insert-panel.ts `isGain`).
pub fn is_gain(name: &str, unit: &str) -> bool {
    let lower_name = name.to_lowercase();
    unit.trim() == "dB" || ["gain", "level", "vol", "pan", "bal", "makeup", "trim"].iter().any(|gain_word| lower_name.contains(gain_word))
}

/// Paints the barrel Elma knob at `c`, `r` to the rib ends, turned to `a` (radians from 12 o'clock, clockwise), its cap
/// in `cap` = [highlight, body, edge, pointer]; `wings`: the Elma classic-collet double wing of a gain or pan, a square
/// tab each side on the pointer's axis, the white line running out onto the reading one. `px`: screen pixels per
/// drawing pixel (the strokes).
///
/// The XTM's knob, drawn at radius 50 (WebRouter ams81.ts / insert-panel.ts): seven ribs 10 wide through the centre
/// (fourteen rib ends, 25.7° apart) to 50, the barrel 47, a dark ring 41.5, the cap 39, the pointer to 0.78.
/// Why: one knob across Ward-Beck (user, 2026-12-14: "in the vst plugin we need the elma style knobs").
pub fn elma_knob(painter: &Painter, centre: Pos2, radius: f32, angle: f32, cap: [Color32; 4], wings: bool, pixel: f32) {
    let colour_from = Color32::from_rgb;
    let scale = radius / 50.0;
    let direction_of = |turn: f32| Vec2::new(turn.sin(), -turn.cos());
    let pointer_direction = direction_of(angle);
    let side = Vec2::new(-pointer_direction.y, pointer_direction.x);
    shadow(painter, centre, radius, pixel);
    let skirt = [(0.0, colour_from(0x3c, 0x40, 0x47)), (0.65, colour_from(0x1d, 0x1f, 0x23)), (1.0, colour_from(0x0b, 0x0c, 0x0e))];
    if wings {
        let barrel_radius = 47.0 * scale;
        let (wing_half_width, wing_outer, wing_inner) = (barrel_radius * 0.25, barrel_radius * 1.34, barrel_radius * 0.6);
        for wing_sign in [1.0f32, -1.0] {
            let wing_point = |along: f32, across: f32| centre + pointer_direction * (along * wing_sign) + side * across;
            painter.add(egui::Shape::convex_polygon(vec![wing_point(wing_outer, -wing_half_width), wing_point(wing_outer, wing_half_width), wing_point(wing_inner, wing_half_width), wing_point(wing_inner, -wing_half_width)], colour_from(0x26, 0x29, 0x2e), Stroke::new((barrel_radius * 0.05).max(0.8), colour_from(0x8a, 0x8f, 0x96))));
        }
        painter.line_segment([centre + pointer_direction * (wing_outer - barrel_radius * 0.06), centre + pointer_direction * (barrel_radius * 0.86)], Stroke::new(barrel_radius * 0.09, colour_from(0xf4, 0xf4, 0xef)));
    }
    // the barrel, then its ribs over it (as the XTM draws them): fourteen rounded bars from the dark ring out past the
    // barrel, each lit on the side towards the light
    radial(painter, centre, 47.0 * scale, &skirt, Vec2::new(-0.2, -0.3));
    painter.circle_stroke(centre, 47.0 * scale, Stroke::new(0.8 * scale, colour_from(0x0b, 0x0c, 0x0d)));
    for rib_index in 0..14 {
        let turn = angle + rib_index as f32 * std::f32::consts::PI / 7.0;
        let rib_direction = direction_of(turn);
        let rib_side = Vec2::new(-rib_direction.y, rib_direction.x);
        let rib_point = |along: f32, across: f32| centre + rib_direction * (along * scale) + rib_side * (across * scale);
        // lighter towards the top left
        let lit = (0.5 - 0.5 * (turn - (-0.8f32)).cos()).clamp(0.0, 1.0);
        let fill = mix_colours(colour_from(0x4a, 0x4f, 0x57), colour_from(0x1a, 0x1c, 0x20), lit);
        painter.add(egui::Shape::convex_polygon(vec![rib_point(50.0, -3.6), rib_point(50.0, 3.6), rib_point(40.0, 5.0), rib_point(40.0, -5.0)], fill, Stroke::new((0.9 * scale).max(0.6), colour_from(0x06, 0x07, 0x08))));
    }
    // the dark ring, the cap, its light, the pointer
    painter.circle_filled(centre, 41.5 * scale, colour_from(0x0e, 0x0f, 0x11));
    let [highlight, body, edge, pointer] = cap;
    radial(painter, centre, 39.0 * scale, &[(0.0, highlight), (0.6, body), (1.0, edge)], Vec2::new(-0.3, -0.4));
    painter.circle_stroke(centre, 38.0 * scale, Stroke::new(0.9 * scale, Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, 0x30)));
    painter.line_segment([centre + pointer_direction * (7.0 * scale), centre + pointer_direction * (39.0 * scale * 0.92)], Stroke::new((3.2 * scale).max(1.2), pointer));
}

// ---------------------------------------------------------------------------------------------
// The face of one module

/// One module's face on screen.
pub struct Face {
    /// Where the module's top-left corner (WBS end, y = 0 edge) sits on screen.
    pub origin: Pos2,
    /// Screen pixels per drawing unit.
    pub scale: f32,
    /// Module length in drawing units (702 on the rack drawing).
    pub length: f32,
    /// Module width across, in drawing units (159 on the rack drawing).
    pub width: f32,
}

impl Face {
    /// The face for a module of `len` drawing units, fitted to `rect` (upright).
    pub fn fit(area: Rect, length: f32) -> Self {
        Self::fit_size(area, WIDTH, length)
    }

    /// The face for a module `width` × `len` drawing units, fitted to `rect` (upright).
    pub fn fit_size(area: Rect, width: f32, length: f32) -> Self {
        let scale = (area.width() / width).min(area.height() / length);
        let size = Vec2::new(width * scale, length * scale);
        let origin = area.center() - size / 2.0;
        Face { origin, scale, length, width }
    }

    /// Drawing coordinates for a point given the other way: `across` from the left edge, `down` from
    /// the top (the WBS badge end), as the VST (Virtual Studio Technology) suite's layouts (176 × 770) give them.
    pub fn at(&self, across: f32, down: f32) -> (f32, f32) {
        (self.length - down, across)
    }

    /// Screen point for drawing coordinates (x along the module, y across it).
    pub fn screen_point(&self, along: f32, across: f32) -> Pos2 {
        Pos2::new(self.origin.x + across * self.scale, self.origin.y + (self.length - along) * self.scale)
    }

    /// Screen length for a drawing length.
    pub fn screen_length(&self, drawing_length: f32) -> f32 {
        drawing_length * self.scale
    }

    pub fn rectangle(&self) -> Rect {
        Rect::from_min_size(self.origin, Vec2::new(self.width * self.scale, self.length * self.scale))
    }

    /// Anodised panel, silver trims down both long edges, thumb screws at both ends.
    pub fn panel(&self, painter: &Painter, badge: &str) {
        let rectangle = self.rectangle();
        painter.rect_filled(rectangle.expand(self.screen_length(6.0)), 0.0, ink::RACK);
        let colour_from = Color32::from_rgb;
        gradient_rectangle(
            painter,
            rectangle,
            &PLATE.map(|(position, (red, green, blue))| (position, colour_from(red, green, blue))),
            true,
        );
        let trim = [(0.0, Color32::WHITE), (0.45, colour_from(0xd2, 0xd6, 0xda)), (0.55, colour_from(0x9c, 0xa2, 0xa8)), (1.0, colour_from(0xe4, 0xe7, 0xea))];
        let trim_width = self.screen_length(4.5);
        gradient_rectangle(painter, Rect::from_min_size(rectangle.min, Vec2::new(trim_width, rectangle.height())), &trim, true);
        gradient_rectangle(painter, Rect::from_min_size(Pos2::new(rectangle.right() - trim_width, rectangle.top()), Vec2::new(trim_width, rectangle.height())), &trim, true);
        painter.rect_stroke(rectangle, 0.0, Stroke::new(1.0, ink::DARK), egui::StrokeKind::Inside);
        let mid = self.width / 2.0;
        self.screw(painter, 19.0, mid);
        self.screw(painter, self.length - 19.0, mid);
        self.text(painter, self.length - 18.0, self.width * 0.29, "WBS", 13.0, ink::BRAND);
        self.text(painter, self.length - 18.0, self.width * 0.71, badge, 12.5, ink::LABEL);
        self.wbs_logo(painter);
        if map::on() {
            map::note(painter.ctx(), "panel", badge, "", rectangle);
        }
    }

    /// The Ward-Beck Systems logo in the bottom-right corner, beside the bottom thumb screw; a click opens
    /// ward-beck.ca in the browser.
    pub fn wbs_logo(&self, painter: &Painter) {
        let rectangle = self.rectangle();
        let logo_width = self.screen_length(54.0);
        let scale = logo_width / logo::WIDTH;
        let corner = Pos2::new(rectangle.right() - self.screen_length(10.0) - logo_width, rectangle.bottom() - self.screen_length(9.0) - logo::HEIGHT * scale);
        let area = Rect::from_min_size(corner, Vec2::new(logo_width, logo::HEIGHT * scale));
        let context = painter.ctx();
        let (pointer, clicked) = context.input(|input| (input.pointer.hover_pos(), input.pointer.primary_clicked()));
        let hot = pointer.is_some_and(|point| area.expand(self.screen_length(2.0)).contains(point));
        if hot {
            context.set_cursor_icon(egui::CursorIcon::PointingHand);
            if clicked {
                open_url(WARD_BECK_URL);
            }
        }
        let colour = if hot { Color32::WHITE } else { ink::BRAND };
        let at = |(horizontal, vertical): (f32, f32)| Pos2::new(corner.x + horizontal * scale, corner.y + vertical * scale);
        // the frame: a strip between its inner and outer outline
        let mut mesh = Mesh::default();
        for (inner_point, outer_point) in logo::INNER.iter().zip(logo::OUTER) {
            mesh.vertices.push(Vertex { pos: at(*inner_point), uv: WHITE_UV, color: colour });
            mesh.vertices.push(Vertex { pos: at(*outer_point), uv: WHITE_UV, color: colour });
        }
        let point_count = logo::INNER.len() as u32;
        for point_index in 0..point_count {
            let next_index = (point_index + 1) % point_count;
            mesh.add_triangle(2 * point_index, 2 * point_index + 1, 2 * next_index);
            mesh.add_triangle(2 * next_index, 2 * point_index + 1, 2 * next_index + 1);
        }
        painter.add(egui::Shape::mesh(mesh));
        for letter in logo::LETTERS {
            painter.add(egui::Shape::convex_polygon(letter.iter().map(|point| at(*point)).collect(), colour, Stroke::NONE));
        }
    }

    /// A mini black Robertson cheese head in an aluminium-edged hole, as the XTM's modules (`--wbs-screw`): never
    /// Phillips or slotted (Ward-Beck is Canadian). The square recess turned a little, as a driven screw sits.
    pub fn screw(&self, painter: &Painter, along: f32, across: f32) {
        let centre = self.screen_point(along, across);
        let scale = self.screen_length(10.5) / 8.4; // the XTM screw's 18-unit drawing, its rim 8.4
        let colour_from = Color32::from_rgb;
        radial(painter, centre, 8.4 * scale, &[(0.0, colour_from(0xee, 0xf0, 0xf2)), (0.5, colour_from(0xa9, 0xaf, 0xb5)), (1.0, colour_from(0xd7, 0xdb, 0xdf))], Vec2::new(-0.3, -0.3));
        painter.circle_filled(centre, 6.9 * scale, colour_from(0x05, 0x06, 0x07));
        radial(painter, centre, 6.0 * scale, &[(0.0, colour_from(0x4a, 0x50, 0x56)), (0.6, colour_from(0x1b, 0x1e, 0x21)), (1.0, colour_from(0x0b, 0x0c, 0x0d))], Vec2::new(-0.3, -0.35));
        let (sine, cosine) = 14f32.to_radians().sin_cos();
        let rotated = |along_recess: f32, across_recess: f32| centre + Vec2::new(along_recess * cosine - across_recess * sine, along_recess * sine + across_recess * cosine) * scale;
        let half_recess = 1.9;
        painter.add(egui::Shape::convex_polygon(vec![rotated(-half_recess, -half_recess), rotated(half_recess, -half_recess), rotated(half_recess, half_recess), rotated(-half_recess, half_recess)], Color32::BLACK, Stroke::NONE));
        // the lit inner edge of the recess, bottom right
        painter.line_segment([rotated(half_recess, -1.6), rotated(half_recess, half_recess)], Stroke::new(0.4 * scale, colour_from(0x5b, 0x62, 0x68)));
        painter.line_segment([rotated(half_recess, half_recess), rotated(-1.6, half_recess)], Stroke::new(0.4 * scale, colour_from(0x5b, 0x62, 0x68)));
    }

    /// Level lettering centred on (x, y).
    pub fn text(&self, painter: &Painter, along: f32, across: f32, label: &str, size: f32, colour: Color32) {
        let rectangle = painter.text(self.screen_point(along, across), Align2::CENTER_CENTER, label, FontId::proportional(self.screen_length(size)), colour);
        if map::on() {
            map::note(painter.ctx(), "text", label, "", rectangle);
        }
    }

    /// An LED at (x, y); `on` lights it with its glow.
    pub fn led(&self, painter: &Painter, along: f32, across: f32, colour: Led, on: bool) {
        let centre = self.screen_point(along, across);
        let radius = self.screen_length(6.0);
        let [hot, body, rim] = colour.colours();
        if on {
            for ring_index in 0..6 {
                painter.circle_filled(centre, radius * (1.6 + ring_index as f32 * 0.35), Color32::from_rgba_unmultiplied(body.r(), body.g(), body.b(), 40 - ring_index * 6));
            }
            radial(painter, centre, radius, &[(0.0, hot), (0.5, body), (1.0, rim)], Vec2::new(-0.3, -0.3));
        } else {
            radial(painter, centre, radius, &[(0.0, mix_colours(body, Color32::BLACK, 0.55)), (0.6, mix_colours(rim, Color32::BLACK, 0.5)), (1.0, Color32::BLACK)], Vec2::new(-0.3, -0.3));
        }
        painter.circle_stroke(centre, radius, Stroke::new(self.screen_length(1.2), Color32::from_rgb(0x14, 0x16, 0x18)));
        if map::on() {
            map::note(painter.ctx(), "led", &format!("{colour:?}"), if on { "on" } else { "off" }, Rect::from_center_size(centre, Vec2::splat(2.0 * radius)));
        }
    }

    /// A latching push-button bound to a `BoolParam`; pressed in = on.
    #[allow(clippy::too_many_arguments)]
    pub fn push(&self, ui: &mut Ui, setter: &ParamSetter, parameter: &BoolParam, along: f32, across: f32, size: Size, colour: Button) -> Response {
        let centre = self.screen_point(along, across);
        let (ring, cap) = match size {
            Size::Large => (19.5, 17.0),
            Size::Small => (14.0, 11.8),
        };
        let response = ui.interact(Rect::from_center_size(centre, Vec2::splat(self.screen_length(ring * 2.0))), ui.id().with(parameter.name()), Sense::click());
        if response.clicked() {
            setter.begin_set_parameter(parameter);
            setter.set_parameter(parameter, !parameter.value());
            setter.end_set_parameter(parameter);
        }
        let on = parameter.value();
        let painter = ui.painter();
        if !on {
            shadow(painter, centre, self.screen_length(ring), self.scale);
        }
        painter.circle_filled(centre, self.screen_length(ring), ink::DARK);
        let colour_from = Color32::from_rgb;
        let (stops, edge) = match colour {
            Button::Red => (vec![(0.0, colour_from(0xff, 0x6a, 0x52)), (0.65, colour_from(0xdf, 0x33, 0x18)), (1.0, colour_from(0x8b, 0x19, 0x07))], colour_from(0xff, 0x8b, 0x78)),
            Button::White => (vec![(0.0, Color32::WHITE), (0.65, colour_from(0xd5, 0xd9, 0xde)), (1.0, colour_from(0x8c, 0x92, 0x98))], Color32::WHITE),
        };
        // Pressed in: the cap sits lower (smaller, darker, no shadow).
        let (radius, dim) = if on { (self.screen_length(cap) * 0.93, 0.22) } else { (self.screen_length(cap), 0.0) };
        let stops: Vec<(f32, Color32)> = stops.into_iter().map(|(position, colour)| (position, mix_colours(colour, Color32::BLACK, dim))).collect();
        radial(painter, centre, radius, &stops, Vec2::new(-0.3, -0.4));
        painter.circle_stroke(centre, radius, Stroke::new(self.screen_length(0.8), mix_colours(edge, Color32::BLACK, dim)));
        if map::on() {
            map::note(painter.ctx(), "push", parameter.name(), if on { "in" } else { "out" }, response.rect);
        }
        response.on_hover_text(parameter.name())
    }

    /// A bat-handle lever switch bound to a `BoolParam`: down-left = off, up-right = on.
    pub fn lever(&self, ui: &mut Ui, setter: &ParamSetter, parameter: &BoolParam, along: f32, across: f32) -> Response {
        let centre = self.screen_point(along, across);
        let response = ui.interact(Rect::from_center_size(centre, Vec2::splat(self.screen_length(28.0))), ui.id().with(parameter.name()), Sense::click());
        if response.clicked() {
            setter.begin_set_parameter(parameter);
            setter.set_parameter(parameter, !parameter.value());
            setter.end_set_parameter(parameter);
        }
        let painter = ui.painter();
        shadow(painter, centre, self.screen_length(11.0), self.scale);
        painter.circle(centre, self.screen_length(11.0), Color32::from_rgb(0x16, 0x18, 0x1b), Stroke::new(self.screen_length(1.5), Color32::from_rgb(0x6c, 0x74, 0x7c)));
        painter.circle_filled(centre, self.screen_length(6.5), Color32::from_rgb(0xc8, 0xcf, 0xd6));
        let tip = if parameter.value() { Vec2::new(7.0, -7.0) } else { Vec2::new(-7.0, 7.0) } * self.scale;
        painter.line_segment([centre, centre + tip], Stroke::new(self.screen_length(4.0), Color32::from_rgb(0xee, 0xf2, 0xf6)));
        painter.circle_filled(centre + tip, self.screen_length(3.0), Color32::WHITE);
        if map::on() {
            map::note(painter.ctx(), "lever", parameter.name(), if parameter.value() { "on" } else { "off" }, response.rect);
        }
        response.on_hover_text(format!("{}: {}", parameter.name(), if parameter.value() { "on" } else { "off" }))
    }

    /// Interlocked push-buttons (one in at a time), for example COMPRESSION TIE OUT / 1 / 2, at `xs` along y.
    #[allow(clippy::too_many_arguments)]
    pub fn push_radio(&self, ui: &mut Ui, setter: &ParamSetter, params: &[&BoolParam], positions_along: &[f32], across: f32, size: Size, colour: Button) {
        for (pressed_index, (parameter, along)) in params.iter().zip(positions_along).enumerate() {
            let was = parameter.value();
            if self.push(ui, setter, parameter, *along, across, size, colour).clicked() {
                // the one pressed stays in; the others come out
                if !was {
                    for (other_index, other) in params.iter().enumerate() {
                        if other_index != pressed_index && other.value() {
                            setter.begin_set_parameter(*other);
                            setter.set_parameter(*other, false);
                            setter.end_set_parameter(*other);
                        }
                    }
                } else {
                    setter.begin_set_parameter(*parameter);
                    setter.set_parameter(*parameter, true);
                    setter.end_set_parameter(*parameter);
                }
            }
        }
    }

    /// A knob bound to any parameter, placed by `geometry` and dressed by `style`.
    /// Drag up / down to turn (Shift: fine), double-click for the default, scroll to nudge.
    pub fn knob<Parameter: Param>(&self, ui: &mut Ui, setter: &ParamSetter, parameter: &Parameter, geometry: KnobGeometry, style: KnobStyle) -> Response {
        self.dial(ui, setter, parameter, geometry, style, Dial::default())
    }

    /// A knob drawn after the 400-series style guide (2026-12-07, the XTM's docs/DESIGN.md): moulded black Bakelite
    /// lit from the top left, no flutes. Plain: base, stepped bevel (0.8), raised cap (0.68), a white index line from
    /// the centre to the cap's edge. `Dial::wing`: the winged outer ring of a concentric switch, a tapered tab each
    /// side, the white pointer on the reading one, a recessed collar (0.7) for the small knob on it. `Dial::on_ring`:
    /// that small knob, its cap alone (draw it after its ring: it takes the pointer over the ring's middle).
    pub fn dial<Parameter: Param>(
        &self,
        ui: &mut Ui,
        setter: &ParamSetter,
        parameter: &Parameter,
        geometry: KnobGeometry,
        style: KnobStyle,
        options: Dial,
    ) -> Response {
        let KnobGeometry { along, across, size } = geometry;
        let KnobStyle { cap, scale, ticks } = style;
        let centre = self.screen_point(along, across);
        let (skirt, tick_radius, legend_radius, font) = match size {
            Size::Large => (29.0, 32.0, 44.0, 10.0),
            Size::Small => (21.0, 22.0, 32.0, 9.5),
        };
        // the small knob on a ring is its cap: a little over half the ring
        let skirt = if options.on_ring { skirt * 0.523 } else { skirt };
        let (tick_radius, legend_radius) = match options.legend_radius {
            Some(given) => (given - 12.0, given),
            None => (tick_radius, legend_radius),
        };
        let font = if options.small { font * 0.85 } else { font };
        let id = ui.id().with(parameter.name());
        let hit = if options.on_ring { skirt * 2.0 } else { skirt * 2.2 };
        let response = ui.interact(Rect::from_center_size(centre, Vec2::splat(self.screen_length(hit))), id, Sense::click_and_drag());
        let normalised = parameter.modulated_normalized_value();
        if response.drag_started() {
            setter.begin_set_parameter(parameter);
        }
        if response.dragged() {
            let fine = ui.input(|input| input.modifiers.shift);
            let sensitivity = if fine { 0.0008 } else { 0.004 };
            let value = (parameter.unmodulated_normalized_value() - response.drag_delta().y * sensitivity).clamp(0.0, 1.0);
            setter.set_parameter_normalized(parameter, value);
        }
        if response.drag_stopped() {
            setter.end_set_parameter(parameter);
        }
        if response.double_clicked() {
            setter.begin_set_parameter(parameter);
            setter.set_parameter_normalized(parameter, parameter.default_normalized_value());
            setter.end_set_parameter(parameter);
        }
        if response.hovered() {
            let scroll = ui.input(|input| input.raw_scroll_delta.y);
            if scroll != 0.0 {
                setter.begin_set_parameter(parameter);
                // a stepped switch moves one position per notch; a pot 1 %
                let step = parameter.step_count().map_or(0.01, |steps| 1.0 / steps.max(1) as f32);
                let value = (parameter.unmodulated_normalized_value() + scroll.signum() * step).clamp(0.0, 1.0);
                setter.set_parameter_normalized(parameter, value);
                setter.end_set_parameter(parameter);
            }
        }

        let painter = ui.painter();
        let (arc_start, arc_end) = options.arc;
        let angle_of = |travel: f32| (arc_start + (arc_end - arc_start) * travel).to_radians(); // 0 = straight up, clockwise
        let direction_of = |turn: f32| Vec2::new(turn.sin(), -turn.cos());
        // Scale: ticks, then the legends (a true minus sign)
        let tick_stroke = Stroke::new(self.screen_length(1.2), ink::TICK);
        if ticks > 1 {
            for tick_index in 0..ticks {
                let tick_direction = direction_of(angle_of(tick_index as f32 / (ticks - 1) as f32));
                painter.line_segment([centre + tick_direction * self.screen_length(tick_radius), centre + tick_direction * self.screen_length(tick_radius + 5.0)], tick_stroke);
            }
        }
        for (position, legend) in scale {
            let legend = legend.strip_prefix('-').map_or_else(|| legend.to_string(), |digits| format!("−{digits}"));
            painter.text(centre + direction_of(angle_of(*position)) * self.screen_length(legend_radius), Align2::CENTER_CENTER, legend, FontId::proportional(self.screen_length(font)), ink::TINY);
        }
        let colour_from = Color32::from_rgb;
        let angle = angle_of(normalised);
        let pointer_direction = direction_of(angle);
        let radius = self.screen_length(skirt);
        let [highlight, body, edge, pointer] = cap.colours();
        let highlight_stroke = Stroke::new(self.screen_length(0.75), Color32::from_rgba_unmultiplied(0x5a, 0x5f, 0x66, 0x80));
        if options.on_ring {
            radial(painter, centre, radius, &[(0.0, highlight), (0.6, body), (1.0, edge)], Vec2::new(-0.3, -0.4));
            painter.circle_stroke(centre, radius, Stroke::new(self.screen_length(1.5), colour_from(0x0a, 0x0b, 0x0d)));
            painter.circle_stroke(centre, radius * 0.96, highlight_stroke);
            painter.line_segment([centre, centre + pointer_direction * radius * 0.9], Stroke::new(self.screen_length(2.6), pointer));
            if map::on() {
                map::note(painter.ctx(), "knob", parameter.name(), &parameter.to_string(), response.rect);
            }
            return response.on_hover_text(format!("{}: {}", parameter.name(), parameter));
        }
        if !options.wing {
            // the barrel Elma, its double wing on a gain or a pan
            elma_knob(painter, centre, radius, angle, [highlight, body, edge, pointer], is_gain(parameter.name(), parameter.unit()), self.scale);
            if map::on() {
                map::note(painter.ctx(), "knob", parameter.name(), &parameter.to_string(), response.rect);
            }
            return response.on_hover_text(format!("{}: {}", parameter.name(), parameter));
        }
        shadow(painter, centre, radius, self.scale);
        if options.wing {
            // the tabs (the guide's 200-unit knob: skirt 68, a tab ±8 at 84 to ±5 at 56), turned with the ring
            let side = Vec2::new(-pointer_direction.y, pointer_direction.x); // across the tab
            let tab = |direction_sign: f32| {
                let tab_point = |across_tab: f32, along_tab: f32| centre + pointer_direction * (along_tab * direction_sign * radius) + side * (across_tab * radius);
                vec![tab_point(-0.118, 1.235), tab_point(0.118, 1.235), tab_point(0.074, 0.824), tab_point(-0.074, 0.824)]
            };
            for direction_sign in [1.0, -1.0] {
                painter.add(egui::Shape::convex_polygon(tab(direction_sign), colour_from(0x2a, 0x2d, 0x32), Stroke::new(self.screen_length(1.2), colour_from(0x09, 0x0a, 0x0c))));
            }
            painter.line_segment([centre + pointer_direction * radius * 0.868, centre + pointer_direction * radius * 1.206], Stroke::new(self.screen_length(2.2), colour_from(0xf3, 0xf5, 0xf8)));
            painter.line_segment([centre - pointer_direction * radius * 0.868, centre - pointer_direction * radius * 1.206], Stroke::new(self.screen_length(1.2), colour_from(0x48, 0x4b, 0x52)));
        }
        radial(painter, centre, radius, &[(0.0, colour_from(0x3c, 0x40, 0x47)), (0.65, colour_from(0x1d, 0x1f, 0x23)), (1.0, colour_from(0x0b, 0x0c, 0x0e))], Vec2::new(-0.2, -0.3));
        painter.circle_stroke(centre, radius, Stroke::new(self.screen_length(1.5), colour_from(0x08, 0x09, 0x0b)));
        painter.circle_stroke(centre, radius * 0.972, highlight_stroke);
        if options.wing {
            painter.circle_filled(centre, radius * 0.705, colour_from(0x14, 0x16, 0x19));
            painter.circle_stroke(centre, radius * 0.705, Stroke::new(self.screen_length(1.2), colour_from(0x09, 0x0a, 0x0c)));
        } else {
            painter.circle_filled(centre, radius * 0.8, colour_from(0x14, 0x16, 0x19));
            painter.circle_stroke(centre, radius * 0.8, Stroke::new(self.screen_length(1.2), colour_from(0x09, 0x0a, 0x0c)));
            radial(painter, centre, radius * 0.68, &[(0.0, highlight), (0.6, body), (1.0, edge)], Vec2::new(-0.3, -0.4));
            painter.circle_stroke(centre, radius * 0.66, highlight_stroke);
            painter.line_segment([centre, centre + pointer_direction * radius * 0.66], Stroke::new(self.screen_length(2.4), pointer));
        }
        if map::on() {
            map::note(painter.ctx(), "knob", parameter.name(), &parameter.to_string(), response.rect);
        }
        response.on_hover_text(format!("{}: {}", parameter.name(), parameter))
    }

    /// An edgewise VU (Volume Unit) meter (WBS cream face, red from 0 VU) between drawing `bottom_along` … `top_along` at `across`, needle at `vu`
    /// (VU decibels, −20 … +3). The scale runs along the module.
    pub fn edgewise_vu(&self, painter: &Painter, bottom_along: f32, top_along: f32, across: f32, depth: f32, vu: f32) {
        let top_corner = self.screen_point(top_along, across);
        let bottom_corner = self.screen_point(bottom_along, across + depth);
        let outer = Rect::from_two_pos(top_corner, bottom_corner);
        painter.rect_filled(outer, self.screen_length(4.0), ink::DARK);
        let face = outer.shrink(self.screen_length(6.0));
        let colour_from = Color32::from_rgb;
        gradient_rectangle(
            painter,
            face,
            &[(0.0, colour_from(0xd4, 0xbd, 0x7d)), (0.2, colour_from(0xf5, 0xe7, 0xb8)), (0.5, colour_from(0xff, 0xf4, 0xcf)), (0.85, colour_from(0xeb, 0xd7, 0x9c)), (1.0, colour_from(0xbf, 0xa6, 0x63))],
            true,
        );
        // −20 … +3 VU mapped bottom (x0) → top (x1); the arc of a VU is about decibels-linear near 0, log below
        let position_of = |level_decibels: f32| {
            let linear = 10f32.powf(level_decibels / 20.0);
            let fraction = ((linear - 0.1) / (1.4125 - 0.1)).clamp(0.0, 1.0);
            let margin = self.screen_length(9.0);
            face.bottom() - margin - fraction * (face.height() - 2.0 * margin)
        };
        let mid = face.center().x;
        let ink_colour = colour_from(0x2b, 0x23, 0x16);
        let red = colour_from(0xc4, 0x2b, 0x14);
        painter.rect_filled(Rect::from_min_max(Pos2::new(mid - self.screen_length(2.0), position_of(3.0)), Pos2::new(mid + self.screen_length(2.0), position_of(0.0))), 0.0, red);
        for (level_decibels, legend) in [(-20.0, "20"), (-10.0, "10"), (-7.0, "7"), (-5.0, "5"), (-3.0, "3"), (-1.0, "1"), (0.0, "0"), (1.0, "1"), (2.0, "2"), (3.0, "3")] {
            let tick_position = position_of(level_decibels);
            let colour = if level_decibels >= 0.0 { red } else { ink_colour };
            painter.line_segment([Pos2::new(mid - self.screen_length(6.0), tick_position), Pos2::new(mid + self.screen_length(1.0), tick_position)], Stroke::new(self.screen_length(1.2), colour));
            painter.text(Pos2::new(mid - self.screen_length(12.0), tick_position), Align2::CENTER_CENTER, legend, FontId::proportional(self.screen_length(8.5)), colour);
        }
        painter.text(Pos2::new(mid + self.screen_length(12.0), face.center().y), Align2::CENTER_CENTER, "VU", FontId::proportional(self.screen_length(10.0)), ink_colour);
        let needle_position = position_of(vu);
        painter.line_segment([Pos2::new(face.left() + self.screen_length(2.0), needle_position), Pos2::new(face.right() - self.screen_length(2.0), needle_position)], Stroke::new(self.screen_length(2.2), colour_from(0xd4, 0x24, 0x0e)));
        gradient_rectangle(
            painter,
            face,
            &[(0.0, Color32::from_white_alpha(110)), (0.18, Color32::from_white_alpha(30)), (0.5, Color32::TRANSPARENT), (0.88, Color32::from_black_alpha(38)), (1.0, Color32::from_white_alpha(60))],
            true,
        );
        if map::on() {
            map::note(painter.ctx(), "vu", "VU", &format!("{vu:.1}"), outer);
        }
    }
}

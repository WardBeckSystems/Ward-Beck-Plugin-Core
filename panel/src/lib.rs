// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Ward-Beck module front panels for plugin editors.
//!
//! [`Rack`] (module.rs) draws a module's face as the XTM (xtm.wbsps.ca) draws it, from the face.json the XTM writes
//! beside each plugin crate (its `tools/plugin-faces.mjs`): the module plugins use it. [`Face`] below is the earlier
//! kit, after the concept rack drawing, still used by the plugins that are not a module's (SONIC, the MXL bridge).
//!
//! A `Face` module is laid out the way the rack drawing (art/concept-rack-gemini.svg) draws it: along its length
//! `x` (0 at the thumb-screw end … `len` at the WBS badge) and across its width `y` (0 … 159). On screen
//! the module stands upright as it does in the console: the WBS badge at the top, the lettering level.
//! Everything is drawn with egui shapes (no images), so it is sharp at any size.

pub mod check_in;
mod logo;
mod map;
pub mod module;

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
    let r = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "macos")]
    let r = Command::new("open").arg(url).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let r = Command::new("xdg-open").arg(url).spawn();
    let _ = r;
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
        let c = Color32::from_rgb;
        match self {
            Cap::Green => [c(0x34, 0xd0, 0x7d), c(0x16, 0x98, 0x53), c(0x0b, 0x5c, 0x31), Color32::WHITE],
            Cap::Yellow => [c(0xff, 0xea, 0x4d), c(0xe5, 0xb8, 0x00), c(0x9c, 0x7a, 0x00), c(0x18, 0x1b, 0x1e)],
            Cap::Amber => [c(0xff, 0xbf, 0x5a), c(0xe8, 0x8a, 0x00), c(0x9c, 0x5a, 0x00), c(0x18, 0x1b, 0x1e)],
            Cap::Red => [c(0xff, 0x66, 0x4d), c(0xd9, 0x32, 0x18), c(0x87, 0x19, 0x08), Color32::WHITE],
            Cap::Black => [c(0x4d, 0x52, 0x5a), c(0x22, 0x25, 0x2a), c(0x10, 0x12, 0x15), c(0xf3, 0xf5, 0xf8)],
            Cap::White => [c(0xff, 0xff, 0xff), c(0xdc, 0xe0, 0xe4), c(0x9d, 0xa3, 0xa9), c(0x18, 0x1b, 0x1e)],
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
        let c = Color32::from_rgb;
        match self {
            Led::Red => [c(0xff, 0x8a, 0x75), c(0xd4, 0x1e, 0x08), c(0x5e, 0x09, 0x00)],
            Led::Green => [c(0x75, 0xff, 0xad), c(0x12, 0xa8, 0x4e), c(0x05, 0x4a, 0x20)],
            Led::Amber => [c(0xff, 0xe8, 0x75), c(0xd9, 0x9b, 0x00), c(0x66, 0x47, 0x00)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Large,
    Small,
}

/// How a knob is drawn (`Face::dial`): `arc` its travel in degrees from 12 o'clock (the scale's 0 … 1), `wing` the
/// winged outer ring of a concentric switch, `on_ring` the small knob on it, `legend_r` the legends' radius (drawing
/// units: an `on_ring` knob's scale sits outside its ring), `small` the legends a size down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dial {
    pub arc: (f32, f32),
    pub wing: bool,
    pub on_ring: bool,
    pub legend_r: Option<f32>,
    pub small: bool,
}
impl Default for Dial {
    fn default() -> Self {
        Dial { arc: (-135.0, 135.0), wing: false, on_ring: false, legend_r: None, small: false }
    }
}

// ---------------------------------------------------------------------------------------------
// Drawing helpers

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// A circle filled like an SVG radial gradient lit from the top left: `stops` run from the
/// highlight (0) to the rim (1).
fn radial(p: &Painter, c: Pos2, r: f32, stops: &[(f32, Color32)], light: Vec2) {
    const N: usize = 18;
    for i in 0..N {
        let t = i as f32 / N as f32; // 0 = rim … 1 = centre
        let rr = r * (1.0 - t);
        let at = 1.0 - t;
        let mut col = stops[0].1;
        for w in stops.windows(2) {
            if at >= w[0].0 && at <= w[1].0 {
                col = lerp(w[0].1, w[1].1, (at - w[0].0) / (w[1].0 - w[0].0).max(1e-6));
            }
        }
        if at > stops[stops.len() - 1].0 {
            col = stops[stops.len() - 1].1;
        }
        p.circle_filled(c + light * r * t, rr, col);
    }
}

/// A rectangle with a gradient across it (`along_x` = colour changes left → right on screen).
fn gradient_rect(p: &Painter, r: Rect, stops: &[(f32, Color32)], along_x: bool) {
    let mut mesh = Mesh::default();
    for (i, (t, col)) in stops.iter().enumerate() {
        let (a, b) = if along_x {
            (Pos2::new(r.left() + r.width() * t, r.top()), Pos2::new(r.left() + r.width() * t, r.bottom()))
        } else {
            (Pos2::new(r.left(), r.top() + r.height() * t), Pos2::new(r.right(), r.top() + r.height() * t))
        };
        mesh.vertices.push(Vertex { pos: a, uv: WHITE_UV, color: *col });
        mesh.vertices.push(Vertex { pos: b, uv: WHITE_UV, color: *col });
        if i > 0 {
            let k = (i as u32) * 2;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    p.add(mesh);
}

fn shadow(p: &Painter, c: Pos2, r: f32, s: f32) {
    for i in 0..5 {
        let a = 38 - i * 7;
        p.circle_filled(c + Vec2::new(1.0, 2.5) * s, r + i as f32 * 0.9 * s, Color32::from_black_alpha(a as u8));
    }
}

/// The module plate, darker than the old rack grey: near black (user, 2026-12-14: "a darker black bg").
pub const PLATE: [(f32, (u8, u8, u8)); 4] = [(0.0, (0x1c, 0x1e, 0x21)), (0.06, (0x14, 0x16, 0x18)), (0.94, (0x10, 0x11, 0x13)), (1.0, (0x0a, 0x0b, 0x0c))];

/// Tells if a control turns a gain or a pan (a level up and down): its unit is dB, or its name says gain, level,
/// volume, pan or balance. Why: those turn on the Elma double wing, as on the XTM (insert-panel.ts `isGain`).
pub fn is_gain(name: &str, unit: &str) -> bool {
    let n = name.to_lowercase();
    unit.trim() == "dB" || ["gain", "level", "vol", "pan", "bal", "makeup", "trim"].iter().any(|w| n.contains(w))
}

/// Paints the barrel Elma knob at `c`, `r` to the rib ends, turned to `a` (radians from 12 o'clock, clockwise), its cap
/// in `cap` = [highlight, body, edge, pointer]; `wings`: the Elma classic-collet double wing of a gain or pan, a square
/// tab each side on the pointer's axis, the white line running out onto the reading one. `px`: screen pixels per
/// drawing pixel (the strokes).
///
/// The XTM's knob, drawn at radius 50 (WebRouter ams81.ts / insert-panel.ts): seven ribs 10 wide through the centre
/// (fourteen rib ends, 25.7° apart) to 50, the barrel 47, a dark ring 41.5, the cap 39, the pointer to 0.78.
/// Why: one knob across Ward-Beck (user, 2026-12-14: "in the vst plugin we need the elma style knobs").
pub fn elma_knob(p: &Painter, c: Pos2, r: f32, a: f32, cap: [Color32; 4], wings: bool, px: f32) {
    let cc = Color32::from_rgb;
    let k = r / 50.0;
    let dir = |t: f32| Vec2::new(t.sin(), -t.cos());
    let d = dir(a);
    let side = Vec2::new(-d.y, d.x);
    shadow(p, c, r, px);
    let skirt = [(0.0, cc(0x3c, 0x40, 0x47)), (0.65, cc(0x1d, 0x1f, 0x23)), (1.0, cc(0x0b, 0x0c, 0x0e))];
    if wings {
        let rb = 47.0 * k;
        let (w, o, i) = (rb * 0.25, rb * 1.34, rb * 0.6);
        for s in [1.0f32, -1.0] {
            let q = |l: f32, x: f32| c + d * (l * s) + side * x;
            p.add(egui::Shape::convex_polygon(vec![q(o, -w), q(o, w), q(i, w), q(i, -w)], cc(0x26, 0x29, 0x2e), Stroke::new((rb * 0.05).max(0.8), cc(0x8a, 0x8f, 0x96))));
        }
        p.line_segment([c + d * (o - rb * 0.06), c + d * (rb * 0.86)], Stroke::new(rb * 0.09, cc(0xf4, 0xf4, 0xef)));
    }
    // the barrel, then its ribs over it (as the XTM draws them): fourteen rounded bars from the dark ring out past the
    // barrel, each lit on the side towards the light
    radial(p, c, 47.0 * k, &skirt, Vec2::new(-0.2, -0.3));
    p.circle_stroke(c, 47.0 * k, Stroke::new(0.8 * k, cc(0x0b, 0x0c, 0x0d)));
    for i in 0..14 {
        let t = a + i as f32 * std::f32::consts::PI / 7.0;
        let e = dir(t);
        let s2 = Vec2::new(-e.y, e.x);
        let q = |l: f32, x: f32| c + e * (l * k) + s2 * (x * k);
        // lighter towards the top left
        let lit = (0.5 - 0.5 * (t - (-0.8f32)).cos()).clamp(0.0, 1.0);
        let fill = lerp(cc(0x4a, 0x4f, 0x57), cc(0x1a, 0x1c, 0x20), lit);
        p.add(egui::Shape::convex_polygon(vec![q(50.0, -3.6), q(50.0, 3.6), q(40.0, 5.0), q(40.0, -5.0)], fill, Stroke::new((0.9 * k).max(0.6), cc(0x06, 0x07, 0x08))));
    }
    // the dark ring, the cap, its light, the pointer
    p.circle_filled(c, 41.5 * k, cc(0x0e, 0x0f, 0x11));
    let [hi, body, edge, pointer] = cap;
    radial(p, c, 39.0 * k, &[(0.0, hi), (0.6, body), (1.0, edge)], Vec2::new(-0.3, -0.4));
    p.circle_stroke(c, 38.0 * k, Stroke::new(0.9 * k, Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, 0x30)));
    p.line_segment([c + d * (7.0 * k), c + d * (39.0 * k * 0.92)], Stroke::new((3.2 * k).max(1.2), pointer));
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
    pub len: f32,
    /// Module width across, in drawing units (159 on the rack drawing).
    pub width: f32,
}

impl Face {
    /// The face for a module of `len` drawing units, fitted to `rect` (upright).
    pub fn fit(rect: Rect, len: f32) -> Self {
        Self::fit_size(rect, WIDTH, len)
    }

    /// The face for a module `width` × `len` drawing units, fitted to `rect` (upright).
    pub fn fit_size(rect: Rect, width: f32, len: f32) -> Self {
        let scale = (rect.width() / width).min(rect.height() / len);
        let size = Vec2::new(width * scale, len * scale);
        let origin = rect.center() - size / 2.0;
        Face { origin, scale, len, width }
    }

    /// Drawing coordinates for a point given the other way: `across` from the left edge, `down` from
    /// the top (the WBS badge end), as the VST suite's layouts (176 × 770) give them.
    pub fn at(&self, across: f32, down: f32) -> (f32, f32) {
        (self.len - down, across)
    }

    /// Screen point for drawing coordinates (x along the module, y across it).
    pub fn p(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(self.origin.x + y * self.scale, self.origin.y + (self.len - x) * self.scale)
    }

    /// Screen length for a drawing length.
    pub fn s(&self, v: f32) -> f32 {
        v * self.scale
    }

    pub fn rect(&self) -> Rect {
        Rect::from_min_size(self.origin, Vec2::new(self.width * self.scale, self.len * self.scale))
    }

    /// Anodised panel, silver trims down both long edges, thumb screws at both ends.
    pub fn panel(&self, p: &Painter, badge: &str) {
        let r = self.rect();
        p.rect_filled(r.expand(self.s(6.0)), 0.0, ink::RACK);
        let c = Color32::from_rgb;
        gradient_rect(
            p,
            r,
            &PLATE.map(|(t, (r, g, b))| (t, c(r, g, b))),
            true,
        );
        let trim = [(0.0, Color32::WHITE), (0.45, c(0xd2, 0xd6, 0xda)), (0.55, c(0x9c, 0xa2, 0xa8)), (1.0, c(0xe4, 0xe7, 0xea))];
        let w = self.s(4.5);
        gradient_rect(p, Rect::from_min_size(r.min, Vec2::new(w, r.height())), &trim, true);
        gradient_rect(p, Rect::from_min_size(Pos2::new(r.right() - w, r.top()), Vec2::new(w, r.height())), &trim, true);
        p.rect_stroke(r, 0.0, Stroke::new(1.0, ink::DARK), egui::StrokeKind::Inside);
        let mid = self.width / 2.0;
        self.screw(p, 19.0, mid);
        self.screw(p, self.len - 19.0, mid);
        self.text(p, self.len - 18.0, self.width * 0.29, "WBS", 13.0, ink::BRAND);
        self.text(p, self.len - 18.0, self.width * 0.71, badge, 12.5, ink::LABEL);
        self.wbs_logo(p);
        if map::on() {
            map::note(p.ctx(), "panel", badge, "", r);
        }
    }

    /// The Ward-Beck Systems logo in the bottom-right corner, beside the bottom thumb screw; a click opens
    /// ward-beck.ca in the browser.
    pub fn wbs_logo(&self, p: &Painter) {
        let r = self.rect();
        let w = self.s(54.0);
        let k = w / logo::W;
        let min = Pos2::new(r.right() - self.s(10.0) - w, r.bottom() - self.s(9.0) - logo::H * k);
        let area = Rect::from_min_size(min, Vec2::new(w, logo::H * k));
        let ctx = p.ctx();
        let (pos, clicked) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_clicked()));
        let hot = pos.is_some_and(|q| area.expand(self.s(2.0)).contains(q));
        if hot {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            if clicked {
                open_url(WARD_BECK_URL);
            }
        }
        let col = if hot { Color32::WHITE } else { ink::BRAND };
        let at = |(x, y): (f32, f32)| Pos2::new(min.x + x * k, min.y + y * k);
        // the frame: a strip between its inner and outer outline
        let mut mesh = Mesh::default();
        for (a, b) in logo::INNER.iter().zip(logo::OUTER) {
            mesh.vertices.push(Vertex { pos: at(*a), uv: WHITE_UV, color: col });
            mesh.vertices.push(Vertex { pos: at(*b), uv: WHITE_UV, color: col });
        }
        let n = logo::INNER.len() as u32;
        for i in 0..n {
            let j = (i + 1) % n;
            mesh.add_triangle(2 * i, 2 * i + 1, 2 * j);
            mesh.add_triangle(2 * j, 2 * i + 1, 2 * j + 1);
        }
        p.add(egui::Shape::mesh(mesh));
        for poly in logo::LETTERS {
            p.add(egui::Shape::convex_polygon(poly.iter().map(|q| at(*q)).collect(), col, Stroke::NONE));
        }
    }

    /// A mini black Robertson cheese head in an aluminium-edged hole, as the XTM's modules (`--wbs-screw`): never
    /// Phillips or slotted (Ward-Beck is Canadian). The square recess turned a little, as a driven screw sits.
    pub fn screw(&self, p: &Painter, x: f32, y: f32) {
        let c = self.p(x, y);
        let k = self.s(10.5) / 8.4; // the XTM screw's 18-unit drawing, its rim 8.4
        let cc = Color32::from_rgb;
        radial(p, c, 8.4 * k, &[(0.0, cc(0xee, 0xf0, 0xf2)), (0.5, cc(0xa9, 0xaf, 0xb5)), (1.0, cc(0xd7, 0xdb, 0xdf))], Vec2::new(-0.3, -0.3));
        p.circle_filled(c, 6.9 * k, cc(0x05, 0x06, 0x07));
        radial(p, c, 6.0 * k, &[(0.0, cc(0x4a, 0x50, 0x56)), (0.6, cc(0x1b, 0x1e, 0x21)), (1.0, cc(0x0b, 0x0c, 0x0d))], Vec2::new(-0.3, -0.35));
        let (sn, cs) = 14f32.to_radians().sin_cos();
        let rot = |u: f32, v: f32| c + Vec2::new(u * cs - v * sn, u * sn + v * cs) * k;
        let h = 1.9;
        p.add(egui::Shape::convex_polygon(vec![rot(-h, -h), rot(h, -h), rot(h, h), rot(-h, h)], Color32::BLACK, Stroke::NONE));
        // the lit inner edge of the recess, bottom right
        p.line_segment([rot(h, -1.6), rot(h, h)], Stroke::new(0.4 * k, cc(0x5b, 0x62, 0x68)));
        p.line_segment([rot(h, h), rot(-1.6, h)], Stroke::new(0.4 * k, cc(0x5b, 0x62, 0x68)));
    }

    /// Level lettering centred on (x, y).
    pub fn text(&self, p: &Painter, x: f32, y: f32, s: &str, size: f32, col: Color32) {
        let r = p.text(self.p(x, y), Align2::CENTER_CENTER, s, FontId::proportional(self.s(size)), col);
        if map::on() {
            map::note(p.ctx(), "text", s, "", r);
        }
    }

    /// An LED at (x, y); `on` lights it with its glow.
    pub fn led(&self, p: &Painter, x: f32, y: f32, colour: Led, on: bool) {
        let c = self.p(x, y);
        let r = self.s(6.0);
        let [hot, body, rim] = colour.colours();
        if on {
            for i in 0..6 {
                p.circle_filled(c, r * (1.6 + i as f32 * 0.35), Color32::from_rgba_unmultiplied(body.r(), body.g(), body.b(), 40 - i * 6));
            }
            radial(p, c, r, &[(0.0, hot), (0.5, body), (1.0, rim)], Vec2::new(-0.3, -0.3));
        } else {
            radial(p, c, r, &[(0.0, lerp(body, Color32::BLACK, 0.55)), (0.6, lerp(rim, Color32::BLACK, 0.5)), (1.0, Color32::BLACK)], Vec2::new(-0.3, -0.3));
        }
        p.circle_stroke(c, r, Stroke::new(self.s(1.2), Color32::from_rgb(0x14, 0x16, 0x18)));
        if map::on() {
            map::note(p.ctx(), "led", &format!("{colour:?}"), if on { "on" } else { "off" }, Rect::from_center_size(c, Vec2::splat(2.0 * r)));
        }
    }

    /// A latching push-button bound to a `BoolParam`; pressed in = on.
    #[allow(clippy::too_many_arguments)]
    pub fn push(&self, ui: &mut Ui, setter: &ParamSetter, param: &BoolParam, x: f32, y: f32, size: Size, colour: Button) -> Response {
        let c = self.p(x, y);
        let (ring, cap) = match size {
            Size::Large => (19.5, 17.0),
            Size::Small => (14.0, 11.8),
        };
        let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(self.s(ring * 2.0))), ui.id().with(param.name()), Sense::click());
        if resp.clicked() {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, !param.value());
            setter.end_set_parameter(param);
        }
        let on = param.value();
        let p = ui.painter();
        if !on {
            shadow(p, c, self.s(ring), self.scale);
        }
        p.circle_filled(c, self.s(ring), ink::DARK);
        let cc = Color32::from_rgb;
        let (stops, edge) = match colour {
            Button::Red => (vec![(0.0, cc(0xff, 0x6a, 0x52)), (0.65, cc(0xdf, 0x33, 0x18)), (1.0, cc(0x8b, 0x19, 0x07))], cc(0xff, 0x8b, 0x78)),
            Button::White => (vec![(0.0, Color32::WHITE), (0.65, cc(0xd5, 0xd9, 0xde)), (1.0, cc(0x8c, 0x92, 0x98))], Color32::WHITE),
        };
        // Pressed in: the cap sits lower (smaller, darker, no shadow).
        let (r, dim) = if on { (self.s(cap) * 0.93, 0.22) } else { (self.s(cap), 0.0) };
        let stops: Vec<(f32, Color32)> = stops.into_iter().map(|(t, col)| (t, lerp(col, Color32::BLACK, dim))).collect();
        radial(p, c, r, &stops, Vec2::new(-0.3, -0.4));
        p.circle_stroke(c, r, Stroke::new(self.s(0.8), lerp(edge, Color32::BLACK, dim)));
        if map::on() {
            map::note(p.ctx(), "push", param.name(), if on { "in" } else { "out" }, resp.rect);
        }
        resp.on_hover_text(param.name())
    }

    /// A bat-handle lever switch bound to a `BoolParam`: down-left = off, up-right = on.
    pub fn lever(&self, ui: &mut Ui, setter: &ParamSetter, param: &BoolParam, x: f32, y: f32) -> Response {
        let c = self.p(x, y);
        let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(self.s(28.0))), ui.id().with(param.name()), Sense::click());
        if resp.clicked() {
            setter.begin_set_parameter(param);
            setter.set_parameter(param, !param.value());
            setter.end_set_parameter(param);
        }
        let p = ui.painter();
        shadow(p, c, self.s(11.0), self.scale);
        p.circle(c, self.s(11.0), Color32::from_rgb(0x16, 0x18, 0x1b), Stroke::new(self.s(1.5), Color32::from_rgb(0x6c, 0x74, 0x7c)));
        p.circle_filled(c, self.s(6.5), Color32::from_rgb(0xc8, 0xcf, 0xd6));
        let tip = if param.value() { Vec2::new(7.0, -7.0) } else { Vec2::new(-7.0, 7.0) } * self.scale;
        p.line_segment([c, c + tip], Stroke::new(self.s(4.0), Color32::from_rgb(0xee, 0xf2, 0xf6)));
        p.circle_filled(c + tip, self.s(3.0), Color32::WHITE);
        if map::on() {
            map::note(p.ctx(), "lever", param.name(), if param.value() { "on" } else { "off" }, resp.rect);
        }
        resp.on_hover_text(format!("{}: {}", param.name(), if param.value() { "on" } else { "off" }))
    }

    /// Interlocked push-buttons (one in at a time), e.g. COMP TIE OUT / 1 / 2, at `xs` along y.
    #[allow(clippy::too_many_arguments)]
    pub fn push_radio(&self, ui: &mut Ui, setter: &ParamSetter, params: &[&BoolParam], xs: &[f32], y: f32, size: Size, colour: Button) {
        for (i, (param, x)) in params.iter().zip(xs).enumerate() {
            let was = param.value();
            if self.push(ui, setter, param, *x, y, size, colour).clicked() {
                // the one pressed stays in; the others come out
                if !was {
                    for (j, other) in params.iter().enumerate() {
                        if j != i && other.value() {
                            setter.begin_set_parameter(*other);
                            setter.set_parameter(*other, false);
                            setter.end_set_parameter(*other);
                        }
                    }
                } else {
                    setter.begin_set_parameter(*param);
                    setter.set_parameter(*param, true);
                    setter.end_set_parameter(*param);
                }
            }
        }
    }

    /// A knob bound to any parameter. `scale` = (normalised position, legend) printed round it.
    /// Drag up / down to turn (Shift: fine), double-click for the default, scroll to nudge.
    #[allow(clippy::too_many_arguments)]
    pub fn knob<P: Param>(
        &self,
        ui: &mut Ui,
        setter: &ParamSetter,
        param: &P,
        x: f32,
        y: f32,
        size: Size,
        cap: Cap,
        scale: &[(f32, &str)],
        ticks: usize,
    ) -> Response {
        self.dial(ui, setter, param, x, y, size, cap, scale, ticks, Dial::default())
    }

    /// A knob drawn after the 400-series style guide (2026-12-07, the XTM's docs/DESIGN.md): moulded black Bakelite
    /// lit from the top left, no flutes. Plain: base, stepped bevel (0.8), raised cap (0.68), a white index line from
    /// the centre to the cap's edge. `Dial::wing`: the winged outer ring of a concentric switch, a tapered tab each
    /// side, the white pointer on the reading one, a recessed collar (0.7) for the small knob on it. `Dial::on_ring`:
    /// that small knob, its cap alone (draw it after its ring: it takes the pointer over the ring's middle).
    #[allow(clippy::too_many_arguments)]
    pub fn dial<P: Param>(
        &self,
        ui: &mut Ui,
        setter: &ParamSetter,
        param: &P,
        x: f32,
        y: f32,
        size: Size,
        cap: Cap,
        scale: &[(f32, &str)],
        ticks: usize,
        o: Dial,
    ) -> Response {
        let c = self.p(x, y);
        let (skirt, tick_r, legend_r, font) = match size {
            Size::Large => (29.0, 32.0, 44.0, 10.0),
            Size::Small => (21.0, 22.0, 32.0, 9.5),
        };
        // the small knob on a ring is its cap: a little over half the ring
        let skirt = if o.on_ring { skirt * 0.523 } else { skirt };
        let (tick_r, legend_r) = match o.legend_r {
            Some(r) => (r - 12.0, r),
            None => (tick_r, legend_r),
        };
        let font = if o.small { font * 0.85 } else { font };
        let id = ui.id().with(param.name());
        let hit = if o.on_ring { skirt * 2.0 } else { skirt * 2.2 };
        let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(self.s(hit))), id, Sense::click_and_drag());
        let norm = param.modulated_normalized_value();
        if resp.drag_started() {
            setter.begin_set_parameter(param);
        }
        if resp.dragged() {
            let fine = ui.input(|i| i.modifiers.shift);
            let k = if fine { 0.0008 } else { 0.004 };
            let v = (param.unmodulated_normalized_value() - resp.drag_delta().y * k).clamp(0.0, 1.0);
            setter.set_parameter_normalized(param, v);
        }
        if resp.drag_stopped() {
            setter.end_set_parameter(param);
        }
        if resp.double_clicked() {
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, param.default_normalized_value());
            setter.end_set_parameter(param);
        }
        if resp.hovered() {
            let dy = ui.input(|i| i.raw_scroll_delta.y);
            if dy != 0.0 {
                setter.begin_set_parameter(param);
                // a stepped switch moves one position per notch; a pot 1 %
                let step = param.step_count().map_or(0.01, |n| 1.0 / n.max(1) as f32);
                let v = (param.unmodulated_normalized_value() + dy.signum() * step).clamp(0.0, 1.0);
                setter.set_parameter_normalized(param, v);
                setter.end_set_parameter(param);
            }
        }

        let p = ui.painter();
        let (a0, a1) = o.arc;
        let ang = |n: f32| (a0 + (a1 - a0) * n).to_radians(); // 0 = straight up, clockwise
        let dir = |a: f32| Vec2::new(a.sin(), -a.cos());
        // Scale: ticks, then the legends (a true minus sign)
        let st = Stroke::new(self.s(1.2), ink::TICK);
        if ticks > 1 {
            for i in 0..ticks {
                let d = dir(ang(i as f32 / (ticks - 1) as f32));
                p.line_segment([c + d * self.s(tick_r), c + d * self.s(tick_r + 5.0)], st);
            }
        }
        for (n, s) in scale {
            let s = s.strip_prefix('-').map_or_else(|| s.to_string(), |r| format!("−{r}"));
            p.text(c + dir(ang(*n)) * self.s(legend_r), Align2::CENTER_CENTER, s, FontId::proportional(self.s(font)), ink::TINY);
        }
        let cc = Color32::from_rgb;
        let a = ang(norm);
        let d = dir(a);
        let r = self.s(skirt);
        let [hi, body, edge, pointer] = cap.colours();
        let hilite = Stroke::new(self.s(0.75), Color32::from_rgba_unmultiplied(0x5a, 0x5f, 0x66, 0x80));
        if o.on_ring {
            radial(p, c, r, &[(0.0, hi), (0.6, body), (1.0, edge)], Vec2::new(-0.3, -0.4));
            p.circle_stroke(c, r, Stroke::new(self.s(1.5), cc(0x0a, 0x0b, 0x0d)));
            p.circle_stroke(c, r * 0.96, hilite);
            p.line_segment([c, c + d * r * 0.9], Stroke::new(self.s(2.6), pointer));
            if map::on() {
                map::note(p.ctx(), "knob", param.name(), &param.to_string(), resp.rect);
            }
            return resp.on_hover_text(format!("{}: {}", param.name(), param));
        }
        if !o.wing {
            // the barrel Elma, its double wing on a gain or a pan
            elma_knob(p, c, r, a, [hi, body, edge, pointer], is_gain(param.name(), param.unit()), self.scale);
            if map::on() {
                map::note(p.ctx(), "knob", param.name(), &param.to_string(), resp.rect);
            }
            return resp.on_hover_text(format!("{}: {}", param.name(), param));
        }
        shadow(p, c, r, self.scale);
        if o.wing {
            // the tabs (the guide's 200-unit knob: skirt 68, a tab ±8 at 84 to ±5 at 56), turned with the ring
            let side = Vec2::new(-d.y, d.x); // across the tab
            let tab = |k: f32| {
                let pt = |w: f32, l: f32| c + d * (l * k * r) + side * (w * r);
                vec![pt(-0.118, 1.235), pt(0.118, 1.235), pt(0.074, 0.824), pt(-0.074, 0.824)]
            };
            for k in [1.0, -1.0] {
                p.add(egui::Shape::convex_polygon(tab(k), cc(0x2a, 0x2d, 0x32), Stroke::new(self.s(1.2), cc(0x09, 0x0a, 0x0c))));
            }
            p.line_segment([c + d * r * 0.868, c + d * r * 1.206], Stroke::new(self.s(2.2), cc(0xf3, 0xf5, 0xf8)));
            p.line_segment([c - d * r * 0.868, c - d * r * 1.206], Stroke::new(self.s(1.2), cc(0x48, 0x4b, 0x52)));
        }
        radial(p, c, r, &[(0.0, cc(0x3c, 0x40, 0x47)), (0.65, cc(0x1d, 0x1f, 0x23)), (1.0, cc(0x0b, 0x0c, 0x0e))], Vec2::new(-0.2, -0.3));
        p.circle_stroke(c, r, Stroke::new(self.s(1.5), cc(0x08, 0x09, 0x0b)));
        p.circle_stroke(c, r * 0.972, hilite);
        if o.wing {
            p.circle_filled(c, r * 0.705, cc(0x14, 0x16, 0x19));
            p.circle_stroke(c, r * 0.705, Stroke::new(self.s(1.2), cc(0x09, 0x0a, 0x0c)));
        } else {
            p.circle_filled(c, r * 0.8, cc(0x14, 0x16, 0x19));
            p.circle_stroke(c, r * 0.8, Stroke::new(self.s(1.2), cc(0x09, 0x0a, 0x0c)));
            radial(p, c, r * 0.68, &[(0.0, hi), (0.6, body), (1.0, edge)], Vec2::new(-0.3, -0.4));
            p.circle_stroke(c, r * 0.66, hilite);
            p.line_segment([c, c + d * r * 0.66], Stroke::new(self.s(2.4), pointer));
        }
        if map::on() {
            map::note(p.ctx(), "knob", param.name(), &param.to_string(), resp.rect);
        }
        resp.on_hover_text(format!("{}: {}", param.name(), param))
    }

    /// An edgewise VU (WBS cream face, red from 0 VU) between drawing x0 … x1 at y, needle at `vu`
    /// (VU dB, −20 … +3). The scale runs along the module.
    pub fn edgewise_vu(&self, p: &Painter, x0: f32, x1: f32, y: f32, depth: f32, vu: f32) {
        let a = self.p(x1, y);
        let b = self.p(x0, y + depth);
        let outer = Rect::from_two_pos(a, b);
        p.rect_filled(outer, self.s(4.0), ink::DARK);
        let face = outer.shrink(self.s(6.0));
        let cc = Color32::from_rgb;
        gradient_rect(
            p,
            face,
            &[(0.0, cc(0xd4, 0xbd, 0x7d)), (0.2, cc(0xf5, 0xe7, 0xb8)), (0.5, cc(0xff, 0xf4, 0xcf)), (0.85, cc(0xeb, 0xd7, 0x9c)), (1.0, cc(0xbf, 0xa6, 0x63))],
            true,
        );
        // −20 … +3 VU mapped bottom (x0) → top (x1); the arc of a VU is about dB-linear near 0, log below
        let pos = |db: f32| {
            let lin = 10f32.powf(db / 20.0);
            let t = ((lin - 0.1) / (1.4125 - 0.1)).clamp(0.0, 1.0);
            let m = self.s(9.0);
            face.bottom() - m - t * (face.height() - 2.0 * m)
        };
        let mid = face.center().x;
        let ink_c = cc(0x2b, 0x23, 0x16);
        let red = cc(0xc4, 0x2b, 0x14);
        p.rect_filled(Rect::from_min_max(Pos2::new(mid - self.s(2.0), pos(3.0)), Pos2::new(mid + self.s(2.0), pos(0.0))), 0.0, red);
        for (db, s) in [(-20.0, "20"), (-10.0, "10"), (-7.0, "7"), (-5.0, "5"), (-3.0, "3"), (-1.0, "1"), (0.0, "0"), (1.0, "1"), (2.0, "2"), (3.0, "3")] {
            let y = pos(db);
            let col = if db >= 0.0 { red } else { ink_c };
            p.line_segment([Pos2::new(mid - self.s(6.0), y), Pos2::new(mid + self.s(1.0), y)], Stroke::new(self.s(1.2), col));
            p.text(Pos2::new(mid - self.s(12.0), y), Align2::CENTER_CENTER, s, FontId::proportional(self.s(8.5)), col);
        }
        p.text(Pos2::new(mid + self.s(12.0), face.center().y), Align2::CENTER_CENTER, "VU", FontId::proportional(self.s(10.0)), ink_c);
        let ny = pos(vu);
        p.line_segment([Pos2::new(face.left() + self.s(2.0), ny), Pos2::new(face.right() - self.s(2.0), ny)], Stroke::new(self.s(2.2), cc(0xd4, 0x24, 0x0e)));
        gradient_rect(
            p,
            face,
            &[(0.0, Color32::from_white_alpha(110)), (0.18, Color32::from_white_alpha(30)), (0.5, Color32::TRANSPARENT), (0.88, Color32::from_black_alpha(38)), (1.0, Color32::from_white_alpha(60))],
            true,
        );
        if map::on() {
            map::note(p.ctx(), "vu", "VU", &format!("{vu:.1}"), outer);
        }
    }
}

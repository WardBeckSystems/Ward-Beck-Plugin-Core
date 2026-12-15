// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! A module's face as the XTM draws it (xtm.wbsps.ca, the FILTERS and COMPRESSOR racks).
//!
//! One source for the layout: the XTM's panel definition (`InsertFace.panel`, `src/modules/insert-rack.ts`), written
//! to `face.json` beside each plugin crate by the XTM's `tools/plugin-faces.mjs`. Every part is where the website puts
//! it and looks as the website's CSS / SVG draws it, with egui shapes (no images, sharp at any size):
//!
//! - the module: 175 × 574.2 units (the XTM's one-wide 3U module, before its zoom), the Ward-Beck.ca rack grey,
//!   silver trims down both edges, the brand top left, a mini black Robertson screw top centre, the model number
//!   top right, what it does at the foot either side of the bottom screw;
//! - its panel: the band 9 … 166 across and 26 … 550.2 down, the definition's millimetres placed in it as the CSS
//!   places them (`left: x / w`, `top: (top − y) / span`), sizes in `u` = the smaller of the two scales;
//! - knobs (ribbed Bakelite skirt, the stepped inner ring, the coloured cap and its index line; or the winged ring of
//!   a concentric pair with the small knob on it), push keys, lamps, engraving, the wires between keys and lamps, and
//!   the edgewise VU.
//!
//! Under the module a strip of the rack carries the WBS logo bottom right, a link to ward-beck.ca.

use crate::egui::epaint::{Mesh, PathShape, PathStroke, Vertex, WHITE_UV};
use crate::egui::text::{LayoutJob, TextFormat};
use crate::egui::{self, Align2, Color32, Context, FontFamily, FontId, Id, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
use crate::{logo, map, open_url, WARD_BECK_URL};
use nih_plug::prelude::{Param, ParamPtr, ParamSetter};
use serde::Deserialize;

/// The module, in the XTM's units (its CSS pixels before the rack's zoom).
pub const MOD_W: f32 = 175.0;
pub const MOD_H: f32 = 574.2;
/// The strip of rack under the module that carries the WBS logo.
pub const RAIL: f32 = 22.0;
/// The panel inside the module (`.ir-panel`): left, top, width, height.
const PANEL: (f32, f32, f32, f32) = (9.0, 26.0, 157.0, 524.2);
/// Every face's lettering 2 pt larger than drawn (`FACE_BUMP`), in the panel's millimetres.
const FACE_BUMP: f32 = 2.0 * 25.4 / 72.0;

/// The font every engraving is set in: a bold grotesque metric-compatible with the website's Helvetica / Arial.
const BOLD: &str = "wbs-bold";
static BOLD_TTF: &[u8] = include_bytes!("../fonts/LiberationSans-Bold.ttf");

// ---------------------------------------------------------------------------------------------
// The definition (face.json)

/// One module's face: what `tools/plugin-faces.mjs` writes.
#[derive(Clone, Debug, Deserialize)]
pub struct FaceDef {
    pub id: String,
    pub model: String,
    #[serde(default = "wbs")]
    pub brand: String,
    /// what the module does, printed at its foot
    pub label: String,
    pub panel: PanelDef,
    /// modules wide (the M462P is 2, the M402G 3): the module and its panel grow sideways by MOD_W each
    #[serde(default = "one")]
    pub units: f32,
}
fn wbs() -> String {
    "WBS".into()
}
fn one() -> f32 {
    1.0
}

impl FaceDef {
    /// The module's width in the XTM's units.
    pub fn width(&self) -> f32 {
        MOD_W * self.units.max(1.0)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct PanelDef {
    pub w: f32,
    pub top: f32,
    pub bottom: f32,
    pub items: Vec<Item>,
}

/// A point on the panel in mm: across from its left edge, up from its bottom.
pub type At = [f32; 2];

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Item {
    Knob(Knob),
    Push(Push),
    Led(Lamp),
    Wire { from: At, to: At },
    Text(Text),
    Vu(Vu),
    /// a part the XTM fills with its own markup (receiver pickers, tapes): nothing in a plugin
    Html {},
}

#[derive(Clone, Debug, Deserialize)]
pub struct Knob {
    pub key: String,
    pub label: String,
    pub at: At,
    /// the skirt's diameter, mm
    pub d: f32,
    pub min: f32,
    pub max: f32,
    #[serde(default)]
    pub log: bool,
    #[serde(default)]
    pub step: Option<f32>,
    #[serde(default)]
    pub reverse: bool,
    #[serde(default)]
    pub cap: Option<String>,
    #[serde(default)]
    pub ticks: Option<usize>,
    #[serde(default)]
    pub scale: Vec<(f32, String)>,
    /// a switch over words: position i = values[i]
    #[serde(default)]
    pub values: Option<Vec<String>>,
    /// the travel, degrees from 12 o'clock (default −150 … +150)
    #[serde(default)]
    pub arc: Option<(f32, f32)>,
    #[serde(default)]
    pub wing: bool,
    #[serde(default, rename = "onRing")]
    pub on_ring: bool,
    #[serde(default, rename = "scaleR")]
    pub scale_r: Option<f32>,
    #[serde(default)]
    pub small: bool,
    /// its unit ("dB": a gain, on the Elma double wing)
    #[serde(default)]
    pub unit: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Push {
    pub key: String,
    pub label: String,
    pub at: At,
    pub d: f32,
    pub colour: String,
    /// one of an interlocked set over a number: in while the setting is this
    #[serde(default)]
    pub value: Option<f32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Lamp {
    pub label: String,
    pub at: At,
    pub colour: String,
    /// lit while this meter is (with every setting in `when` on)
    #[serde(default)]
    pub meter: Option<String>,
    #[serde(default)]
    pub when: Vec<String>,
    #[serde(default)]
    pub size: Option<f32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Text {
    pub at: At,
    pub s: String,
    #[serde(default)]
    pub size: Option<f32>,
    /// letter over letter
    #[serde(default)]
    pub down: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Vu {
    pub at: At,
    pub w: f32,
    pub h: f32,
    pub meter: String,
    #[serde(default)]
    pub square: bool,
}

impl FaceDef {
    /// Reads a face.json; panics with the reason on a bad one (it is compiled in: the crate's test catches it).
    pub fn from_json(json: &str) -> Self {
        serde_json::from_str(json).unwrap_or_else(|e| panic!("face.json: {e}"))
    }

    /// Every setting a part of the face turns or reads (knobs, keys, lamps' `when`), each once.
    pub fn keys(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for i in &self.panel.items {
            let ks: Vec<&str> = match i {
                Item::Knob(k) => vec![&k.key],
                Item::Push(p) => vec![&p.key],
                Item::Led(l) => l.when.iter().map(|s| s.as_str()).collect(),
                _ => vec![],
            };
            for k in ks {
                if !out.contains(&k) {
                    out.push(k);
                }
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------
// What the face drives

/// What a setting of the face is in the plugin.
#[derive(Clone)]
pub enum Bind {
    /// a parameter; `to` turns its plain value into the face's setting, `from` back (both the identity by default)
    Param { ptr: ParamPtr, to: fn(f32) -> f32, from: fn(f32) -> f32 },
    /// interlocked keys, one parameter (a BoolParam) for each value 0, 1, 2 … of the face's setting
    Radio(Vec<ParamPtr>),
    /// kept by the panel alone (a meter's own keys), starting at this value
    Local(f32),
}

impl Bind {
    pub fn param<P: Param>(p: &P) -> Self {
        Bind::Param { ptr: p.as_ptr(), to: |v| v, from: |v| v }
    }
    /// a parameter whose plain value is not the face's setting (an index into the setting's values, …)
    pub fn mapped<P: Param>(p: &P, to: fn(f32) -> f32, from: fn(f32) -> f32) -> Self {
        Bind::Param { ptr: p.as_ptr(), to, from }
    }
    pub fn radio<P: Param>(ps: &[&P]) -> Self {
        Bind::Radio(ps.iter().map(|p| p.as_ptr()).collect())
    }
}

/// The plugin's side of a face: its settings by the face's keys, its meters by name.
pub trait Wiring {
    /// The parameter behind setting `key`; None: the part is drawn, at rest, and does nothing (the XTM has it, the
    /// plugin does not).
    fn bind(&self, key: &str) -> Option<Bind>;
    /// Meter `name` now: a lamp is lit above 0.5; a VU reads VU dB.
    fn meter(&self, name: &str) -> f32;
}

fn set(setter: &ParamSetter, ptr: ParamPtr, normalized: f32) {
    // SAFETY: the pointers come from the plugin's own `Params`, alive for as long as its editor
    unsafe {
        setter.raw_context.raw_begin_set_parameter(ptr);
        setter.raw_context.raw_set_parameter_normalized(ptr, normalized);
        setter.raw_context.raw_end_set_parameter(ptr);
    }
}
fn plain(ptr: ParamPtr) -> f32 {
    // SAFETY: as `set`
    unsafe { ptr.modulated_plain_value() }
}

/// A setting's value now, as the face counts it.
fn setting(b: &Bind, ui: &Ui, id: Id) -> f32 {
    match b {
        Bind::Param { ptr, to, .. } => to(plain(*ptr)),
        Bind::Radio(ps) => ps.iter().position(|p| plain(*p) > 0.5).unwrap_or(0) as f32,
        Bind::Local(d) => ui.ctx().data(|m| m.get_temp::<f32>(id)).unwrap_or(*d),
    }
}
fn put(b: &Bind, ui: &Ui, setter: &ParamSetter, id: Id, v: f32) {
    match b {
        Bind::Param { ptr, from, .. } => {
            // SAFETY: as `set`
            let n = unsafe { ptr.preview_normalized(from(v)) };
            set(setter, *ptr, n);
        }
        Bind::Radio(ps) => {
            let i = v.round().max(0.0) as usize;
            for (j, p) in ps.iter().enumerate() {
                let want = if j == i { 1.0 } else { 0.0 };
                if (plain(*p) > 0.5) != (want > 0.5) || j == i {
                    set(setter, *p, want);
                }
            }
        }
        Bind::Local(_) => ui.ctx().data_mut(|m| m.insert_temp(id, v)),
    }
}

// ---------------------------------------------------------------------------------------------
// Colour and shading

fn hex(s: u32) -> Color32 {
    Color32::from_rgb((s >> 16) as u8, (s >> 8) as u8, s as u8)
}
/// A colour with alpha, premultiplied in gamma space as the browser blends it (egui's own `from_rgba_unmultiplied`
/// premultiplies in linear space, which the renderer then blends in gamma: a faint white would come out bright).
fn rgba(s: u32, a: f32) -> Color32 {
    let a = a.clamp(0.0, 1.0);
    let m = |c: u32| ((c & 0xff) as f32 * a).round() as u8;
    Color32::from_rgba_premultiplied(m(s >> 16), m(s >> 8), m(s), (a * 255.0).round() as u8)
}
/// Between two (premultiplied) colours.
fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}
/// A gradient's colour at `t` (stops in order, as CSS / SVG give them).
fn stops(st: &[(f32, Color32)], t: f32) -> Color32 {
    if t <= st[0].0 {
        return st[0].1;
    }
    for w in st.windows(2) {
        if t <= w[1].0 {
            return lerp(w[0].1, w[1].1, (t - w[0].0) / (w[1].0 - w[0].0).max(1e-6));
        }
    }
    st[st.len() - 1].1
}
fn brightness(c: Color32, k: f32) -> Color32 {
    let m = |x: u8| (x as f32 * k).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(m(c.r()), m(c.g()), m(c.b()), c.a())
}

/// Fills the region inside `outline` (star-shaped round `c`) with a colour for each point: rings from the centre out
/// to the outline, the colour worked out at every vertex.
fn shade(p: &Painter, c: Pos2, outline: &[Pos2], rings: usize, f: &dyn Fn(Pos2) -> Color32) {
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex { pos: c, uv: WHITE_UV, color: f(c) });
    let n = outline.len() as u32;
    for i in 1..=rings {
        let s = i as f32 / rings as f32;
        for o in outline {
            let q = c + (*o - c) * s;
            mesh.vertices.push(Vertex { pos: q, uv: WHITE_UV, color: f(q) });
        }
    }
    for j in 0..n {
        let k = (j + 1) % n;
        mesh.add_triangle(0, 1 + j, 1 + k);
    }
    for i in 1..rings as u32 {
        let a = 1 + (i - 1) * n;
        let b = 1 + i * n;
        for j in 0..n {
            let k = (j + 1) % n;
            mesh.add_triangle(a + j, b + j, b + k);
            mesh.add_triangle(a + j, b + k, a + k);
        }
    }
    p.add(mesh);
}
fn circle_pts(c: Pos2, r: f32, n: usize) -> Vec<Pos2> {
    (0..n).map(|i| {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        c + Vec2::new(a.sin(), -a.cos()) * r
    })
    .collect()
}
fn segs(r_px: f32) -> usize {
    ((r_px * 1.6) as usize).clamp(24, 160)
}
fn shade_circle(p: &Painter, c: Pos2, r: f32, f: &dyn Fn(Pos2) -> Color32) {
    if r <= 0.0 {
        return;
    }
    shade(p, c, &circle_pts(c, r, segs(r)), ((r / 2.0) as usize).clamp(6, 40), f);
}

/// An SVG radial gradient (objectBoundingBox, cx = cy = 0.5, r = 0.5) with its focal point at (fx, fy) of the box:
/// the colour at `q` of the circle (c, r).
fn focal(q: Pos2, c: Pos2, r: f32, fx: f32, fy: f32, st: &[(f32, Color32)]) -> Color32 {
    let f = Vec2::new((fx - 0.5) * 2.0, (fy - 0.5) * 2.0);
    let d = (q - c) / r - f;
    let dd = d.dot(d);
    if dd < 1e-9 {
        return stops(st, 0.0);
    }
    let fd = f.dot(d);
    let disc = (fd * fd - dd * (f.dot(f) - 1.0)).max(0.0);
    let qv = (-fd + disc.sqrt()) / dd;
    stops(st, if qv > 0.0 { 1.0 / qv } else { 1.0 })
}
/// A CSS `radial-gradient(circle at X% Y%, …)` over a square box (c, r): farthest-corner sized.
fn css_radial(q: Pos2, c: Pos2, r: f32, at: (f32, f32), st: &[(f32, Color32)]) -> Color32 {
    let o = Pos2::new(c.x - r + 2.0 * r * at.0, c.y - r + 2.0 * r * at.1);
    let fx = at.0.max(1.0 - at.0) * 2.0 * r;
    let fy = at.1.max(1.0 - at.1) * 2.0 * r;
    stops(st, (q - o).length() / (fx * fx + fy * fy).sqrt())
}
/// A soft round shadow: `col` at the full alpha inside r − blur, gone at r + blur.
fn soft_circle(p: &Painter, c: Pos2, r: f32, blur: f32, col: Color32) {
    let outer = r + blur;
    shade_circle(p, c, outer, &|q| {
        let d = (q - c).length();
        let t = ((outer - d) / (2.0 * blur).max(1e-3)).clamp(0.0, 1.0);
        col.gamma_multiply(t * t * (3.0 - 2.0 * t))
    });
}
/// A linear gradient over a rectangle, across (left → right) or down.
fn linear_rect(p: &Painter, r: Rect, st: &[(f32, Color32)], across: bool) {
    let mut mesh = Mesh::default();
    for (i, (t, col)) in st.iter().enumerate() {
        let (a, b) = if across {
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

/// The WBS logo (lib/wbs-logo.ts, 74 × 21.6 units) through `at`, in `col`.
fn draw_logo(p: &Painter, at: &dyn Fn((f32, f32)) -> Pos2, col: Color32) {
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

/// The mini black Robertson cheese head in its aluminium-edged hole (the XTM's `--wbs-screw`, an 18-unit drawing),
/// `size` across on screen.
pub fn robertson(p: &Painter, c: Pos2, size: f32) {
    let k = size / 18.0;
    let rim = [(0.0, hex(0xeef0f2)), (0.5, hex(0xa9afb5)), (1.0, hex(0xd7dbdf))];
    let r = 8.4 * k;
    // the rim: a linear gradient corner to corner of its box
    shade_circle(p, c, r, &|q| {
        let t = ((q.x - (c.x - r)) + (q.y - (c.y - r))) / (4.0 * r);
        stops(&rim, t)
    });
    p.circle_filled(c, 6.9 * k, hex(0x050607));
    let hr = 6.0 * k;
    let head = [(0.0, hex(0x4a5056)), (0.6, hex(0x1b1e21)), (1.0, hex(0x0b0c0d))];
    shade_circle(p, c, hr, &|q| {
        // objectBoundingBox: (−0.3, −0.35), r 1.1 of the head's box
        let bx = (q.x - (c.x - hr)) / (2.0 * hr);
        let by = (q.y - (c.y - hr)) / (2.0 * hr);
        stops(&head, ((bx + 0.3).powi(2) + (by + 0.35).powi(2)).sqrt() / 1.1)
    });
    let (sn, cs) = 14f32.to_radians().sin_cos();
    let rot = |u: f32, v: f32| c + Vec2::new(u * cs - v * sn, u * sn + v * cs) * k;
    let h = 1.9;
    p.add(egui::Shape::convex_polygon(vec![rot(-h, -h), rot(h, -h), rot(h, h), rot(-h, h)], Color32::BLACK, Stroke::NONE));
    let lit = Stroke::new(0.4 * k, hex(0x5b6268));
    p.line_segment([rot(h, -1.6), rot(h, h)], lit);
    p.line_segment([rot(h, h), rot(-1.6, h)], lit);
}

// ---------------------------------------------------------------------------------------------
// Fonts

/// Puts the engraving's font into egui (call from the editor's build closure; `show` calls it too).
pub fn setup(ctx: &Context) {
    let mut defs = egui::FontDefinitions::default();
    defs.font_data.insert(BOLD.into(), std::sync::Arc::new(egui::FontData::from_static(BOLD_TTF)));
    defs.families.insert(FontFamily::Name(BOLD.into()), vec![BOLD.into(), "Ubuntu-Light".into()]);
    ctx.set_fonts(defs);
}
fn has_bold(ctx: &Context) -> bool {
    ctx.fonts(|f| f.families().iter().any(|x| *x == FontFamily::Name(BOLD.into())))
}
fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Text centred on `c` with `spacing` between letters.
fn text_at(p: &Painter, c: Pos2, s: &str, size: f32, spacing: f32, col: Color32, align: Align2) -> Rect {
    let job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: bold(size), color: col, extra_letter_spacing: spacing, ..Default::default() });
    let g = p.ctx().fonts(|f| f.layout_job(job));
    let r = align.anchor_size(c, g.size());
    p.galley(r.min, g, col);
    r
}
fn text_width(ctx: &Context, s: &str, size: f32, spacing: f32) -> f32 {
    let job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: bold(size), extra_letter_spacing: spacing, ..Default::default() });
    ctx.fonts(|f| f.layout_job(job)).size().x
}
/// a true minus sign, never a hyphen (the style guide)
fn minus(s: &str) -> String {
    s.strip_prefix('-').map_or_else(|| s.to_string(), |r| format!("−{r}"))
}

// ---------------------------------------------------------------------------------------------
// The module on screen

const INK: u32 = 0xe6eaee;

/// Modules side by side on screen (a plugin's face, and a meter module beside it if it has one).
pub struct Rack {
    pub faces: Vec<FaceDef>,
}

/// Where module `i` is on screen.
#[derive(Clone, Copy)]
struct Geo {
    o: Pos2,
    k: f32,
}
impl Geo {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(self.o.x + x * self.k, self.o.y + y * self.k)
    }
    fn s(&self, v: f32) -> f32 {
        v * self.k
    }
}

/// The panel's millimetres inside one module.
#[derive(Clone, Copy)]
struct Mm {
    g: Geo,
    w: f32,
    top: f32,
    span: f32,
    /// module units per mm
    u: f32,
    /// the panel's width in module units (PANEL.2, and MOD_W more for each module unit past the first)
    pw: f32,
}
impl Mm {
    fn new(g: Geo, p: &PanelDef, units: f32) -> Self {
        let span = p.top - p.bottom;
        let pw = PANEL.2 + MOD_W * (units.max(1.0) - 1.0);
        Mm { g, w: p.w, top: p.top, span, u: (pw / p.w).min(PANEL.3 / span), pw }
    }
    fn at(&self, a: At) -> Pos2 {
        self.g.at(PANEL.0 + a[0] / self.w * self.pw, PANEL.1 + (self.top - a[1]) / self.span * PANEL.3)
    }
    /// mm → screen pixels
    fn s(&self, mm: f32) -> f32 {
        self.g.s(mm * self.u)
    }
}

impl Rack {
    /// One module from its face.json.
    pub fn new(face_json: &str) -> Self {
        Rack { faces: vec![FaceDef::from_json(face_json)] }
    }
    /// Modules side by side (a module and its meter).
    pub fn of(faces: &[&str]) -> Self {
        Rack { faces: faces.iter().map(|j| FaceDef::from_json(j)).collect() }
    }

    /// The editor's window for this rack at `scale` screen pixels per module unit.
    pub fn size(&self, scale: f32) -> (u32, u32) {
        ((self.width() * scale).round() as u32, ((MOD_H + RAIL) * scale).round() as u32)
    }

    /// The modules' widths together, in the XTM's units.
    pub fn width(&self) -> f32 {
        self.faces.iter().map(|f| f.width()).sum()
    }

    /// Draws the rack in `ui`'s whole room and handles its knobs and keys.
    pub fn show(&self, ui: &mut Ui, setter: &ParamSetter, wiring: &dyn Wiring) {
        let ctx = ui.ctx().clone();
        let room = ui.max_rect();
        ui.painter().rect_filled(room, 0.0, hex(0x050506));
        if !has_bold(&ctx) {
            setup(&ctx);
            ctx.request_repaint();
            return;
        }
        let n = self.width() / MOD_W;
        let k = (room.width() / (MOD_W * n)).min(room.height() / (MOD_H + RAIL));
        let size = Vec2::new(MOD_W * n * k, (MOD_H + RAIL) * k);
        let o = Pos2::new(room.center().x - size.x / 2.0, room.center().y - size.y / 2.0);
        let mut x = 0.0;
        for (i, f) in self.faces.iter().enumerate() {
            let g = Geo { o: o + Vec2::new(x * k, 0.0), k };
            self.module(ui, setter, wiring, f, g, i);
            x += f.width();
        }
        self.rail(ui.painter(), Geo { o, k }, n);
        if map::on() {
            map::note(&ctx, "panel", &self.faces[0].model, "", Rect::from_min_size(o, size));
        }
    }

    /// The rack under the modules, the WBS logo bottom right (a click opens ward-beck.ca).
    fn rail(&self, p: &Painter, g: Geo, n: f32) {
        let top = g.at(0.0, MOD_H);
        let r = Rect::from_min_size(top, Vec2::new(g.s(MOD_W * n), g.s(RAIL)));
        linear_rect(p, r, &[(0.0, hex(0x0c0d0f)), (0.2, hex(0x1b1e21)), (1.0, hex(0x111315))], false);
        let w = g.s(46.0);
        let kk = w / logo::W;
        let min = Pos2::new(r.right() - g.s(8.0) - w, r.center().y - logo::H * kk / 2.0);
        let area = Rect::from_min_size(min, Vec2::new(w, logo::H * kk));
        let ctx = p.ctx();
        let (pos, clicked) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.primary_clicked()));
        let hot = pos.is_some_and(|q| area.expand(g.s(2.0)).contains(q));
        if hot {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            if clicked {
                open_url(WARD_BECK_URL);
            }
        }
        let col = if hot { Color32::WHITE } else { hex(INK) };
        draw_logo(p, &|(x, y)| Pos2::new(min.x + x * kk, min.y + y * kk), col);
    }

    fn module(&self, ui: &mut Ui, setter: &ParamSetter, wiring: &dyn Wiring, f: &FaceDef, g: Geo, idx: usize) {
        let p = ui.painter().clone();
        let mw = f.width();
        let r = Rect::from_min_size(g.o, Vec2::new(g.s(mw), g.s(MOD_H)));
        // the Ward-Beck.ca rack grey, a silver trim down each edge
        linear_rect(&p, r, &crate::PLATE.map(|(t, (rr, gg, bb))| (t, Color32::from_rgb(rr, gg, bb))), true);
        OWN_KNOBS.with(|o| o.set(OWN_KNOB_FACES.iter().any(|m| f.id.starts_with(m))));
        let trim = [(0.0, Color32::WHITE), (0.45, hex(0xd2d6da)), (0.55, hex(0x9ca2a8)), (1.0, hex(0xe4e7ea))];
        let tw = g.s(4.0);
        linear_rect(&p, Rect::from_min_size(r.min, Vec2::new(tw, r.height())), &trim, true);
        linear_rect(&p, Rect::from_min_size(Pos2::new(r.right() - tw, r.top()), Vec2::new(tw, r.height())), &trim, true);
        // the top row: brand, screw, model number
        let fs = g.s(9.92);
        text_at(&p, g.at(9.0, 14.0), &f.brand, fs, g.s(0.755), hex(INK), Align2::LEFT_CENTER);
        robertson(&p, g.at(mw / 2.0, 14.0), g.s(16.0));
        text_at(&p, g.at(mw - 9.0, 14.0), &f.model, fs, g.s(0.397), hex(INK), Align2::RIGHT_CENTER);
        // the foot: what it does, one line on the right half, or split either side of the screw
        robertson(&p, g.at(mw / 2.0, 560.2), g.s(12.0));
        let does = f.label.to_uppercase();
        let sp = g.s(0.397);
        if text_width(p.ctx(), &does, fs, sp) <= g.s(mw / 2.0 - 13.0) {
            text_at(&p, g.at(mw * 0.75 + 2.5, 560.2), &does, fs, sp, hex(INK), Align2::CENTER_CENTER);
        } else {
            let (l, rr) = split_title(&does);
            text_at(&p, g.at(mw * 0.25, 560.2), &l, fs, sp, hex(INK), Align2::CENTER_CENTER);
            text_at(&p, g.at(mw * 0.75, 560.2), &rr, fs, sp, hex(INK), Align2::CENTER_CENTER);
        }
        // the panel: wires first, then every part in order
        let mm = Mm::new(g, &f.panel, f.units);
        for it in &f.panel.items {
            if let Item::Wire { from, to } = it {
                wire(&p, &mm, *from, *to);
            }
        }
        for (n, it) in f.panel.items.iter().enumerate() {
            let id = Id::new(("wbs-face", idx, &f.id, n));
            match it {
                Item::Knob(k) => {
                    knob(ui, setter, wiring, &mm, k, id);
                }
                Item::Push(b) => {
                    push(ui, setter, wiring, &mm, b, id);
                }
                Item::Led(l) => lamp(ui, wiring, &mm, l),
                Item::Text(t) => engrave(&p, &mm, t),
                Item::Vu(v) => vu(ui, wiring, &mm, v, id),
                Item::Wire { .. } | Item::Html {} => {}
            }
        }
    }
}

/// " / " is the split itself (COMP / LIMITER → COMP | LIMITER, the screw for the slash), else the word nearest the
/// middle (src/modules/foot-title.ts).
fn split_title(t: &str) -> (String, String) {
    let slash: Vec<&str> = t.split('/').map(str::trim).collect();
    if slash.len() == 2 && !slash[0].is_empty() && !slash[1].is_empty() {
        return (slash[0].into(), slash[1].into());
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    if words.len() < 2 {
        return (String::new(), t.into());
    }
    let mut best = 1;
    let mut diff = usize::MAX;
    for k in 1..words.len() {
        let d = words[..k].join(" ").len().abs_diff(words[k..].join(" ").len());
        if d < diff {
            diff = d;
            best = k;
        }
    }
    (words[..best].join(" "), words[best..].join(" "))
}

// ---------------------------------------------------------------------------------------------
// The parts

fn wire(p: &Painter, mm: &Mm, from: At, to: At) {
    let (x0, x1) = (from[0].min(to[0]), from[0].max(to[0]));
    let (y0, y1) = (from[1].max(to[1]), from[1].min(to[1]));
    let across = x1 - x0 > y0 - y1;
    let (a, b) = if across {
        let y = (y0 + y1) / 2.0;
        (mm.at([x0, y]), mm.at([x1, y]))
    } else {
        let x = (x0 + x1) / 2.0;
        (mm.at([x, y0]), mm.at([x, y1]))
    };
    p.line_segment([a, b], Stroke::new(mm.g.s(1.5), hex(INK)));
}

fn engrave(p: &Painter, mm: &Mm, t: &Text) {
    let size = mm.s(t.size.unwrap_or(2.5) + FACE_BUMP);
    let c = mm.at(t.at);
    let r = if t.down {
        // letter over letter, a line each (writing-mode: vertical-lr, upright)
        let ls: Vec<char> = t.s.chars().collect();
        let n = ls.len() as f32;
        for (i, ch) in ls.iter().enumerate() {
            let y = c.y + (i as f32 - (n - 1.0) / 2.0) * size;
            text_at(p, Pos2::new(c.x, y), &ch.to_string(), size, 0.0, hex(INK), Align2::CENTER_CENTER);
        }
        Rect::from_center_size(c, Vec2::new(size, size * n))
    } else {
        text_at(p, c, &t.s, size, size * 0.02, hex(INK), Align2::CENTER_CENTER)
    };
    if map::on() {
        map::note(p.ctx(), "text", &t.s, "", r);
    }
}

/// 0 … 1 along a knob's travel for setting `v`.
fn to_t(k: &Knob, v: f32) -> f32 {
    let t = if k.log { (v / k.min).ln() / (k.max / k.min).ln() } else { (v - k.min) / (k.max - k.min) };
    let t = if k.reverse { 1.0 - t } else { t };
    if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
fn from_t(k: &Knob, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let t = if k.reverse { 1.0 - t } else { t };
    let v = if k.log { k.min * (k.max / k.min).powf(t) } else { k.min + t * (k.max - k.min) };
    match k.step {
        Some(s) if s > 0.0 => ((v / s).round() * s).clamp(k.min.min(k.max), k.max.max(k.min)),
        _ => v,
    }
}
fn angle(k: &Knob, t: f32) -> f32 {
    let (a, b) = k.arc.unwrap_or((-150.0, 150.0));
    (a + (b - a) * t.clamp(0.0, 1.0)).to_radians()
}
/// [highlight, body, edge] of a cap (the plugin kit's `Cap`, the XTM's CAPS)
fn cap_colours(cap: &str) -> [Color32; 3] {
    match cap {
        "green" => [hex(0x34d07d), hex(0x169853), hex(0x0b5c31)],
        "yellow" => [hex(0xffea4d), hex(0xe5b800), hex(0x9c7a00)],
        "amber" => [hex(0xffbf5a), hex(0xe88a00), hex(0x9c5a00)],
        "red" => [hex(0xff664d), hex(0xd93218), hex(0x871908)],
        "white" => [hex(0xffffff), hex(0xdce0e4), hex(0x9da3a9)],
        _ => [hex(0x4d525a), hex(0x22252a), hex(0x101215)],
    }
}
fn pointer_colour(cap: &str) -> Color32 {
    match cap {
        "yellow" | "amber" | "white" => hex(0x181b1e),
        "black" => hex(0xf3f5f8),
        _ => Color32::WHITE,
    }
}
const SKIRT: [(f32, u32); 3] = [(0.0, 0x3c4047), (0.65, 0x1d1f23), (1.0, 0x0b0c0e)];
fn skirt_stops() -> [(f32, Color32); 3] {
    SKIRT.map(|(t, c)| (t, hex(c)))
}

/// The Elma skirt's ribbed edge (`ribbedEdge`): n small rounded ribs round radius r, grooves `depth` in.
fn ribbed(c: Pos2, r: f32, n: usize, depth: f32, rot: f32) -> Vec<Pos2> {
    let pt = |rr: f32, a: f32| c + Vec2::new((a + rot).sin(), -(a + rot).cos()) * rr;
    let mut out = Vec::new();
    for i in 0..n {
        let tau = std::f32::consts::TAU;
        let a0 = i as f32 / n as f32 * tau;
        let a1 = (i as f32 + 0.6) / n as f32 * tau;
        let a2 = (i as f32 + 1.0) / n as f32 * tau;
        for s in 0..4 {
            out.push(pt(r, a0 + (a1 - a0) * s as f32 / 4.0));
        }
        // the groove: a quadratic through a control point `2·depth` in
        let p0 = pt(r, a1);
        let ctl = pt(r * (1.0 - 2.0 * depth), (a1 + a2) / 2.0);
        let p2 = pt(r, a2);
        for s in 0..4 {
            let t = s as f32 / 4.0;
            let q = p0.to_vec2() * (1.0 - t) * (1.0 - t) + ctl.to_vec2() * 2.0 * t * (1.0 - t) + p2.to_vec2() * t * t;
            out.push(q.to_pos2());
        }
    }
    out
}

fn knob(ui: &mut Ui, setter: &ParamSetter, wiring: &dyn Wiring, mm: &Mm, k: &Knob, id: Id) -> Response {
    let c = mm.at(k.at);
    let r = mm.s(k.d / 2.0);
    let bind = wiring.bind(&k.key);
    let hit = if k.on_ring { r * 2.0 } else { r * 2.3 };
    let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(hit)), id, if bind.is_some() { Sense::click_and_drag() } else { Sense::hover() });
    // the setting now (a word switch: its position), and what the knob turns
    let lid = id_of(&k.key, id);
    let v = match &bind {
        Some(b) => setting(b, ui, lid),
        None => 0f32.clamp(k.min.min(k.max), k.max.max(k.min)),
    };
    if let Some(b) = &bind {
        let acc = id.with("t");
        if resp.drag_started() {
            ui.ctx().data_mut(|m| m.insert_temp(acc, to_t(k, v)));
        }
        if resp.dragged() {
            let fine = ui.input(|i| i.modifiers.shift);
            let t = ui.ctx().data(|m| m.get_temp::<f32>(acc)).unwrap_or(to_t(k, v)) - resp.drag_delta().y * if fine { 0.0008 } else { 0.004 };
            let t = t.clamp(0.0, 1.0);
            ui.ctx().data_mut(|m| m.insert_temp(acc, t));
            let nv = from_t(k, t);
            if (nv - v).abs() > 1e-6 {
                put(b, ui, setter, lid, nv);
            }
        }
        if resp.double_clicked() {
            if let Bind::Param { ptr, .. } = b {
                // SAFETY: as `set`
                set(setter, *ptr, unsafe { ptr.default_normalized_value() });
            }
        }
        if resp.hovered() {
            let dy = ui.input(|i| i.raw_scroll_delta.y);
            if dy != 0.0 {
                let nv = match k.step {
                    Some(s) if s > 0.0 => {
                        let dir = if k.reverse { -dy.signum() } else { dy.signum() };
                        (v + dir * s).clamp(k.min.min(k.max), k.max.max(k.min))
                    }
                    _ => from_t(k, to_t(k, v) + dy.signum() * 0.01),
                };
                put(b, ui, setter, lid, nv);
            }
        }
    }
    let v = match &bind {
        Some(b) => setting(b, ui, lid),
        None => v,
    };
    let t = to_t(k, v);
    paint_knob(ui.painter(), mm, k, c, t);
    let said = match &bind {
        Some(Bind::Param { ptr, .. }) => unsafe { ptr.normalized_value_to_string(ptr.modulated_normalized_value(), true) },
        Some(_) => k.values.as_ref().and_then(|vs| vs.get(v.round() as usize).cloned()).unwrap_or_else(|| format!("{v}")),
        None => "the Audio Tap's (not in the plugin)".into(),
    };
    if map::on() {
        map::note(ui.ctx(), "knob", &k.label, &said, resp.rect);
    }
    resp.on_hover_text(format!("{}: {said}", k.label))
}

/// The faces that keep their own knobs (as on the XTM, insert-panel.ts OWN_KNOBS: "excep the M402 406", "and 401",
/// the M404's Marconi knobs); every other face turns the barrel Elma.
const OWN_KNOB_FACES: [&str; 4] = ["M401", "M402", "M404", "M406"];
thread_local! {
    /// The face being drawn keeps its own knobs (set by `module` for each face).
    static OWN_KNOBS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn paint_knob(p: &Painter, mm: &Mm, k: &Knob, c: Pos2, t: f32) {
    let r = mm.s(k.d / 2.0);
    let lr = mm.s(k.scale_r.unwrap_or(k.d / 2.0 + 3.5));
    let ink = hex(INK);
    let dir = |a: f32| Vec2::new(a.sin(), -a.cos());
    // ticks and legends
    let n = k.ticks.unwrap_or(11);
    let (t0, t1) = if k.scale_r.is_some() { (lr - mm.s(2.4), lr - mm.s(1.2)) } else { (r + mm.s(0.6), r + mm.s(1.7)) };
    if n > 1 {
        let st = Stroke::new(mm.s(0.3), ink);
        for i in 0..n {
            let d = dir(angle(k, i as f32 / (n - 1) as f32));
            p.line_segment([c + d * t0, c + d * t1], st);
        }
    }
    let fs = mm.s(if k.small { 2.55 } else { 3.01 });
    for (v, s) in &k.scale {
        let d = dir(angle(k, to_t(k, *v)));
        text_at(p, c + d * lr, &minus(s), fs, 0.0, ink, Align2::CENTER_CENTER);
    }
    let a = angle(k, t);
    let d = dir(a);
    let cap = k.cap.as_deref().unwrap_or("black");
    let [hi, body, edge] = cap_colours(cap);
    let cap_st = [(0.0, hi), (0.65, body), (1.0, edge)];
    let hilite = Stroke::new(mm.s(0.12), rgba(0x5a5f66, 0.5));
    let ptr = |len: f32| {
        p.add(egui::Shape::LineSegment { points: [c, c + d * r * len], stroke: Stroke::new(mm.s(0.45), pointer_colour(cap)) });
        p.circle_filled(c, mm.s(0.225), pointer_colour(cap));
        p.circle_filled(c + d * r * len, mm.s(0.225), pointer_colour(cap));
    };
    if k.on_ring {
        shade_circle(p, c, r, &|q| focal(q, c, r, 0.35, 0.3, &cap_st));
        p.circle_stroke(c, r, Stroke::new(mm.s(0.2), hex(0x0a0b0d)));
        p.circle_stroke(c, r * 0.96, hilite);
        ptr(0.9);
        return;
    }
    // the shadow under it
    p.circle_filled(c + Vec2::new(mm.s(0.35), mm.s(0.8)), r + mm.s(0.3), rgba(0, 0.28));
    let sk = skirt_stops();
    if k.wing {
        // the tabs (the guide's 200-unit knob: tab ±8 at 84 to ±5 at 56), the white pointer on the reading one
        let side = Vec2::new(-d.y, d.x);
        let wing_st = [(0.0, hex(0x15171a)), (0.35, hex(0x3a3d43)), (1.0, hex(0x0e0f12))];
        for s in [1.0f32, -1.0] {
            let pt = |w: f32, l: f32| c + d * (l * s * r) + side * (w * r);
            let poly = [pt(-0.118, 1.235), pt(0.118, 1.235), pt(0.074, 0.824), pt(-0.074, 0.824)];
            let mut mesh = Mesh::default();
            for q in &poly {
                // across the tab: its own x, left → right
                let w = (*q - c).dot(side) / r;
                mesh.vertices.push(Vertex { pos: *q, uv: WHITE_UV, color: stops(&wing_st, (w + 0.118) / 0.236) });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(mesh);
            p.add(PathShape::closed_line(poly.to_vec(), Stroke::new(mm.s(0.2), hex(0x090a0c))));
        }
        p.line_segment([c + d * r * 0.868, c + d * r * 1.206], Stroke::new(mm.s(0.4), hex(0xf3f5f8)));
        p.line_segment([c - d * r * 0.868, c - d * r * 1.206], Stroke::new(mm.s(0.2), hex(0x484b52)));
        shade_circle(p, c, r, &|q| focal(q, c, r, 0.4, 0.35, &sk));
        p.circle_stroke(c, r, Stroke::new(mm.s(0.3), hex(0x08090b)));
        p.circle_stroke(c, r * 0.972, hilite);
        p.circle_filled(c, r * 0.705, hex(0x141619));
        p.circle_stroke(c, r * 0.705, Stroke::new(mm.s(0.22), hex(0x090a0c)));
        return;
    }
    if !OWN_KNOBS.with(|o| o.get()) {
        // the barrel Elma on every knob, its double wing on a gain or a pan (user, 2026-12-14: "in the vst plugin we
        // need the elma style knobs"); the M401 / M402 / M404 / M406 faces keep their own, as on the XTM
        let [hi, body, edge] = cap_colours(cap);
        crate::elma_knob(p, c, r, a, [hi, body, edge, pointer_colour(cap)], crate::is_gain(&k.key, k.unit.as_deref().unwrap_or("")), mm.s(1.0));
        return;
    }
    // the ribbed skirt, turning with the knob (its light too: the gradient is on the turned outline)
    let ribs = ((k.d / 2.0 * 5.0).round() as usize).max(18);
    let outline = ribbed(c, r, ribs, 0.06, a);
    let (sa, ca) = a.sin_cos();
    shade(p, c, &outline, ((r / 2.0) as usize).clamp(6, 30), &|q| {
        // into the outline's own (unturned) box
        let v = q - c;
        let u = Pos2::new(c.x + v.x * ca + v.y * sa, c.y - v.x * sa + v.y * ca);
        focal(u, c, r, 0.4, 0.35, &sk)
    });
    p.add(PathShape::closed_line(outline, PathStroke::new(mm.s(0.3), hex(0x08090b))));
    p.circle_filled(c, r * 0.8, hex(0x141619));
    p.circle_stroke(c, r * 0.8, Stroke::new(mm.s(0.22), hex(0x090a0c)));
    shade_circle(p, c, r * 0.68, &|q| focal(q, c, r * 0.68, 0.35, 0.3, &cap_st));
    p.circle_stroke(c, r * 0.68, Stroke::new(mm.s(0.2), hex(0x0a0b0d)));
    p.circle_stroke(c, r * 0.66, hilite);
    ptr(0.66);
}

fn push(ui: &mut Ui, setter: &ParamSetter, wiring: &dyn Wiring, mm: &Mm, b: &Push, id: Id) -> Response {
    let c = mm.at(b.at);
    let r = mm.s(b.d / 2.0);
    let bind = wiring.bind(&b.key);
    let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(2.0 * r)), id, if bind.is_some() { Sense::click() } else { Sense::hover() });
    let on_now = |ui: &Ui| match (&bind, b.value) {
        (Some(bd), Some(v)) => (setting(bd, ui, id_of(&b.key, id)) - v).abs() < 0.5,
        (Some(bd), None) => setting(bd, ui, id_of(&b.key, id)) > 0.5,
        (None, _) => false,
    };
    if resp.clicked() {
        if let Some(bd) = &bind {
            let was = on_now(ui);
            match b.value {
                Some(v) => put(bd, ui, setter, id_of(&b.key, id), v),
                None => put(bd, ui, setter, id_of(&b.key, id), if was { 0.0 } else { 1.0 }),
            }
        }
    }
    let on = on_now(ui);
    let p = ui.painter();
    let g = &mm.g;
    let (st, rr): (Vec<(f32, Color32)>, f32) = {
        let s = match b.colour.as_str() {
            "red" => vec![(0.0, hex(0xff8a75)), (0.55, hex(0xd93218)), (1.0, hex(0x871908))],
            "black" => vec![(0.0, hex(0x5a6068)), (0.6, hex(0x202327)), (1.0, hex(0x0e1012))],
            _ => vec![(0.0, hex(0xffffff)), (0.65, hex(0xd5d9de)), (1.0, hex(0x8c9298))],
        };
        (if on { s.into_iter().map(|(t, c)| (t, brightness(c, 0.9))).collect() } else { s }, if on { r * 0.92 } else { r })
    };
    if on {
        soft_circle(p, c, rr, g.s(1.0), rgba(0, 0.6));
    } else {
        soft_circle(p, c + Vec2::new(0.0, g.s(2.0)), rr, g.s(3.0), rgba(0, 0.55));
    }
    let inner = rr - g.s(1.0);
    let (ish, iblur, ia) = if on { (g.s(1.0), g.s(3.0), 0.55) } else { (-g.s(1.0), g.s(2.0), 0.35) };
    shade_circle(p, c, rr, &|q| {
        let base = css_radial(q, c, rr, (0.35, 0.30), &st);
        // the inset shadow: where the cap, moved by the shadow's offset, no longer covers
        let d = rr - (q - (c + Vec2::new(0.0, ish))).length();
        let s = (1.0 - (d / iblur).clamp(0.0, 1.0)) * ia;
        lerp(base, Color32::BLACK, s)
    });
    p.circle_stroke(c, inner + g.s(0.5), Stroke::new(g.s(1.0), hex(0x0c0d0e)));
    if map::on() {
        map::note(ui.ctx(), "push", &b.label, if on { "in" } else { "out" }, resp.rect);
    }
    resp.on_hover_text(if bind.is_some() { b.label.clone() } else { format!("{}: the Audio Tap's (not in the plugin)", b.label) })
}
/// A local setting is kept under the key's own id, shared by every key of its set.
fn id_of(key: &str, _id: Id) -> Id {
    Id::new(("wbs-local", key.to_string()))
}

fn lamp(ui: &Ui, wiring: &dyn Wiring, mm: &Mm, l: &Lamp) {
    let c = mm.at(l.at);
    let r = mm.s(l.size.unwrap_or(4.6)) / 2.0;
    let meter = l.meter.as_ref().is_none_or(|m| wiring.meter(m) > 0.5);
    let when = l.when.iter().all(|k| wiring.bind(k).is_some_and(|b| setting(&b, ui, id_of(k, Id::NULL)) > 0.5));
    let lit = meter && when;
    let (off_hi, off, hi, led, glow) = match l.colour.as_str() {
        "green" => (0x0d4a22, 0x062812, 0x75ffad, 0x12a84e, rgba(0x22c55e, 0.75)),
        "amber" => (0x5a3e00, 0x2e2000, 0xffe875, 0xd99b00, rgba(0xf59e0b, 0.75)),
        _ => (0x6e1406, 0x3a0a02, 0xff8a75, 0xd41e08, rgba(0xef4444, 0.75)),
    };
    let p = ui.painter();
    let g = &mm.g;
    if lit {
        soft_circle(p, c, r + g.s(1.0), g.s(5.0), glow);
    }
    let st = if lit { [(0.0, hex(hi)), (0.6, hex(led)), (1.0, hex(off))] } else { [(0.0, hex(off_hi)), (0.7, hex(off)), (1.0, Color32::BLACK)] };
    shade_circle(p, c, r, &|q| css_radial(q, c, r, (0.4, 0.35), &st));
    p.circle_stroke(c, r - g.s(0.5), Stroke::new(g.s(1.0), hex(0x141618)));
    if map::on() {
        map::note(ui.ctx(), "led", &l.label, if lit { "on" } else { "off" }, Rect::from_center_size(c, Vec2::splat(2.0 * r)));
    }
}

// ---------------------------------------------------------------------------------------------
// The edgewise VU (the M466M / M467 movement), in its own 144 × 420 drawing (18 … 162, 10 … 430) stretched to its hole

/// −20 … +3 VU → the card's y
fn vu_y(db: f32) -> f32 {
    const P: [(f32, f32); 12] = [(-20.0, 375.0), (-10.0, 347.0), (-7.0, 325.0), (-5.0, 301.0), (-4.0, 279.0), (-3.0, 256.0), (-2.0, 231.0), (-1.0, 205.0), (0.0, 178.0), (1.0, 146.0), (2.0, 112.0), (3.0, 74.0)];
    if db <= -20.0 || !db.is_finite() {
        return 375.0;
    }
    if db >= 3.0 {
        return 74.0;
    }
    for w in P.windows(2) {
        let ((d1, y1), (d2, y2)) = (w[0], w[1]);
        if db <= d2 {
            return y1 + (db - d1) / (d2 - d1) * (y2 - y1);
        }
    }
    178.0
}

#[derive(Clone, Copy)]
struct Vane {
    y: f32,
    v: f32,
    t: f64,
}

fn vu(ui: &Ui, wiring: &dyn Wiring, mm: &Mm, v: &Vu, id: Id) {
    let g = &mm.g;
    // sized from the panel's width only, the same VU on every module (vuSize)
    let w = g.s(v.w / mm.w * mm.pw);
    let h = g.s(v.h / mm.w * mm.pw);
    let c = mm.at(v.at);
    let bx = Rect::from_center_size(c, Vec2::new(w, h));
    let (sx, sy) = (w / 144.0, h / 420.0);
    let at = |x: f32, y: f32| Pos2::new(bx.left() + (x - 18.0) * sx, bx.top() + (y - 10.0) * sy);
    let rect = |x: f32, y: f32, rw: f32, rh: f32| Rect::from_min_max(at(x, y), at(x + rw, y + rh));
    let p = ui.painter();
    let ss = sx.min(sy);
    // the bezel
    p.rect_filled(rect(18.0, 10.0, 144.0, 420.0), 4.0 * ss, hex(0x0b0b0c));
    let metal = [(0.0, hex(0x4e4c47)), (0.08, hex(0xb8b3a6)), (0.2, hex(0x6e6b63)), (0.8, hex(0x6e6b63)), (0.92, hex(0xc9c4b6)), (1.0, hex(0x3a3834))];
    linear_rect(p, rect(22.0, 14.0, 136.0, 412.0), &metal, true);
    p.rect_stroke(rect(22.0, 14.0, 136.0, 412.0), 3.0 * ss, Stroke::new(1.5 * ss, hex(0x222222)), egui::StrokeKind::Middle);
    p.rect_filled(rect(28.0, 20.0, 124.0, 400.0), 2.0 * ss, hex(0x2b2823));
    // the card behind its lens: the meters' cream under their amber lamps (sampled from the XTM's dial)
    let lens = rect(32.0, 23.0, 116.0, 394.0);
    let cp = p.with_clip_rect(lens.intersect(p.clip_rect()));
    linear_rect(&cp, rect(28.0, 20.0, 124.0, 400.0), &[(0.0, hex(0xe6b766)), (0.1, hex(0xf2b852)), (0.3, hex(0xf6bf55)), (0.5, hex(0xf7c662)), (0.68, hex(0xf9d27c)), (0.9, hex(0xf8cf7a)), (1.0, hex(0xdfb877))], false);
    linear_rect(&cp, rect(28.0, 20.0, 23.0, 400.0), &[(0.0, hex(0x171512)), (0.35, hex(0x2c2822)), (0.75, hex(0x5a4a32)), (1.0, hex(0x9a7c4a))], true);
    cp.line_segment([at(51.0, 20.0), at(51.0, 420.0)], Stroke::new(ss, hex(0x5c5446)));
    // the scale
    let red = hex(0xb8291c);
    let ink = hex(0x262420);
    let line = |x1: f32, y: f32, wd: f32, col: Color32| cp.line_segment([at(x1, y), at(128.0, y)], Stroke::new(wd * sy, col));
    let label = |x: f32, y: f32, s: &str, size: f32, col: Color32| {
        // text-anchor end at its baseline
        text_at(&cp, at(x, y - size * 0.36), s, size * sy, 0.0, col, Align2::RIGHT_CENTER);
    };
    line(94.0, 74.0, 2.2, red);
    cp.line_segment([at(128.0, 74.0), at(128.0, 178.0)], Stroke::new(2.8 * sx, red));
    label(89.0, 79.0, "+3", 14.0, red);
    line(104.0, 112.0, 2.0, red);
    label(98.0, 117.0, "+2", 14.0, red);
    line(108.0, 146.0, 2.0, red);
    label(102.0, 151.0, "+1", 14.0, red);
    line(112.0, 178.0, 2.2, red);
    cp.line_segment([at(128.0, 178.0), at(128.0, 375.0)], Stroke::new(1.8 * sx, ink));
    line(104.0, 178.0, 2.0, ink);
    label(98.0, 183.0, "0", 15.0, ink);
    label(82.0, 182.0, "VU", 10.0, ink);
    for y in [205.0, 231.0, 256.0, 279.0] {
        line(112.0, y, 1.5, ink);
    }
    line(104.0, 301.0, 1.9, ink);
    label(98.0, 305.0, "-5", 13.0, ink);
    line(113.0, 325.0, 1.4, ink);
    line(104.0, 347.0, 1.8, ink);
    label(98.0, 351.0, "-10", 12.0, ink);
    line(106.0, 375.0, 1.6, ink);
    label(100.0, 379.0, "-20", 11.0, ink);
    // the dial's WBS logo
    draw_logo(&cp, &|(x, y)| at(66.0 + x * 0.73, 36.4 + y * 0.73), hex(0x3b362e));
    // the vane, its spring and damping (moveVane)
    let now = ui.input(|i| i.time);
    let target = vu_y(wiring.meter(&v.meter));
    let mut st = ui.ctx().data(|m| m.get_temp::<Vane>(id)).unwrap_or(Vane { y: vu_y(-20.0), v: 0.0, t: now });
    let dt = ((now - st.t) as f32).clamp(0.0, 0.05);
    st.v = (st.v + (target - st.y) * 175.0 * dt) * (-22.5 * dt).exp();
    st.y += st.v * dt;
    st.t = now;
    ui.ctx().data_mut(|m| m.insert_temp(id, st));
    let rot = ((st.y - 178.0) / 197.0 * 3.2).to_radians();
    let (sn, cs) = rot.sin_cos();
    let vp = |x: f32, y: f32| {
        let (dx, dy) = (x - 26.0, y);
        at(26.0 + dx * cs - dy * sn, st.y + dx * sn + dy * cs)
    };
    cp.add(egui::Shape::convex_polygon(vec![vp(30.0, 4.0), vp(86.0, 4.0), vp(86.0, 8.0), vp(30.0, 9.0)], rgba(0, 0.32), Stroke::NONE));
    let vane = [(0.0, hex(0xff5a36)), (0.45, hex(0xd92b14)), (1.0, hex(0x8c1507))];
    let mut mesh = Mesh::default();
    for (x, y) in [(26.0, -3.5), (85.0, -1.8), (85.0, 1.8), (26.0, 3.5)] {
        mesh.vertices.push(Vertex { pos: vp(x, y), uv: WHITE_UV, color: stops(&vane, (y + 3.5) / 7.0) });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    cp.add(mesh);
    cp.line_segment([vp(28.0, -1.5), vp(84.0, -0.8)], Stroke::new(0.8 * sy, rgba(0xff9c85, 0.8)));
    cp.add(egui::Shape::convex_polygon(vec![vp(26.0, -7.0), vp(40.0, -7.0), vp(40.0, 7.0), vp(26.0, 7.0)], hex(0x7a1509), Stroke::NONE));
    if (target - st.y).abs() > 0.01 || st.v.abs() > 0.01 {
        ui.ctx().request_repaint();
    }
    // the glass: the dome's light across and down, the lens' bright edges, the bezel's line
    let dome_h = [(0.0, rgba(0, 0.45)), (0.06, rgba(0xfff9e6, 0.45)), (0.13, rgba(0xffffff, 0.1)), (0.24, rgba(0xffffff, 0.3)), (0.34, rgba(0xffffff, 0.05)), (0.68, rgba(0, 0.03)), (0.86, rgba(0xfff6d6, 0.25)), (0.94, rgba(0xffffff, 0.45)), (1.0, rgba(0, 0.5))];
    let dome_v = [(0.0, rgba(0xffffff, 0.55)), (0.04, rgba(0x1a1712, 0.3)), (0.1, rgba(0xffffff, 0.12)), (0.5, rgba(0xffffff, 0.0)), (0.9, rgba(0xffffff, 0.12)), (0.96, rgba(0x1a1712, 0.3)), (1.0, rgba(0xffffff, 0.55))];
    linear_rect(&cp, rect(28.0, 20.0, 124.0, 400.0), &dome_h, true);
    linear_rect(&cp, rect(28.0, 20.0, 124.0, 400.0), &dome_v, false);
    let curve = |y0: f32, ym: f32| {
        let pts: Vec<Pos2> = (0..=16)
            .map(|i| {
                let t = i as f32 / 16.0;
                let x = 32.0 + 116.0 * t;
                let y = (1.0 - t) * (1.0 - t) * y0 + 2.0 * t * (1.0 - t) * ym + t * t * y0;
                at(x, y)
            })
            .collect();
        p.add(PathShape::line(pts, PathStroke::new(2.0 * sy, rgba(0xffffff, 0.65))));
    };
    curve(25.0, 19.0);
    curve(415.0, 421.0);
    p.rect_stroke(rect(22.0, 14.0, 136.0, 412.0), 3.0 * ss, Stroke::new(1.5 * ss, hex(0x111111)), egui::StrokeKind::Middle);
    if map::on() {
        map::note(ui.ctx(), "vu", "VU", &format!("{:.1}", wiring.meter(&v.meter)), bx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_split_at_the_slash_or_the_middle() {
        assert_eq!(split_title("COMP / LIMITER"), ("COMP".into(), "LIMITER".into()));
        assert_eq!(split_title("HI-LO PASS EQ"), ("HI-LO".into(), "PASS EQ".into()));
    }

    #[test]
    fn knob_travel_round_trips() {
        let k: Knob = serde_json::from_str(r#"{"key":"x","label":"X","at":[0,0],"d":11,"min":0.1,"max":5,"log":true}"#).unwrap();
        for v in [0.1f32, 0.5, 2.0, 5.0] {
            assert!((from_t(&k, to_t(&k, v)) - v).abs() < 1e-4);
        }
        let r: Knob = serde_json::from_str(r#"{"key":"x","label":"X","at":[0,0],"d":11,"min":1.5,"max":10,"log":true,"reverse":true,"step":0.1}"#).unwrap();
        assert!(to_t(&r, 10.0) < 1e-6 && (to_t(&r, 1.5) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn vu_scale_is_the_xtms() {
        assert_eq!(vu_y(0.0), 178.0);
        assert_eq!(vu_y(-30.0), 375.0);
        assert_eq!(vu_y(5.0), 74.0);
    }

    #[test]
    fn a_face_reads() {
        let f = FaceDef::from_json(
            r#"{"id":"M0","model":"M0","label":"Test / Face","panel":{"w":40,"top":100,"bottom":10,"items":[
            {"kind":"knob","key":"a","label":"A","at":[10,50],"d":11,"min":0,"max":1,"scale":[[0,"-1"]]},
            {"kind":"push","key":"b","label":"B","at":[10,20],"d":8,"colour":"red","value":1},
            {"kind":"led","label":"L","at":[20,20],"colour":"green","when":["b"]},
            {"kind":"wire","from":[10,20],"to":[20,20]},
            {"kind":"text","at":[5,5],"s":"EQ","down":true},
            {"kind":"vu","at":[20,80],"w":22,"h":80,"meter":"vu"},
            {"kind":"html","key":"tape","at":[1,1],"w":3}]}}"#,
        );
        assert_eq!(f.brand, "WBS");
        assert_eq!(f.keys(), vec!["a", "b"]);
    }
}

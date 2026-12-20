// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! A module's face as the XTM (Ward-Beck XTM console) draws it (xtm.wbsps.ca, the FILTERS and COMPRESSOR racks).
//!
//! One source for the layout: the XTM's panel definition (`InsertFace.panel`, `src/modules/insert-rack.ts`), written
//! to `face.json` beside each plugin crate by the XTM's `tools/plugin-faces.mjs`. Every part is where the website puts
//! it and looks as the website's CSS (Cascading Style Sheets) / SVG (Scalable Vector Graphics) draws it, with egui
//! shapes (no images, sharp at any size):
//!
//! - the module: 175 × 574.2 units (the XTM's one-wide 3U module, before its zoom), the Ward-Beck.ca rack grey,
//!   silver trims down both edges, the brand top left, a mini black Robertson screw top centre, the model number
//!   top right, what it does at the foot either side of the bottom screw;
//! - its panel: the band 9 … 166 across and 26 … 550.2 down, the definition's millimetres placed in it as the style
//!   sheet places them (left: across over width, top: top less the height over the span), sizes in module units
//!   per millimetre, the smaller of the two scales;
//! - knobs (ribbed Bakelite skirt, the stepped inner ring, the coloured cap and its index line; or the winged ring of
//!   a concentric pair with the small knob on it), push keys, lamps, engraving, the wires between keys and lamps, and
//!   the edgewise VU (volume unit) meter.
//!
//! Under the module a strip of the rack carries the WBS (Ward-Beck Systems) logo bottom right, a link to ward-beck.ca.

use crate::egui::epaint::{Mesh, PathShape, PathStroke, Vertex, WHITE_UV};
use crate::egui::text::{LayoutJob, TextFormat};
use crate::egui::{self, Align2, Color32, Context, FontFamily, FontId, Id, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
use crate::{logo, map, open_url, WARD_BECK_URL};
use nih_plug::prelude::{Param, ParamPtr, ParamSetter};
use serde::Deserialize;

/// The module, in the XTM's units (its style-sheet pixels before the rack's zoom).
pub const MODULE_WIDTH: f32 = 175.0;
pub const MODULE_HEIGHT: f32 = 574.2;
/// The strip of rack under the module that carries the WBS logo.
pub const RAIL: f32 = 22.0;
/// The panel inside the module (`.ir-panel`): left, top, width, height.
const PANEL: (f32, f32, f32, f32) = (9.0, 26.0, 157.0, 524.2);
/// Every face's lettering 2 points larger than drawn (`FACE_BUMP`), in the panel's millimetres.
const FACE_BUMP: f32 = 2.0 * 25.4 / 72.0;

/// The font every engraving is set in: a bold grotesque metric-compatible with the website's Helvetica / Arial.
const BOLD: &str = "wbs-bold";
static BOLD_FONT_FILE: &[u8] = include_bytes!("../fonts/LiberationSans-Bold.ttf");

// ---------------------------------------------------------------------------------------------
// The definition (face.json)

/// One module's face: what `tools/plugin-faces.mjs` writes.
#[derive(Clone, Debug, Deserialize)]
pub struct FaceDefinition {
    pub id: String,
    pub model: String,
    #[serde(default = "wbs")]
    pub brand: String,
    /// what the module does, printed at its foot
    pub label: String,
    pub panel: PanelDefinition,
    /// modules wide (the M462P is 2, the M402G 3): the module and its panel grow sideways by MODULE_WIDTH each
    #[serde(default = "one")]
    pub units: f32,
}
fn wbs() -> String {
    "WBS".into()
}
fn one() -> f32 {
    1.0
}

impl FaceDefinition {
    /// The module's width in the XTM's units.
    pub fn width(&self) -> f32 {
        MODULE_WIDTH * self.units.max(1.0)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct PanelDefinition {
    #[serde(rename = "w")]
    pub width: f32,
    pub top: f32,
    pub bottom: f32,
    pub items: Vec<Item>,
}

/// A point on the panel in millimetres: across from its left edge, up from its bottom.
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
    /// the skirt's diameter, millimetres
    #[serde(rename = "d")]
    pub diameter: f32,
    #[serde(rename = "min")]
    pub minimum: f32,
    #[serde(rename = "max")]
    pub maximum: f32,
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
    /// a switch over words: each position reads the word at its own place in the list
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
    pub scale_radius: Option<f32>,
    #[serde(default)]
    pub small: bool,
    /// its unit ("dB" on the wire: a gain in decibels, on the Elma double wing)
    #[serde(default)]
    pub unit: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Push {
    pub key: String,
    pub label: String,
    pub at: At,
    #[serde(rename = "d")]
    pub diameter: f32,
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
    #[serde(rename = "s")]
    pub lettering: String,
    #[serde(default)]
    pub size: Option<f32>,
    /// letter over letter
    #[serde(default)]
    pub down: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Vu {
    pub at: At,
    #[serde(rename = "w")]
    pub width: f32,
    #[serde(rename = "h")]
    pub height: f32,
    pub meter: String,
    #[serde(default)]
    pub square: bool,
}

impl FaceDefinition {
    /// Reads a face.json; panics with the reason on a bad one (it is compiled in: the crate's test catches it).
    pub fn from_json(json: &str) -> Self {
        serde_json::from_str(json).unwrap_or_else(|parse_error| panic!("face.json: {parse_error}"))
    }

    /// Every setting a part of the face turns or reads (knobs, keys, lamps' `when`), each once.
    pub fn keys(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for item in &self.panel.items {
            let item_keys: Vec<&str> = match item {
                Item::Knob(knob_part) => vec![&knob_part.key],
                Item::Push(push_part) => vec![&push_part.key],
                Item::Led(lamp_part) => lamp_part.when.iter().map(|setting_key| setting_key.as_str()).collect(),
                _ => vec![],
            };
            for key in item_keys {
                if !out.contains(&key) {
                    out.push(key);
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
    Param { parameter_pointer: ParamPtr, to: fn(f32) -> f32, from: fn(f32) -> f32 },
    /// interlocked keys, one parameter (a BoolParam) for each value 0, 1, 2 … of the face's setting
    Radio(Vec<ParamPtr>),
    /// kept by the panel alone (a meter's own keys), starting at this value
    Local(f32),
}

impl Bind {
    pub fn param<Parameter: Param>(parameter: &Parameter) -> Self {
        Bind::Param { parameter_pointer: parameter.as_ptr(), to: |value| value, from: |value| value }
    }
    /// a parameter whose plain value is not the face's setting (an index into the setting's values, and so on)
    pub fn mapped<Parameter: Param>(parameter: &Parameter, to: fn(f32) -> f32, from: fn(f32) -> f32) -> Self {
        Bind::Param { parameter_pointer: parameter.as_ptr(), to, from }
    }
    pub fn radio<Parameter: Param>(parameters: &[&Parameter]) -> Self {
        Bind::Radio(parameters.iter().map(|parameter| parameter.as_ptr()).collect())
    }
}

/// The plugin's side of a face: its settings by the face's keys, its meters by name.
pub trait Wiring {
    /// The parameter behind setting `key`; None: the part is drawn, at rest, and does nothing (the XTM has it, the
    /// plugin does not).
    fn bind(&self, key: &str) -> Option<Bind>;
    /// Meter `name` now: a lamp is lit above 0.5; a VU meter reads VU decibels.
    fn meter(&self, name: &str) -> f32;
}

fn set(setter: &ParamSetter, parameter_pointer: ParamPtr, normalized: f32) {
    // SAFETY: the pointers come from the plugin's own `Params`, alive for as long as its editor
    unsafe {
        setter.raw_context.raw_begin_set_parameter(parameter_pointer);
        setter.raw_context.raw_set_parameter_normalized(parameter_pointer, normalized);
        setter.raw_context.raw_end_set_parameter(parameter_pointer);
    }
}
fn plain(parameter_pointer: ParamPtr) -> f32 {
    // SAFETY: as `set`
    unsafe { parameter_pointer.modulated_plain_value() }
}

/// A setting's value now, as the face counts it.
fn setting(binding: &Bind, ui: &Ui, id: Id) -> f32 {
    match binding {
        Bind::Param { parameter_pointer, to, .. } => to(plain(*parameter_pointer)),
        Bind::Radio(parameters) => parameters.iter().position(|parameter| plain(*parameter) > 0.5).unwrap_or(0) as f32,
        Bind::Local(default_value) => ui.ctx().data(|storage| storage.get_temp::<f32>(id)).unwrap_or(*default_value),
    }
}
fn put(binding: &Bind, ui: &Ui, setter: &ParamSetter, id: Id, value: f32) {
    match binding {
        Bind::Param { parameter_pointer, from, .. } => {
            // SAFETY: as `set`
            let normalized = unsafe { parameter_pointer.preview_normalized(from(value)) };
            set(setter, *parameter_pointer, normalized);
        }
        Bind::Radio(parameters) => {
            let chosen = value.round().max(0.0) as usize;
            for (key_index, parameter) in parameters.iter().enumerate() {
                let want = if key_index == chosen { 1.0 } else { 0.0 };
                if (plain(*parameter) > 0.5) != (want > 0.5) || key_index == chosen {
                    set(setter, *parameter, want);
                }
            }
        }
        Bind::Local(_) => ui.ctx().data_mut(|storage| storage.insert_temp(id, value)),
    }
}

// ---------------------------------------------------------------------------------------------
// Colour and shading

fn colour_of(code: u32) -> Color32 {
    Color32::from_rgb((code >> 16) as u8, (code >> 8) as u8, code as u8)
}
/// A colour with alpha, premultiplied in gamma space as the browser blends it (egui's own `from_rgba_unmultiplied`
/// premultiplies in linear space, which the renderer then blends in gamma: a faint white would come out bright).
fn rgba(code: u32, alpha: f32) -> Color32 {
    let alpha = alpha.clamp(0.0, 1.0);
    let premultiply = |channel: u32| ((channel & 0xff) as f32 * alpha).round() as u8;
    Color32::from_rgba_premultiplied(premultiply(code >> 16), premultiply(code >> 8), premultiply(code), (alpha * 255.0).round() as u8)
}
/// Between two (premultiplied) colours.
fn mix_colours(from: Color32, to: Color32, fraction: f32) -> Color32 {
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
fn gradient_at(gradient_stops: &[(f32, Color32)], position: f32) -> Color32 {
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
fn brightness(colour: Color32, factor: f32) -> Color32 {
    let scale_channel = |channel: u8| (channel as f32 * factor).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(scale_channel(colour.r()), scale_channel(colour.g()), scale_channel(colour.b()), colour.a())
}

/// Fills the region inside `outline` (star-shaped round `centre`) with a colour for each point: rings from the centre
/// out to the outline, the colour worked out at every vertex.
fn shade(painter: &Painter, centre: Pos2, outline: &[Pos2], rings: usize, colour_at: &dyn Fn(Pos2) -> Color32) {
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
fn shade_circle(painter: &Painter, centre: Pos2, radius: f32, colour_at: &dyn Fn(Pos2) -> Color32) {
    if radius <= 0.0 {
        return;
    }
    shade(painter, centre, &circle_points(centre, radius, segment_count(radius)), ((radius / 2.0) as usize).clamp(6, 40), colour_at);
}

/// A vector drawing's radial gradient (objectBoundingBox, centre at half the box, radius half the box) with its focal
/// point at (`focus_across`, `focus_down`) of the box: the colour at `point` of the circle (`centre`, `radius`).
fn focal(point: Pos2, centre: Pos2, radius: f32, focus_across: f32, focus_down: f32, gradient_stops: &[(f32, Color32)]) -> Color32 {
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
fn css_radial(point: Pos2, centre: Pos2, radius: f32, at: (f32, f32), gradient_stops: &[(f32, Color32)]) -> Color32 {
    let gradient_centre = Pos2::new(centre.x - radius + 2.0 * radius * at.0, centre.y - radius + 2.0 * radius * at.1);
    let corner_across = at.0.max(1.0 - at.0) * 2.0 * radius;
    let corner_down = at.1.max(1.0 - at.1) * 2.0 * radius;
    gradient_at(gradient_stops, (point - gradient_centre).length() / (corner_across * corner_across + corner_down * corner_down).sqrt())
}
/// A soft round shadow: `colour` at the full alpha inside radius less blur, gone at radius plus blur.
fn soft_circle(painter: &Painter, centre: Pos2, radius: f32, blur: f32, colour: Color32) {
    let outer = radius + blur;
    shade_circle(painter, centre, outer, &|point| {
        let distance = (point - centre).length();
        let fade = ((outer - distance) / (2.0 * blur).max(1e-3)).clamp(0.0, 1.0);
        colour.gamma_multiply(fade * fade * (3.0 - 2.0 * fade))
    });
}
/// A linear gradient over a rectangle, across (left → right) or down.
fn linear_rectangle(painter: &Painter, rectangle: Rect, gradient_stops: &[(f32, Color32)], across: bool) {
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
fn draw_logo(painter: &Painter, at: &dyn Fn((f32, f32)) -> Pos2, colour: Color32) {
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
fn has_bold(context: &Context) -> bool {
    context.fonts(|fonts| fonts.families().iter().any(|family| *family == FontFamily::Name(BOLD.into())))
}
fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Text centred on `centre` with `spacing` between letters.
fn text_at(painter: &Painter, centre: Pos2, text: &str, size: f32, spacing: f32, colour: Color32, align: Align2) -> Rect {
    let job = LayoutJob::single_section(text.to_string(), TextFormat { font_id: bold(size), color: colour, extra_letter_spacing: spacing, ..Default::default() });
    let galley = painter.ctx().fonts(|fonts| fonts.layout_job(job));
    let placed = align.anchor_size(centre, galley.size());
    painter.galley(placed.min, galley, colour);
    placed
}
fn text_width(context: &Context, text: &str, size: f32, spacing: f32) -> f32 {
    let job = LayoutJob::single_section(text.to_string(), TextFormat { font_id: bold(size), extra_letter_spacing: spacing, ..Default::default() });
    context.fonts(|fonts| fonts.layout_job(job)).size().x
}
/// a true minus sign, never a hyphen (the style guide)
fn minus(text: &str) -> String {
    text.strip_prefix('-').map_or_else(|| text.to_string(), |rest| format!("−{rest}"))
}

// ---------------------------------------------------------------------------------------------
// The module on screen

const INK: u32 = 0xe6eaee;

/// Modules side by side on screen (a plugin's face, and a meter module beside it if it has one).
pub struct Rack {
    pub faces: Vec<FaceDefinition>,
}

/// Where one module is on screen.
#[derive(Clone, Copy)]
struct ModuleGeometry {
    origin: Pos2,
    pixels_per_unit: f32,
}
impl ModuleGeometry {
    fn at(&self, across: f32, down: f32) -> Pos2 {
        Pos2::new(self.origin.x + across * self.pixels_per_unit, self.origin.y + down * self.pixels_per_unit)
    }
    /// module units → screen pixels
    fn pixels(&self, units: f32) -> f32 {
        units * self.pixels_per_unit
    }
}

/// The panel's millimetres inside one module.
#[derive(Clone, Copy)]
struct PanelMillimetres {
    geometry: ModuleGeometry,
    /// the definition's panel width, millimetres
    width: f32,
    top: f32,
    span: f32,
    /// module units per millimetre
    units_per_millimetre: f32,
    /// the panel's width in module units (PANEL.2, and MODULE_WIDTH more for each module unit past the first)
    width_units: f32,
}
impl PanelMillimetres {
    fn new(geometry: ModuleGeometry, panel: &PanelDefinition, units: f32) -> Self {
        let span = panel.top - panel.bottom;
        let width_units = PANEL.2 + MODULE_WIDTH * (units.max(1.0) - 1.0);
        PanelMillimetres {
            geometry,
            width: panel.width,
            top: panel.top,
            span,
            units_per_millimetre: (width_units / panel.width).min(PANEL.3 / span),
            width_units,
        }
    }
    fn at(&self, point: At) -> Pos2 {
        self.geometry.at(PANEL.0 + point[0] / self.width * self.width_units, PANEL.1 + (self.top - point[1]) / self.span * PANEL.3)
    }
    /// millimetres → screen pixels
    fn pixels(&self, millimetres: f32) -> f32 {
        self.geometry.pixels(millimetres * self.units_per_millimetre)
    }
}

impl Rack {
    /// One module from its face.json.
    pub fn new(face_json: &str) -> Self {
        Rack { faces: vec![FaceDefinition::from_json(face_json)] }
    }
    /// Modules side by side (a module and its meter).
    pub fn of(faces: &[&str]) -> Self {
        Rack { faces: faces.iter().map(|json| FaceDefinition::from_json(json)).collect() }
    }

    /// The editor's window for this rack at `scale` screen pixels per module unit.
    pub fn size(&self, scale: f32) -> (u32, u32) {
        ((self.width() * scale).round() as u32, ((MODULE_HEIGHT + RAIL) * scale).round() as u32)
    }

    /// The modules' widths together, in the XTM's units.
    pub fn width(&self) -> f32 {
        self.faces.iter().map(|face| face.width()).sum()
    }

    /// Draws the rack in `ui`'s whole room and handles its knobs and keys.
    pub fn show(&self, ui: &mut Ui, setter: &ParamSetter, wiring: &dyn Wiring) {
        let context = ui.ctx().clone();
        let room = ui.max_rect();
        ui.painter().rect_filled(room, 0.0, colour_of(0x050506));
        if !has_bold(&context) {
            setup(&context);
            context.request_repaint();
            return;
        }
        let module_count = self.width() / MODULE_WIDTH;
        let pixels_per_unit = (room.width() / (MODULE_WIDTH * module_count)).min(room.height() / (MODULE_HEIGHT + RAIL));
        let size = Vec2::new(MODULE_WIDTH * module_count * pixels_per_unit, (MODULE_HEIGHT + RAIL) * pixels_per_unit);
        let origin = Pos2::new(room.center().x - size.x / 2.0, room.center().y - size.y / 2.0);
        let mut offset = 0.0;
        for (face_index, face) in self.faces.iter().enumerate() {
            let geometry = ModuleGeometry { origin: origin + Vec2::new(offset * pixels_per_unit, 0.0), pixels_per_unit };
            self.module(ui, setter, wiring, face, geometry, face_index);
            offset += face.width();
        }
        self.rail(ui.painter(), ModuleGeometry { origin, pixels_per_unit }, module_count);
        if map::on() {
            map::note(&context, "panel", &self.faces[0].model, "", Rect::from_min_size(origin, size));
        }
    }

    /// The rack under the modules, the WBS logo bottom right (a click opens ward-beck.ca).
    fn rail(&self, painter: &Painter, geometry: ModuleGeometry, module_count: f32) {
        let top = geometry.at(0.0, MODULE_HEIGHT);
        let strip = Rect::from_min_size(top, Vec2::new(geometry.pixels(MODULE_WIDTH * module_count), geometry.pixels(RAIL)));
        linear_rectangle(painter, strip, &[(0.0, colour_of(0x0c0d0f)), (0.2, colour_of(0x1b1e21)), (1.0, colour_of(0x111315))], false);
        let logo_width = geometry.pixels(46.0);
        let logo_scale = logo_width / logo::WIDTH;
        let logo_corner = Pos2::new(strip.right() - geometry.pixels(8.0) - logo_width, strip.center().y - logo::HEIGHT * logo_scale / 2.0);
        let area = Rect::from_min_size(logo_corner, Vec2::new(logo_width, logo::HEIGHT * logo_scale));
        let context = painter.ctx();
        let (pointer_position, clicked) = context.input(|input| (input.pointer.hover_pos(), input.pointer.primary_clicked()));
        let hot = pointer_position.is_some_and(|point| area.expand(geometry.pixels(2.0)).contains(point));
        if hot {
            context.set_cursor_icon(egui::CursorIcon::PointingHand);
            if clicked {
                open_url(WARD_BECK_URL);
            }
        }
        let colour = if hot { Color32::WHITE } else { colour_of(INK) };
        draw_logo(painter, &|(across, down)| Pos2::new(logo_corner.x + across * logo_scale, logo_corner.y + down * logo_scale), colour);
    }

    fn module(&self, ui: &mut Ui, setter: &ParamSetter, wiring: &dyn Wiring, face: &FaceDefinition, geometry: ModuleGeometry, face_index: usize) {
        let painter = ui.painter().clone();
        let module_width = face.width();
        let plate = Rect::from_min_size(geometry.origin, Vec2::new(geometry.pixels(module_width), geometry.pixels(MODULE_HEIGHT)));
        // the Ward-Beck.ca rack grey, a silver trim down each edge
        linear_rectangle(&painter, plate, &crate::PLATE.map(|(position, (red, green, blue))| (position, Color32::from_rgb(red, green, blue))), true);
        OWN_KNOBS.with(|own_knobs| own_knobs.set(OWN_KNOB_FACES.iter().any(|model| face.id.starts_with(model))));
        let trim = [(0.0, Color32::WHITE), (0.45, colour_of(0xd2d6da)), (0.55, colour_of(0x9ca2a8)), (1.0, colour_of(0xe4e7ea))];
        let trim_width = geometry.pixels(4.0);
        linear_rectangle(&painter, Rect::from_min_size(plate.min, Vec2::new(trim_width, plate.height())), &trim, true);
        linear_rectangle(&painter, Rect::from_min_size(Pos2::new(plate.right() - trim_width, plate.top()), Vec2::new(trim_width, plate.height())), &trim, true);
        // the top row: brand, screw, model number
        let font_size = geometry.pixels(9.92);
        text_at(&painter, geometry.at(9.0, 14.0), &face.brand, font_size, geometry.pixels(0.755), colour_of(INK), Align2::LEFT_CENTER);
        robertson(&painter, geometry.at(module_width / 2.0, 14.0), geometry.pixels(16.0));
        text_at(&painter, geometry.at(module_width - 9.0, 14.0), &face.model, font_size, geometry.pixels(0.397), colour_of(INK), Align2::RIGHT_CENTER);
        // the foot: what it does, one line on the right half, or split either side of the screw
        robertson(&painter, geometry.at(module_width / 2.0, 560.2), geometry.pixels(12.0));
        let does = face.label.to_uppercase();
        let letter_spacing = geometry.pixels(0.397);
        if text_width(painter.ctx(), &does, font_size, letter_spacing) <= geometry.pixels(module_width / 2.0 - 13.0) {
            text_at(&painter, geometry.at(module_width * 0.75 + 2.5, 560.2), &does, font_size, letter_spacing, colour_of(INK), Align2::CENTER_CENTER);
        } else {
            let (left_half, right_half) = split_title(&does);
            text_at(&painter, geometry.at(module_width * 0.25, 560.2), &left_half, font_size, letter_spacing, colour_of(INK), Align2::CENTER_CENTER);
            text_at(&painter, geometry.at(module_width * 0.75, 560.2), &right_half, font_size, letter_spacing, colour_of(INK), Align2::CENTER_CENTER);
        }
        // the panel: wires first, then every part in order
        let panel = PanelMillimetres::new(geometry, &face.panel, face.units);
        for item in &face.panel.items {
            if let Item::Wire { from, to } = item {
                wire(&painter, &panel, *from, *to);
            }
        }
        for (item_number, item) in face.panel.items.iter().enumerate() {
            let id = Id::new(("wbs-face", face_index, &face.id, item_number));
            match item {
                Item::Knob(knob_part) => {
                    knob(ui, setter, wiring, &panel, knob_part, id);
                }
                Item::Push(push_part) => {
                    push(ui, setter, wiring, &panel, push_part, id);
                }
                Item::Led(lamp_part) => lamp(ui, wiring, &panel, lamp_part),
                Item::Text(text_part) => engrave(&painter, &panel, text_part),
                Item::Vu(meter_part) => vu(ui, wiring, &panel, meter_part, id),
                Item::Wire { .. } | Item::Html {} => {}
            }
        }
    }
}

/// " / " is the split itself (a "GATE / EXPANDER" foot reads GATE | EXPANDER, the screw for the slash), else the word
/// nearest the middle (src/modules/foot-title.ts).
fn split_title(title: &str) -> (String, String) {
    let slash: Vec<&str> = title.split('/').map(str::trim).collect();
    if slash.len() == 2 && !slash[0].is_empty() && !slash[1].is_empty() {
        return (slash[0].into(), slash[1].into());
    }
    let words: Vec<&str> = title.split_whitespace().collect();
    if words.len() < 2 {
        return (String::new(), title.into());
    }
    let mut best = 1;
    let mut smallest_difference = usize::MAX;
    for split_at in 1..words.len() {
        let difference = words[..split_at].join(" ").len().abs_diff(words[split_at..].join(" ").len());
        if difference < smallest_difference {
            smallest_difference = difference;
            best = split_at;
        }
    }
    (words[..best].join(" "), words[best..].join(" "))
}

// ---------------------------------------------------------------------------------------------
// The parts

fn wire(painter: &Painter, panel: &PanelMillimetres, from: At, to: At) {
    let (left, right) = (from[0].min(to[0]), from[0].max(to[0]));
    let (upper, lower) = (from[1].max(to[1]), from[1].min(to[1]));
    let across = right - left > upper - lower;
    let (start, end) = if across {
        let middle = (upper + lower) / 2.0;
        (panel.at([left, middle]), panel.at([right, middle]))
    } else {
        let middle = (left + right) / 2.0;
        (panel.at([middle, upper]), panel.at([middle, lower]))
    };
    painter.line_segment([start, end], Stroke::new(panel.geometry.pixels(1.5), colour_of(INK)));
}

fn engrave(painter: &Painter, panel: &PanelMillimetres, text_part: &Text) {
    let size = panel.pixels(text_part.size.unwrap_or(2.5) + FACE_BUMP);
    let centre = panel.at(text_part.at);
    let drawn = if text_part.down {
        // letter over letter, a line each (writing-mode: vertical-lr, upright)
        let letters: Vec<char> = text_part.lettering.chars().collect();
        let letter_count = letters.len() as f32;
        for (letter_index, letter) in letters.iter().enumerate() {
            let letter_down = centre.y + (letter_index as f32 - (letter_count - 1.0) / 2.0) * size;
            text_at(painter, Pos2::new(centre.x, letter_down), &letter.to_string(), size, 0.0, colour_of(INK), Align2::CENTER_CENTER);
        }
        Rect::from_center_size(centre, Vec2::new(size, size * letter_count))
    } else {
        text_at(painter, centre, &text_part.lettering, size, size * 0.02, colour_of(INK), Align2::CENTER_CENTER)
    };
    if map::on() {
        map::note(painter.ctx(), "text", &text_part.lettering, "", drawn);
    }
}

/// 0 … 1 along a knob's travel for `setting`.
fn travel_of(knob: &Knob, setting: f32) -> f32 {
    let travel = if knob.log {
        (setting / knob.minimum).ln() / (knob.maximum / knob.minimum).ln()
    } else {
        (setting - knob.minimum) / (knob.maximum - knob.minimum)
    };
    let travel = if knob.reverse { 1.0 - travel } else { travel };
    if travel.is_finite() {
        travel.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
fn setting_at(knob: &Knob, travel: f32) -> f32 {
    let travel = travel.clamp(0.0, 1.0);
    let travel = if knob.reverse { 1.0 - travel } else { travel };
    let setting = if knob.log {
        knob.minimum * (knob.maximum / knob.minimum).powf(travel)
    } else {
        knob.minimum + travel * (knob.maximum - knob.minimum)
    };
    match knob.step {
        Some(step) if step > 0.0 => ((setting / step).round() * step).clamp(knob.minimum.min(knob.maximum), knob.maximum.max(knob.minimum)),
        _ => setting,
    }
}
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

fn knob(ui: &mut Ui, setter: &ParamSetter, wiring: &dyn Wiring, panel: &PanelMillimetres, knob_part: &Knob, id: Id) -> Response {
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
const OWN_KNOB_FACES: [&str; 4] = ["M401", "M402", "M404", "M406"];
thread_local! {
    /// The face being drawn keeps its own knobs (set by `module` for each face).
    static OWN_KNOBS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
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

fn push(ui: &mut Ui, setter: &ParamSetter, wiring: &dyn Wiring, panel: &PanelMillimetres, push_part: &Push, id: Id) -> Response {
    let centre = panel.at(push_part.at);
    let radius = panel.pixels(push_part.diameter / 2.0);
    let bind = wiring.bind(&push_part.key);
    let response = ui.interact(
        Rect::from_center_size(centre, Vec2::splat(2.0 * radius)),
        id,
        if bind.is_some() { Sense::click() } else { Sense::hover() },
    );
    let on_now = |ui: &Ui| match (&bind, push_part.value) {
        (Some(binding), Some(value)) => (setting(binding, ui, id_of(&push_part.key, id)) - value).abs() < 0.5,
        (Some(binding), None) => setting(binding, ui, id_of(&push_part.key, id)) > 0.5,
        (None, _) => false,
    };
    if response.clicked() {
        if let Some(binding) = &bind {
            let was = on_now(ui);
            match push_part.value {
                Some(value) => put(binding, ui, setter, id_of(&push_part.key, id), value),
                None => put(binding, ui, setter, id_of(&push_part.key, id), if was { 0.0 } else { 1.0 }),
            }
        }
    }
    let on = on_now(ui);
    let painter = ui.painter();
    let geometry = &panel.geometry;
    let (gradient_stops, cap_radius): (Vec<(f32, Color32)>, f32) = {
        let colour_stops = match push_part.colour.as_str() {
            "red" => vec![(0.0, colour_of(0xff8a75)), (0.55, colour_of(0xd93218)), (1.0, colour_of(0x871908))],
            "black" => vec![(0.0, colour_of(0x5a6068)), (0.6, colour_of(0x202327)), (1.0, colour_of(0x0e1012))],
            _ => vec![(0.0, colour_of(0xffffff)), (0.65, colour_of(0xd5d9de)), (1.0, colour_of(0x8c9298))],
        };
        (
            if on { colour_stops.into_iter().map(|(position, colour)| (position, brightness(colour, 0.9))).collect() } else { colour_stops },
            if on { radius * 0.92 } else { radius },
        )
    };
    if on {
        soft_circle(painter, centre, cap_radius, geometry.pixels(1.0), rgba(0, 0.6));
    } else {
        soft_circle(painter, centre + Vec2::new(0.0, geometry.pixels(2.0)), cap_radius, geometry.pixels(3.0), rgba(0, 0.55));
    }
    let inner = cap_radius - geometry.pixels(1.0);
    let (inset_shift, inset_blur, inset_alpha) =
        if on { (geometry.pixels(1.0), geometry.pixels(3.0), 0.55) } else { (-geometry.pixels(1.0), geometry.pixels(2.0), 0.35) };
    shade_circle(painter, centre, cap_radius, &|point| {
        let base = css_radial(point, centre, cap_radius, (0.35, 0.30), &gradient_stops);
        // the inset shadow: where the cap, moved by the shadow's offset, no longer covers
        let depth = cap_radius - (point - (centre + Vec2::new(0.0, inset_shift))).length();
        let shadow = (1.0 - (depth / inset_blur).clamp(0.0, 1.0)) * inset_alpha;
        mix_colours(base, Color32::BLACK, shadow)
    });
    painter.circle_stroke(centre, inner + geometry.pixels(0.5), Stroke::new(geometry.pixels(1.0), colour_of(0x0c0d0e)));
    if map::on() {
        map::note(ui.ctx(), "push", &push_part.label, if on { "in" } else { "out" }, response.rect);
    }
    response.on_hover_text(if bind.is_some() { push_part.label.clone() } else { format!("{}: the Audio Tap's (not in the plugin)", push_part.label) })
}
/// A local setting is kept under the key's own id, shared by every key of its set.
fn id_of(key: &str, _id: Id) -> Id {
    Id::new(("wbs-local", key.to_string()))
}

fn lamp(ui: &Ui, wiring: &dyn Wiring, panel: &PanelMillimetres, lamp_part: &Lamp) {
    let centre = panel.at(lamp_part.at);
    let radius = panel.pixels(lamp_part.size.unwrap_or(4.6)) / 2.0;
    let meter = lamp_part.meter.as_ref().is_none_or(|meter_name| wiring.meter(meter_name) > 0.5);
    let when = lamp_part
        .when
        .iter()
        .all(|key| wiring.bind(key).is_some_and(|binding| setting(&binding, ui, id_of(key, Id::NULL)) > 0.5));
    let lit = meter && when;
    let (off_highlight, off_colour, highlight, lit_colour, glow) = match lamp_part.colour.as_str() {
        "green" => (0x0d4a22, 0x062812, 0x75ffad, 0x12a84e, rgba(0x22c55e, 0.75)),
        "amber" => (0x5a3e00, 0x2e2000, 0xffe875, 0xd99b00, rgba(0xf59e0b, 0.75)),
        _ => (0x6e1406, 0x3a0a02, 0xff8a75, 0xd41e08, rgba(0xef4444, 0.75)),
    };
    let painter = ui.painter();
    let geometry = &panel.geometry;
    if lit {
        soft_circle(painter, centre, radius + geometry.pixels(1.0), geometry.pixels(5.0), glow);
    }
    let gradient_stops = if lit {
        [(0.0, colour_of(highlight)), (0.6, colour_of(lit_colour)), (1.0, colour_of(off_colour))]
    } else {
        [(0.0, colour_of(off_highlight)), (0.7, colour_of(off_colour)), (1.0, Color32::BLACK)]
    };
    shade_circle(painter, centre, radius, &|point| css_radial(point, centre, radius, (0.4, 0.35), &gradient_stops));
    painter.circle_stroke(centre, radius - geometry.pixels(0.5), Stroke::new(geometry.pixels(1.0), colour_of(0x141618)));
    if map::on() {
        map::note(ui.ctx(), "led", &lamp_part.label, if lit { "on" } else { "off" }, Rect::from_center_size(centre, Vec2::splat(2.0 * radius)));
    }
}

// ---------------------------------------------------------------------------------------------
// The edgewise VU meter (the M466M / M467 movement), in its own 144 × 420 drawing (18 … 162, 10 … 430) stretched to
// its hole

/// −20 … +3 VU → the card's height down its drawing
fn vu_card_down(reading: f32) -> f32 {
    const SCALE_POINTS: [(f32, f32); 12] = [
        (-20.0, 375.0),
        (-10.0, 347.0),
        (-7.0, 325.0),
        (-5.0, 301.0),
        (-4.0, 279.0),
        (-3.0, 256.0),
        (-2.0, 231.0),
        (-1.0, 205.0),
        (0.0, 178.0),
        (1.0, 146.0),
        (2.0, 112.0),
        (3.0, 74.0),
    ];
    if reading <= -20.0 || !reading.is_finite() {
        return 375.0;
    }
    if reading >= 3.0 {
        return 74.0;
    }
    for pair in SCALE_POINTS.windows(2) {
        let ((reading_low, down_low), (reading_high, down_high)) = (pair[0], pair[1]);
        if reading <= reading_high {
            return down_low + (reading - reading_low) / (reading_high - reading_low) * (down_high - down_low);
        }
    }
    178.0
}

#[derive(Clone, Copy)]
struct Vane {
    down: f32,
    velocity: f32,
    time: f64,
}

fn vu(ui: &Ui, wiring: &dyn Wiring, panel: &PanelMillimetres, meter_part: &Vu, id: Id) {
    let geometry = &panel.geometry;
    // sized from the panel's width only, the same VU meter on every module (vuSize)
    let width = geometry.pixels(meter_part.width / panel.width * panel.width_units);
    let height = geometry.pixels(meter_part.height / panel.width * panel.width_units);
    let centre = panel.at(meter_part.at);
    let bezel_box = Rect::from_center_size(centre, Vec2::new(width, height));
    let (scale_across, scale_down) = (width / 144.0, height / 420.0);
    let at = |across: f32, down: f32| Pos2::new(bezel_box.left() + (across - 18.0) * scale_across, bezel_box.top() + (down - 10.0) * scale_down);
    let rectangle = |left: f32, top: f32, box_width: f32, box_height: f32| Rect::from_min_max(at(left, top), at(left + box_width, top + box_height));
    let painter = ui.painter();
    let smaller_scale = scale_across.min(scale_down);
    // the bezel
    painter.rect_filled(rectangle(18.0, 10.0, 144.0, 420.0), 4.0 * smaller_scale, colour_of(0x0b0b0c));
    let metal = [
        (0.0, colour_of(0x4e4c47)),
        (0.08, colour_of(0xb8b3a6)),
        (0.2, colour_of(0x6e6b63)),
        (0.8, colour_of(0x6e6b63)),
        (0.92, colour_of(0xc9c4b6)),
        (1.0, colour_of(0x3a3834)),
    ];
    linear_rectangle(painter, rectangle(22.0, 14.0, 136.0, 412.0), &metal, true);
    painter.rect_stroke(
        rectangle(22.0, 14.0, 136.0, 412.0),
        3.0 * smaller_scale,
        Stroke::new(1.5 * smaller_scale, colour_of(0x222222)),
        egui::StrokeKind::Middle,
    );
    painter.rect_filled(rectangle(28.0, 20.0, 124.0, 400.0), 2.0 * smaller_scale, colour_of(0x2b2823));
    // the card behind its lens: the meters' cream under their amber lamps (sampled from the XTM's dial)
    let lens = rectangle(32.0, 23.0, 116.0, 394.0);
    let clipped = painter.with_clip_rect(lens.intersect(painter.clip_rect()));
    linear_rectangle(
        &clipped,
        rectangle(28.0, 20.0, 124.0, 400.0),
        &[
            (0.0, colour_of(0xe6b766)),
            (0.1, colour_of(0xf2b852)),
            (0.3, colour_of(0xf6bf55)),
            (0.5, colour_of(0xf7c662)),
            (0.68, colour_of(0xf9d27c)),
            (0.9, colour_of(0xf8cf7a)),
            (1.0, colour_of(0xdfb877)),
        ],
        false,
    );
    linear_rectangle(
        &clipped,
        rectangle(28.0, 20.0, 23.0, 400.0),
        &[(0.0, colour_of(0x171512)), (0.35, colour_of(0x2c2822)), (0.75, colour_of(0x5a4a32)), (1.0, colour_of(0x9a7c4a))],
        true,
    );
    clipped.line_segment([at(51.0, 20.0), at(51.0, 420.0)], Stroke::new(smaller_scale, colour_of(0x5c5446)));
    // the scale
    let red = colour_of(0xb8291c);
    let ink = colour_of(0x262420);
    let line = |start: f32, down: f32, thickness: f32, colour: Color32| {
        clipped.line_segment([at(start, down), at(128.0, down)], Stroke::new(thickness * scale_down, colour))
    };
    let label = |right: f32, baseline: f32, text: &str, size: f32, colour: Color32| {
        // text-anchor end at its baseline
        text_at(&clipped, at(right, baseline - size * 0.36), text, size * scale_down, 0.0, colour, Align2::RIGHT_CENTER);
    };
    line(94.0, 74.0, 2.2, red);
    clipped.line_segment([at(128.0, 74.0), at(128.0, 178.0)], Stroke::new(2.8 * scale_across, red));
    label(89.0, 79.0, "+3", 14.0, red);
    line(104.0, 112.0, 2.0, red);
    label(98.0, 117.0, "+2", 14.0, red);
    line(108.0, 146.0, 2.0, red);
    label(102.0, 151.0, "+1", 14.0, red);
    line(112.0, 178.0, 2.2, red);
    clipped.line_segment([at(128.0, 178.0), at(128.0, 375.0)], Stroke::new(1.8 * scale_across, ink));
    line(104.0, 178.0, 2.0, ink);
    label(98.0, 183.0, "0", 15.0, ink);
    label(82.0, 182.0, "VU", 10.0, ink);
    for tick_down in [205.0, 231.0, 256.0, 279.0] {
        line(112.0, tick_down, 1.5, ink);
    }
    line(104.0, 301.0, 1.9, ink);
    label(98.0, 305.0, "-5", 13.0, ink);
    line(113.0, 325.0, 1.4, ink);
    line(104.0, 347.0, 1.8, ink);
    label(98.0, 351.0, "-10", 12.0, ink);
    line(106.0, 375.0, 1.6, ink);
    label(100.0, 379.0, "-20", 11.0, ink);
    // the dial's WBS logo
    draw_logo(&clipped, &|(across, down)| at(66.0 + across * 0.73, 36.4 + down * 0.73), colour_of(0x3b362e));
    // the vane, its spring and damping (moveVane)
    let now = ui.input(|input| input.time);
    let target = vu_card_down(wiring.meter(&meter_part.meter));
    let mut vane_state =
        ui.ctx().data(|storage| storage.get_temp::<Vane>(id)).unwrap_or(Vane { down: vu_card_down(-20.0), velocity: 0.0, time: now });
    let step_seconds = ((now - vane_state.time) as f32).clamp(0.0, 0.05);
    vane_state.velocity = (vane_state.velocity + (target - vane_state.down) * 175.0 * step_seconds) * (-22.5 * step_seconds).exp();
    vane_state.down += vane_state.velocity * step_seconds;
    vane_state.time = now;
    ui.ctx().data_mut(|storage| storage.insert_temp(id, vane_state));
    let turn = ((vane_state.down - 178.0) / 197.0 * 3.2).to_radians();
    let (sine, cosine) = turn.sin_cos();
    let vane_point = |along: f32, offset: f32| {
        let from_pivot = along - 26.0;
        at(26.0 + from_pivot * cosine - offset * sine, vane_state.down + from_pivot * sine + offset * cosine)
    };
    clipped.add(egui::Shape::convex_polygon(
        vec![vane_point(30.0, 4.0), vane_point(86.0, 4.0), vane_point(86.0, 8.0), vane_point(30.0, 9.0)],
        rgba(0, 0.32),
        Stroke::NONE,
    ));
    let vane = [(0.0, colour_of(0xff5a36)), (0.45, colour_of(0xd92b14)), (1.0, colour_of(0x8c1507))];
    let mut mesh = Mesh::default();
    for (along, offset) in [(26.0, -3.5), (85.0, -1.8), (85.0, 1.8), (26.0, 3.5)] {
        mesh.vertices.push(Vertex { pos: vane_point(along, offset), uv: WHITE_UV, color: gradient_at(&vane, (offset + 3.5) / 7.0) });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    clipped.add(mesh);
    clipped.line_segment([vane_point(28.0, -1.5), vane_point(84.0, -0.8)], Stroke::new(0.8 * scale_down, rgba(0xff9c85, 0.8)));
    clipped.add(egui::Shape::convex_polygon(
        vec![vane_point(26.0, -7.0), vane_point(40.0, -7.0), vane_point(40.0, 7.0), vane_point(26.0, 7.0)],
        colour_of(0x7a1509),
        Stroke::NONE,
    ));
    if (target - vane_state.down).abs() > 0.01 || vane_state.velocity.abs() > 0.01 {
        ui.ctx().request_repaint();
    }
    // the glass: the dome's light across and down, the lens' bright edges, the bezel's line
    let dome_across = [
        (0.0, rgba(0, 0.45)),
        (0.06, rgba(0xfff9e6, 0.45)),
        (0.13, rgba(0xffffff, 0.1)),
        (0.24, rgba(0xffffff, 0.3)),
        (0.34, rgba(0xffffff, 0.05)),
        (0.68, rgba(0, 0.03)),
        (0.86, rgba(0xfff6d6, 0.25)),
        (0.94, rgba(0xffffff, 0.45)),
        (1.0, rgba(0, 0.5)),
    ];
    let dome_down = [
        (0.0, rgba(0xffffff, 0.55)),
        (0.04, rgba(0x1a1712, 0.3)),
        (0.1, rgba(0xffffff, 0.12)),
        (0.5, rgba(0xffffff, 0.0)),
        (0.9, rgba(0xffffff, 0.12)),
        (0.96, rgba(0x1a1712, 0.3)),
        (1.0, rgba(0xffffff, 0.55)),
    ];
    linear_rectangle(&clipped, rectangle(28.0, 20.0, 124.0, 400.0), &dome_across, true);
    linear_rectangle(&clipped, rectangle(28.0, 20.0, 124.0, 400.0), &dome_down, false);
    let curve = |edge: f32, middle: f32| {
        let points: Vec<Pos2> = (0..=16)
            .map(|step| {
                let fraction = step as f32 / 16.0;
                let across = 32.0 + 116.0 * fraction;
                let down = (1.0 - fraction) * (1.0 - fraction) * edge + 2.0 * fraction * (1.0 - fraction) * middle + fraction * fraction * edge;
                at(across, down)
            })
            .collect();
        painter.add(PathShape::line(points, PathStroke::new(2.0 * scale_down, rgba(0xffffff, 0.65))));
    };
    curve(25.0, 19.0);
    curve(415.0, 421.0);
    painter.rect_stroke(
        rectangle(22.0, 14.0, 136.0, 412.0),
        3.0 * smaller_scale,
        Stroke::new(1.5 * smaller_scale, colour_of(0x111111)),
        egui::StrokeKind::Middle,
    );
    if map::on() {
        map::note(ui.ctx(), "vu", "VU", &format!("{:.1}", wiring.meter(&meter_part.meter)), bezel_box);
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
        let knob: Knob = serde_json::from_str(r#"{"key":"x","label":"X","at":[0,0],"d":11,"min":0.1,"max":5,"log":true}"#).unwrap();
        for setting in [0.1f32, 0.5, 2.0, 5.0] {
            assert!((setting_at(&knob, travel_of(&knob, setting)) - setting).abs() < 1e-4);
        }
        let reversed: Knob =
            serde_json::from_str(r#"{"key":"x","label":"X","at":[0,0],"d":11,"min":1.5,"max":10,"log":true,"reverse":true,"step":0.1}"#).unwrap();
        assert!(travel_of(&reversed, 10.0) < 1e-6 && (travel_of(&reversed, 1.5) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn vu_scale_is_the_xtms() {
        assert_eq!(vu_card_down(0.0), 178.0);
        assert_eq!(vu_card_down(-30.0), 375.0);
        assert_eq!(vu_card_down(5.0), 74.0);
    }

    #[test]
    fn one_face_reads() {
        let face = FaceDefinition::from_json(
            r#"{"id":"M0","model":"M0","label":"Test / Face","panel":{"w":40,"top":100,"bottom":10,"items":[
            {"kind":"knob","key":"a","label":"A","at":[10,50],"d":11,"min":0,"max":1,"scale":[[0,"-1"]]},
            {"kind":"push","key":"b","label":"B","at":[10,20],"d":8,"colour":"red","value":1},
            {"kind":"led","label":"L","at":[20,20],"colour":"green","when":["b"]},
            {"kind":"wire","from":[10,20],"to":[20,20]},
            {"kind":"text","at":[5,5],"s":"EQ","down":true},
            {"kind":"vu","at":[20,80],"w":22,"h":80,"meter":"vu"},
            {"kind":"html","key":"tape","at":[1,1],"w":3}]}}"#,
        );
        assert_eq!(face.brand, "WBS");
        assert_eq!(face.keys(), vec!["a", "b"]);
    }
}

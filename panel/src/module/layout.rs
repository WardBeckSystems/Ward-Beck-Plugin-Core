// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Layout: what a face is and where its parts go. The definition read from face.json, the sizes in the XTM (Ward-Beck
//! XTM console) units (WBS (Ward-Beck Systems) is the brand), and the mapping from those units and the panel's millimetres to screen pixels.

use crate::egui::Pos2;
use serde::Deserialize;

/// The module, in the XTM's units (its style-sheet pixels before the rack's zoom).
pub const MODULE_WIDTH: f32 = 175.0;
pub const MODULE_HEIGHT: f32 = 574.2;
/// The strip of rack under the module that carries the WBS logo.
pub const RAIL: f32 = 22.0;
/// The panel inside the module (`.ir-panel`): left, top, width, height.
pub(super) const PANEL: (f32, f32, f32, f32) = (9.0, 26.0, 157.0, 524.2);
/// Every face's lettering 2 points larger than drawn (`FACE_BUMP`), in the panel's millimetres.
pub(super) const FACE_BUMP: f32 = 2.0 * 25.4 / 72.0;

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
// Where the parts go on screen

/// Where one module is on screen.
#[derive(Clone, Copy)]
pub(super) struct ModuleGeometry {
    pub(super) origin: Pos2,
    pub(super) pixels_per_unit: f32,
}

impl ModuleGeometry {
    pub(super) fn at(&self, across: f32, down: f32) -> Pos2 {
        Pos2::new(self.origin.x + across * self.pixels_per_unit, self.origin.y + down * self.pixels_per_unit)
    }
    /// module units → screen pixels
    pub(super) fn pixels(&self, units: f32) -> f32 {
        units * self.pixels_per_unit
    }
}

/// The panel's millimetres inside one module.
#[derive(Clone, Copy)]
pub(super) struct PanelMillimetres {
    pub(super) geometry: ModuleGeometry,
    /// the definition's panel width, millimetres
    pub(super) width: f32,
    top: f32,
    span: f32,
    /// module units per millimetre
    units_per_millimetre: f32,
    /// the panel's width in module units (PANEL.2, and MODULE_WIDTH more for each module unit past the first)
    pub(super) width_units: f32,
}

impl PanelMillimetres {
    pub(super) fn new(geometry: ModuleGeometry, panel: &PanelDefinition, units: f32) -> Self {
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
    pub(super) fn at(&self, point: At) -> Pos2 {
        self.geometry.at(PANEL.0 + point[0] / self.width * self.width_units, PANEL.1 + (self.top - point[1]) / self.span * PANEL.3)
    }
    /// millimetres → screen pixels
    pub(super) fn pixels(&self, millimetres: f32) -> f32 {
        self.geometry.pixels(millimetres * self.units_per_millimetre)
    }
}

/// " / " is the split itself (a "GATE / EXPANDER" foot reads GATE | EXPANDER, the screw for the slash), else the word
/// nearest the middle (src/modules/foot-title.ts).
pub(super) fn split_title(title: &str) -> (String, String) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_split_at_the_slash_or_the_middle() {
        assert_eq!(split_title("COMP / LIMITER"), ("COMP".into(), "LIMITER".into()));
        assert_eq!(split_title("HI-LO PASS EQ"), ("HI-LO".into(), "PASS EQ".into()));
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

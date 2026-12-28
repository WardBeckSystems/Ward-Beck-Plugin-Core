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
//!
//! In three parts: `layout` (the definition and where things go), `state` (what the face drives) and `drawing`.

mod drawing;
mod layout;
mod state;

pub use drawing::{robertson, setup, Rack};
pub use layout::{At, FaceDefinition, Item, Knob, Lamp, PanelDefinition, Push, Text, Vu, MODULE_HEIGHT, MODULE_WIDTH, RAIL};
pub use state::{Bind, Wiring};

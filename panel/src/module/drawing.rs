// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Drawing: the rack of modules on screen as the XTM (Ward-Beck XTM console) draws it, the WBS (Ward-Beck Systems) logo
//! under it, each module's plate and lettering, and its parts in order.

mod knob;
mod meter;
mod paint;
mod parts;
#[cfg(test)]
mod tests;

pub use paint::{robertson, setup};

use super::layout::{split_title, FaceDefinition, Item, ModuleGeometry, PanelMillimetres, MODULE_HEIGHT, MODULE_WIDTH, RAIL};
use super::state::Wiring;
use crate::egui::{self, Align2, Color32, Id, Painter, Pos2, Rect, Ui, Vec2};
use crate::{logo, map, open_url, WARD_BECK_URL};
use knob::{knob, OWN_KNOBS, OWN_KNOB_FACES};
use meter::vu;
use nih_plug::prelude::ParamSetter;
use paint::{colour_of, draw_logo, has_bold, linear_rectangle, text_at, text_width, INK};
use parts::{engrave, lamp, push, wire};

// ---------------------------------------------------------------------------------------------
// The module on screen

/// Modules side by side on screen (a plugin's face, and a meter module beside it if it has one).
pub struct Rack {
    pub faces: Vec<FaceDefinition>,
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

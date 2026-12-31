// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! A module's front panel: its face as the XTM (Ward-Beck XTM console) draws it (faces/<ID>.json), every knob and key on the plugin's
//! parameter of the same setting, every lamp and VU (Volume Unit) on the DSP (Digital Signal Processing)'s meters.
//!
//! The M462P's face turns one band at a time: BAND (◀ n ▶, above the module) picks it, as the face's screen does on
//! the XTM. The parts the XTM fills with its own markup (screens, the curve, IMPORT) are not drawn; the M402G's FLAT
//! key is drawn at rest (the host's reset does it).

use crate::{ModuleParameters, Shared, Parameter};
use nih_plug::prelude::*;
use std::sync::Arc;
use wbs_panel::egui::{self, Align2, Color32, FontId, Frame, Sense, Vec2};
use wbs_panel::nih_plug_egui::{create_egui_editor, EguiState};
use wbs_panel::{Bind, Rack, Wiring};

/// The face of module `id`.
pub fn face(id: &str) -> &'static str {
    match id {
        "M466C" => include_str!("../faces/M466C.json"),
        "M466L" => include_str!("../faces/M466L.json"),
        "M466D" => include_str!("../faces/M466D.json"),
        "M466S" => include_str!("../faces/M466S.json"),
        "M464V" => include_str!("../faces/M464V.json"),
        "M462P" => include_str!("../faces/M462P.json"),
        "M402G" => include_str!("../faces/M402G.json"),
        "M404F" => include_str!("../faces/M404F.json"),
        "M467E" => include_str!("../faces/M467E.json"),
        "M466R" => include_str!("../faces/M466R.json"),
        "M406L" => include_str!("../faces/M406L.json"),
        "M466X" => include_str!("../faces/M466X.json"),
        _ => panic!("no face for {id}"),
    }
}

/// The height of the BAND bar above the M462P, at scale 1.
const BAR: f32 = 26.0;
/// Screen pixels per module unit when the window opens.
const SCALE: f32 = 1.5;

fn bar(id: &str) -> f32 {
    if id == "M462P" { BAR } else { 0.0 }
}

pub fn default_state(id: &str) -> Arc<EguiState> {
    let (width, height) = Rack::new(face(id)).size(SCALE);
    EguiState::from_size(width, height + (bar(id) * SCALE) as u32)
}

pub struct Wired<'a> {
    pub parameters: &'a ModuleParameters,
    pub shared: &'a Shared,
}

fn bind(parameter: &Parameter) -> Bind {
    match parameter {
        Parameter::Float(inner) => Bind::parameter(inner),
        Parameter::Integer(inner) => Bind::parameter(inner),
        Parameter::Boolean(inner) => Bind::parameter(inner),
    }
}

impl Wiring for Wired<'_> {
    fn bind(&self, key: &str) -> Option<Bind> {
        let parameters = self.parameters;
        if parameters.id == "M462P" && matches!(key, "on" | "shape" | "hz" | "gain_db" | "q") {
            let band = parameters.find("sel", None).map(|band_parameter| band_parameter.plain().round() as u8).unwrap_or(1);
            return parameters.find(key, Some(band)).map(bind);
        }
        parameters.find(key, None).map(bind)
    }

    fn meter(&self, name: &str) -> f32 {
        if let Some(value) = self.shared.meters.get(name) {
            return value;
        }
        if name == "vu" { self.shared.vu() } else { 0.0 }
    }
}

/// The M462P's BAND: ◀ 7 ▶ on the bar above the module.
fn band_bar(ui: &mut egui::Ui, setter: &ParamSetter, parameters: &ModuleParameters) {
    let Some(Parameter::Integer(band_parameter)) = parameters.find("sel", None) else { return };
    let area = ui.max_rect();
    let paint = ui.painter().clone();
    paint.rect_filled(area, 0.0, Color32::from_rgb(0x15, 0x17, 0x1a));
    let height = area.height();
    let font = FontId::monospace(height * 0.55);
    let band_number = band_parameter.value();
    let step = |button_area: egui::Rect, label: &str, to: i32, id: &str| {
        let response = ui.interact(button_area, ui.id().with(id), Sense::click());
        let colour = if response.hovered() { Color32::WHITE } else { Color32::from_rgb(0xc8, 0xcc, 0xd0) };
        paint.rect_filled(button_area.shrink(2.0), 3.0, Color32::from_rgb(0x2b, 0x30, 0x35));
        paint.text(button_area.center(), Align2::CENTER_CENTER, label, font.clone(), colour);
        if response.clicked() {
            setter.begin_set_parameter(band_parameter);
            setter.set_parameter(band_parameter, to.clamp(1, crate::specifications::PARAMETRIC_BANDS as i32));
            setter.end_set_parameter(band_parameter);
        }
    };
    let width = height * 1.6;
    let centre = area.center();
    step(egui::Rect::from_center_size(centre - Vec2::new(width * 1.6, 0.0), Vec2::new(width, height)), "◀", band_number - 1, "back");
    step(egui::Rect::from_center_size(centre + Vec2::new(width * 1.6, 0.0), Vec2::new(width, height)), "▶", band_number + 1, "next");
    paint.text(centre, Align2::CENTER_CENTER, format!("BAND {band_number}"), font.clone(), Color32::from_rgb(0xff, 0x3b, 0x2f));
}

pub fn create(params: Arc<ModuleParameters>, shared: Arc<Shared>) -> Option<Box<dyn Editor>> {
    let rack = Rack::new(face(params.id));
    create_egui_editor(params.editor_state.clone(), (), |context, _| wbs_panel::setup(context), move |context, setter, _| {
        egui::CentralPanel::default().frame(Frame::NONE).show(context, |ui| {
            let room = ui.max_rect();
            let bar_height = bar(params.id);
            if bar_height > 0.0 {
                let scale = room.width() / rack.width();
                let (top, rest) = room.split_top_bottom_at_y(room.top() + bar_height * scale.min(room.height() / (wbs_panel::module::MODULE_HEIGHT + 22.0 + bar_height)));
                ui.scope_builder(egui::UiBuilder::new().max_rect(top), |ui| band_bar(ui, setter, &params));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rest), |ui| rack.show(ui, setter, &Wired { parameters: &params, shared: &shared }));
            } else {
                rack.show(ui, setter, &Wired { parameters: &params, shared: &shared });
            }
        });
        context.request_repaint_after(std::time::Duration::from_millis(33));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every knob and key of each face turns one of the plugin's parameters (but the M402G's FLAT).
    #[test]
    fn the_faces_are_wired() {
        for id in crate::IDS {
            let parameters = ModuleParameters::new(id, false);
            let shared = Shared::default();
            let wired = Wired { parameters: &parameters, shared: &shared };
            let rack = Rack::new(face(id));
            for key in rack.faces[0].keys() {
                assert!(wired.bind(key).is_some() || (id, key) == ("M402G", "flat"), "{id}: {key} has no parameter");
            }
        }
    }

    /// Each meter name reads its own slot, whatever order the module gives them in; a name with no reading reads 0.
    #[test]
    fn each_meter_reads_its_own_entry() {
        let parameters = ModuleParameters::new("M466X", false);
        let shared = Shared::default();
        shared.meters.publish(&*wbs_inserts::InsertSlot::new("M466X").expect("listed").dsp);
        let wired = Wired { parameters: &parameters, shared: &shared };
        assert_eq!(wired.meter("lamp"), 1.0);
        assert_eq!(wired.meter("gr_db_3"), 0.0);
        assert!(shared.meters.get("latency").is_some_and(|samples| samples > 0.0));
        assert_eq!(wired.meter("absent"), 0.0);
        // A module that gives none of them leaves no old reading behind.
        shared.meters.publish(&*wbs_inserts::InsertSlot::new("M425").expect("listed").dsp);
        assert_eq!(wired.meter("lamp"), 0.0);
        assert_eq!(shared.meters.get("latency"), None);
    }
}

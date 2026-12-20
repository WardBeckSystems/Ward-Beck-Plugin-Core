// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! A module's front panel: its face as the XTM draws it (faces/<ID>.json), every knob and key on the plugin's
//! parameter of the same setting, every lamp and VU on the DSP's meters.
//!
//! The M462P's face turns one band at a time: BAND (◀ n ▶, above the module) picks it, as the face's screen does on
//! the XTM. The parts the XTM fills with its own markup (screens, the curve, IMPORT) are not drawn; the M402G's FLAT
//! key is drawn at rest (the host's reset does it).

use crate::{DynParams, Shared, P};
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
    let (w, h) = Rack::new(face(id)).size(SCALE);
    EguiState::from_size(w, h + (bar(id) * SCALE) as u32)
}

pub struct Wired<'a> {
    pub p: &'a DynParams,
    pub s: &'a Shared,
}

fn bind(p: &P) -> Bind {
    match p {
        P::F(x) => Bind::param(x),
        P::I(x) => Bind::param(x),
        P::B(x) => Bind::param(x),
    }
}

impl Wiring for Wired<'_> {
    fn bind(&self, key: &str) -> Option<Bind> {
        let p = self.p;
        if p.id == "M462P" && matches!(key, "on" | "shape" | "hz" | "gain_db" | "q") {
            let sel = p.find("sel", None).map(|s| s.plain().round() as u8).unwrap_or(1);
            return p.find(key, Some(sel)).map(bind);
        }
        p.find(key, None).map(bind)
    }

    fn meter(&self, name: &str) -> f32 {
        if let Ok(m) = self.s.meters.try_lock() {
            if let Some((_, v)) = m.iter().find(|(k, _)| k == name) {
                return *v;
            }
        }
        if name == "vu" { self.s.vu() } else { 0.0 }
    }
}

/// The M462P's BAND: ◀ 7 ▶ on the bar above the module.
fn band_bar(ui: &mut egui::Ui, setter: &ParamSetter, p: &DynParams) {
    let Some(P::I(sel)) = p.find("sel", None) else { return };
    let r = ui.max_rect();
    let paint = ui.painter().clone();
    paint.rect_filled(r, 0.0, Color32::from_rgb(0x15, 0x17, 0x1a));
    let h = r.height();
    let font = FontId::monospace(h * 0.55);
    let v = sel.value();
    let step = |rect: egui::Rect, label: &str, to: i32, id: &str| {
        let resp = ui.interact(rect, ui.id().with(id), Sense::click());
        let col = if resp.hovered() { Color32::WHITE } else { Color32::from_rgb(0xc8, 0xcc, 0xd0) };
        paint.rect_filled(rect.shrink(2.0), 3.0, Color32::from_rgb(0x2b, 0x30, 0x35));
        paint.text(rect.center(), Align2::CENTER_CENTER, label, font.clone(), col);
        if resp.clicked() {
            setter.begin_set_parameter(sel);
            setter.set_parameter(sel, to.clamp(1, crate::specs::PEQ_BANDS as i32));
            setter.end_set_parameter(sel);
        }
    };
    let w = h * 1.6;
    let c = r.center();
    step(egui::Rect::from_center_size(c - Vec2::new(w * 1.6, 0.0), Vec2::new(w, h)), "◀", v - 1, "back");
    step(egui::Rect::from_center_size(c + Vec2::new(w * 1.6, 0.0), Vec2::new(w, h)), "▶", v + 1, "next");
    paint.text(c, Align2::CENTER_CENTER, format!("BAND {v}"), font.clone(), Color32::from_rgb(0xff, 0x3b, 0x2f));
}

pub fn create(params: Arc<DynParams>, shared: Arc<Shared>) -> Option<Box<dyn Editor>> {
    let rack = Rack::new(face(params.id));
    create_egui_editor(params.editor_state.clone(), (), |ctx, _| wbs_panel::setup(ctx), move |ctx, setter, _| {
        egui::CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let room = ui.max_rect();
            let b = bar(params.id);
            if b > 0.0 {
                let k = room.width() / rack.width();
                let (top, rest) = room.split_top_bottom_at_y(room.top() + b * k.min(room.height() / (wbs_panel::module::MODULE_HEIGHT + 22.0 + b)));
                ui.scope_builder(egui::UiBuilder::new().max_rect(top), |ui| band_bar(ui, setter, &params));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rest), |ui| rack.show(ui, setter, &Wired { p: &params, s: &shared }));
            } else {
                rack.show(ui, setter, &Wired { p: &params, s: &shared });
            }
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every knob and key of each face turns one of the plugin's parameters (but the M402G's FLAT).
    #[test]
    fn the_faces_are_wired() {
        for id in crate::IDS {
            let p = DynParams::new(id, false);
            let s = Shared::default();
            let w = Wired { p: &p, s: &s };
            let rack = Rack::new(face(id));
            for k in rack.faces[0].keys() {
                assert!(w.bind(k).is_some() || (id, k) == ("M402G", "flat"), "{id}: {k} has no parameter");
            }
        }
    }
}

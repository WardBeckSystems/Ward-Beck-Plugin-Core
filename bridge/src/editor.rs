// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (1@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The MXL Bridge's front panel: one module, x along it (0 = bottom screw, 702 = the badge end), y across it.
//! SEND and RETURN latching buttons with their lamps, the RETURN level, the SEND flow's name and the RETURN
//! flow picker.

use crate::{BridgeParams, Shared, LAMP_ON, LAMP_WAIT};
use nih_plug::prelude::*;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use wbs_panel::egui::{self, Frame, RichText};
use wbs_panel::nih_plug_egui::{create_egui_editor, EguiState};
use wbs_panel::{ink, Button, Cap, Face, Led, Size};

const LEN: f32 = 702.0;

pub fn default_state() -> Arc<EguiState> {
    EguiState::from_size(214, 893)
}

pub fn create(params: Arc<BridgeParams>, shared: Arc<Shared>) -> Option<Box<dyn Editor>> {
    create_egui_editor(params.editor_state.clone(), (), |_, _| {}, move |ctx, setter, _| {
        egui::CentralPanel::default().frame(Frame::NONE.fill(ink::RACK)).show(ctx, |ui| {
            let face = Face::fit(ui.max_rect().shrink(8.0), LEN);
            face.panel(ui.painter(), "MXL");
            draw(ui, &face, setter, &params, &shared);
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    })
}

fn lamp(f: &Face, ui: &egui::Ui, x: f32, y: f32, state: u8) {
    match state {
        LAMP_ON => f.led(ui.painter(), x, y, Led::Green, true),
        LAMP_WAIT => f.led(ui.painter(), x, y, Led::Amber, true),
        _ => f.led(ui.painter(), x, y, Led::Green, false),
    }
}

fn draw(ui: &mut egui::Ui, f: &Face, setter: &ParamSetter, p: &BridgeParams, sh: &Shared) {
    let mid = f.width / 2.0;

    // SEND: the track into its own flow
    f.text(ui.painter(), 640.0, mid, "SEND", 12.0, ink::LABEL);
    f.push(ui, setter, &p.send, 595.0, mid, Size::Large, Button::Red);
    lamp(f, ui, 552.0, mid, sh.send_lamp.load(Ordering::Relaxed));
    let label = sh.send_label.lock().map(|s| s.clone()).unwrap_or_default();
    f.text(ui.painter(), 525.0, mid, if label.is_empty() { "no flow" } else { &label }, 8.5, ink::TINY);

    // RETURN: a chosen flow into the track
    f.text(ui.painter(), 470.0, mid, "RETURN", 12.0, ink::LABEL);
    f.push(ui, setter, &p.ret, 425.0, mid, Size::Large, Button::White);
    lamp(f, ui, 382.0, mid, sh.return_lamp.load(Ordering::Relaxed));

    f.knob(ui, setter, &p.level, 300.0, mid, Size::Large, Cap::Black, &[(0.0, "-60"), (0.73, "0"), (1.0, "+12")], 8);
    f.text(ui.painter(), 252.0, mid, "LEVEL", 10.0, ink::LABEL);

    // The RETURN flow picker: every flow the bridge's thread found, by domain and label
    f.text(ui.painter(), 215.0, mid, "FROM", 9.0, ink::TINY);
    let r = egui::Rect::from_two_pos(f.p(205.0, 14.0), f.p(175.0, f.width - 14.0));
    let want = p.return_flow.read().map(|s| s.clone()).unwrap_or_default();
    let flows = sh.flows.lock().map(|v| v.clone()).unwrap_or_default();
    let current = flows
        .iter()
        .find(|x| x.id == want || x.label == want)
        .map(|x| x.label.clone())
        .unwrap_or_else(|| if want.is_empty() { "choose a flow".into() } else { format!("{want} (gone)") });
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(r), |ui| {
        egui::ComboBox::from_id_salt("wbs-mxl-return")
            .width(r.width())
            .selected_text(RichText::new(current).size(f.s(9.0)))
            .show_ui(ui, |ui| {
                if flows.is_empty() {
                    ui.label("no MXL flows (is the Audio Tap running?)");
                }
                for fl in &flows {
                    let on = fl.id == want;
                    let name = format!("{}  ({} ch, {} Hz)", fl.name(), fl.channels, fl.rate);
                    if ui.selectable_label(on, name).clicked() {
                        if let Ok(mut w) = p.return_flow.write() {
                            *w = fl.id.clone();
                        }
                    }
                }
            });
    });
}

// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The MXL (Media eXchange Layer) Bridge's front panel: one module, `along` it (0 = bottom screw, 702 = the badge end), `across` it.
//! SEND and RETURN latching buttons with their lamps, the RETURN level, the SEND flow's name and the RETURN
//! flow picker.

use crate::{BridgeParameters, Shared, LAMP_ON, LAMP_WAIT};
use nih_plug::prelude::*;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use wbs_panel::egui::{self, Frame, RichText};
use wbs_panel::nih_plug_egui::{create_egui_editor, EguiState};
use wbs_panel::{ink, Button, Cap, Face, KnobGeometry, KnobStyle, Led, Size};

const LENGTH: f32 = 702.0;

pub fn default_state() -> Arc<EguiState> {
    EguiState::from_size(214, 893)
}

pub fn create(params: Arc<BridgeParameters>, shared: Arc<Shared>) -> Option<Box<dyn Editor>> {
    create_egui_editor(params.editor_state.clone(), (), |_, _| {}, move |context, setter, _| {
        egui::CentralPanel::default().frame(Frame::NONE.fill(ink::RACK)).show(context, |ui| {
            let face = Face::fit(ui.max_rect().shrink(8.0), LENGTH);
            face.panel(ui.painter(), "MXL");
            draw(ui, &face, setter, &params, &shared);
        });
        context.request_repaint_after(std::time::Duration::from_millis(100));
    })
}

fn lamp(face: &Face, ui: &egui::Ui, along: f32, across: f32, state: u8) {
    match state {
        LAMP_ON => face.led(ui.painter(), along, across, Led::Green, true),
        LAMP_WAIT => face.led(ui.painter(), along, across, Led::Amber, true),
        _ => face.led(ui.painter(), along, across, Led::Green, false),
    }
}

fn draw(ui: &mut egui::Ui, face: &Face, setter: &ParamSetter, parameters: &BridgeParameters, shared: &Shared) {
    let mid = face.width / 2.0;

    // SEND: the track into its own flow
    face.text(ui.painter(), 640.0, mid, "SEND", 12.0, ink::LABEL);
    face.push(ui, setter, &parameters.send, 595.0, mid, Size::Large, Button::Red);
    lamp(face, ui, 552.0, mid, shared.send_lamp.load(Ordering::Relaxed));
    let label = shared.send_label.lock().map(|text| text.clone()).unwrap_or_default();
    face.text(ui.painter(), 525.0, mid, if label.is_empty() { "no flow" } else { &label }, 8.5, ink::TINY);

    // RETURN: a chosen flow into the track
    face.text(ui.painter(), 470.0, mid, "RETURN", 12.0, ink::LABEL);
    face.push(ui, setter, &parameters.return_enabled, 425.0, mid, Size::Large, Button::White);
    lamp(face, ui, 382.0, mid, shared.return_lamp.load(Ordering::Relaxed));

    let geometry = KnobGeometry { along: 300.0, across: mid, size: Size::Large };
    let style = KnobStyle { cap: Cap::Black, scale: &[(0.0, "-60"), (0.73, "0"), (1.0, "+12")], ticks: 8 };
    face.knob(ui, setter, &parameters.level, geometry, style);
    face.text(ui.painter(), 252.0, mid, "LEVEL", 10.0, ink::LABEL);

    // The RETURN flow picker: every flow the bridge's thread found, by domain and label
    face.text(ui.painter(), 215.0, mid, "FROM", 9.0, ink::TINY);
    let area = egui::Rect::from_two_pos(face.screen_point(205.0, 14.0), face.screen_point(175.0, face.width - 14.0));
    let want = parameters.return_flow.read().map(|text| text.clone()).unwrap_or_default();
    let flows = shared.flows.lock().map(|list| list.clone()).unwrap_or_default();
    let current = flows
        .iter()
        .find(|flow| flow.id == want || flow.label == want)
        .map(|flow| flow.label.clone())
        .unwrap_or_else(|| if want.is_empty() { "choose a flow".into() } else { format!("{want} (gone)") });
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(area), |ui| {
        egui::ComboBox::from_id_salt("wbs-mxl-return")
            .width(area.width())
            .selected_text(RichText::new(current).size(face.screen_length(9.0)))
            .show_ui(ui, |ui| {
                if flows.is_empty() {
                    ui.label("no MXL flows (is the Audio Tap running?)");
                }
                for flow in &flows {
                    let on = flow.id == want;
                    let name = format!("{}  ({} ch, {} Hz)", flow.name(), flow.channels, flow.rate);
                    if ui.selectable_label(on, name).clicked() {
                        if let Ok(mut chosen) = parameters.return_flow.write() {
                            *chosen = flow.id.clone();
                        }
                    }
                }
            });
    });
}

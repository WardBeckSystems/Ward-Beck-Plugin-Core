// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The LTC Generator's panel: the code it sends now on a red screen (HH:MM:SS:FF, ';' before the frames in drop
//! frame), then RATE, REFERENCE, OFFSET, LEVEL, RUN and DATE, each a slider of its parameter.

use crate::{LtcParams, Shared, REF_OFFSET, REF_TRANSPORT};
use nih_plug::prelude::*;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use wbs_generators::ltc::{label, RATES};
use wbs_panel::egui::{self, Align2, Color32, FontId, Frame, RichText, Vec2};
use wbs_panel::nih_plug_egui::{create_egui_editor, widgets, EguiState};

const W: u32 = 460;
const H: u32 = 330;

pub fn default_state() -> Arc<EguiState> {
    EguiState::from_size(W, H)
}

/// The code at sample `ds` of the day: "12:34:56:12" (";" in drop frame).
pub fn tc_text(rate: usize, sr: u64, ds: u64) -> String {
    let r = RATES[rate.min(RATES.len() - 1)];
    let n = (ds as u128 * r.num as u128 / (sr.max(1) as u128 * r.den as u128)) as u64;
    let t = label(&r, n);
    format!("{:02}:{:02}:{:02}{}{:02}", t.h, t.m, t.s, if r.drop { ';' } else { ':' }, t.f)
}

pub fn create(params: Arc<LtcParams>, shared: Arc<Shared>) -> Option<Box<dyn Editor>> {
    create_egui_editor(params.editor_state.clone(), (), |ctx, _| wbs_panel::setup(ctx), move |ctx, setter, _| {
        let plate = Color32::from_rgb(0x21, 0x25, 0x29);
        let ink = Color32::from_rgb(0xe6, 0xea, 0xee);
        egui::CentralPanel::default().frame(Frame::NONE.fill(plate).inner_margin(14.0)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("WBS").strong().color(ink));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new("LTC GENERATOR").strong().color(ink));
                });
            });
            ui.add_space(6.0);
            // the screen
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 70.0), egui::Sense::hover());
            let p = ui.painter();
            p.rect_filled(r, 4.0, Color32::from_rgb(0x08, 0x08, 0x08));
            let sounding = shared.sounding.load(Ordering::Relaxed);
            let rate = shared.rate.load(Ordering::Relaxed) as usize;
            let text = if sounding {
                tc_text(rate, shared.sample_rate.load(Ordering::Relaxed) as u64, shared.day_sample.load(Ordering::Relaxed))
            } else if params.reference.value() == REF_TRANSPORT && params.run.value() {
                "--:--:--:--".into()
            } else {
                "STOPPED".into()
            };
            let red = Color32::from_rgb(0xff, 0x3b, 0x2f);
            p.text(r.center() - Vec2::new(0.0, 6.0), Align2::CENTER_CENTER, text, FontId::monospace(40.0), if sounding { red } else { red.gamma_multiply(0.35) });
            let r0 = RATES[rate.min(RATES.len() - 1)];
            p.text(r.center_bottom() - Vec2::new(0.0, 9.0), Align2::CENTER_CENTER, format!("{} · {} fps · {}", r0.model, r0.name(), crate::REFS[params.reference.value().clamp(0, 4) as usize]), FontId::monospace(11.0), red.gamma_multiply(0.7));
            ui.add_space(10.0);
            egui::Grid::new("ltc").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                let row = |ui: &mut egui::Ui, name: &str| {
                    ui.label(RichText::new(name).color(ink).strong());
                };
                row(ui, "RATE");
                ui.add(widgets::ParamSlider::for_param(&params.rate, setter).with_width(280.0));
                ui.end_row();
                row(ui, "REFERENCE");
                ui.add(widgets::ParamSlider::for_param(&params.reference, setter).with_width(280.0));
                ui.end_row();
                row(ui, "OFFSET");
                ui.add_enabled(params.reference.value() == REF_OFFSET, widgets::ParamSlider::for_param(&params.offset, setter).with_width(280.0));
                ui.end_row();
                row(ui, "LEVEL");
                ui.add(widgets::ParamSlider::for_param(&params.level, setter).with_width(280.0));
                ui.end_row();
                row(ui, "RUN");
                ui.add(widgets::ParamSlider::for_param(&params.run, setter).with_width(280.0));
                ui.end_row();
                row(ui, "DATE");
                ui.add(widgets::ParamSlider::for_param(&params.date, setter).with_width(280.0));
                ui.end_row();
            });
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_text() {
        // 12:34:56 at 48 kHz, TC25 and TC29 (drop frame: ';')
        let ds = (12 * 3600 + 34 * 60 + 56) * 48000;
        assert_eq!(tc_text(1, 48000, ds), "12:34:56:00");
        assert!(tc_text(2, 48000, ds).contains(';'));
    }
}

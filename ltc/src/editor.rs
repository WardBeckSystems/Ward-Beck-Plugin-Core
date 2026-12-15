// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The LTC Generator's panel: the code it sends now on a red screen (HH:MM:SS:FF, ';' before the frames in drop
//! frame), then RATE, REFERENCE, OFFSET and LEVEL on barrel Elma knobs, RUN and DATE on latching keys.

use crate::{LtcParams, Shared, REF_OFFSET, REF_TRANSPORT};
use nih_plug::prelude::*;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use wbs_generators::ltc::{label, RATES};
use wbs_panel::egui::{self, Align2, Color32, FontId, Frame, RichText, Vec2};
use wbs_panel::nih_plug_egui::{create_egui_editor, EguiState};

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
        let plate = Color32::from_rgb(0x0e, 0x0f, 0x11);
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
            ui.add_space(12.0);
            // RATE · REFERENCE · OFFSET · LEVEL on barrel Elma knobs (LEVEL a gain: the double wing), RUN and DATE keys
            // (user, 2026-12-14: "in the vst plugin we need the elma style knobs and a darker black bg")
            ui.horizontal(|ui| {
                knob(ui, setter, &params.rate, "RATE", [0xff, 0xbf, 0x5a, 0xe8, 0x8a, 0x00, 0x9c, 0x5a, 0x00]);
                knob(ui, setter, &params.reference, "REFERENCE", [0x4d, 0x52, 0x5a, 0x22, 0x25, 0x2a, 0x10, 0x12, 0x15]);
                ui.add_enabled_ui(params.reference.value() == REF_OFFSET, |ui| {
                    knob(ui, setter, &params.offset, "OFFSET", [0x4d, 0x52, 0x5a, 0x22, 0x25, 0x2a, 0x10, 0x12, 0x15]);
                });
                knob(ui, setter, &params.level, "LEVEL", [0xff, 0x66, 0x4d, 0xd9, 0x32, 0x18, 0x87, 0x19, 0x08]);
                ui.vertical(|ui| {
                    ui.add_space(8.0);
                    key(ui, setter, &params.run, "RUN");
                    ui.add_space(10.0);
                    key(ui, setter, &params.date, "DATE");
                });
            });
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    })
}

/// One barrel Elma knob of `param` with its name above and its value below (`cap`: highlight, body, edge as RGB).
/// Drag up / down (Shift: fine), scroll a step, double-click: its default. A gain turns on the double wing.
fn knob<P: Param>(ui: &mut egui::Ui, setter: &ParamSetter, param: &P, name: &str, cap: [u8; 9]) {
    let ink = Color32::from_rgb(0xe6, 0xea, 0xee);
    let on = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(92.0, 118.0), egui::Sense::click_and_drag());
    if on {
        if resp.drag_started() {
            setter.begin_set_parameter(param);
        }
        if resp.dragged() {
            let k = if ui.input(|i| i.modifiers.shift) { 0.0008 } else { 0.004 };
            setter.set_parameter_normalized(param, (param.unmodulated_normalized_value() - resp.drag_delta().y * k).clamp(0.0, 1.0));
        }
        if resp.drag_stopped() {
            setter.end_set_parameter(param);
        }
        if resp.double_clicked() {
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, param.default_normalized_value());
            setter.end_set_parameter(param);
        }
        let dy = if resp.hovered() { ui.input(|i| i.raw_scroll_delta.y) } else { 0.0 };
        if dy != 0.0 {
            let step = param.step_count().map_or(0.01, |n| 1.0 / n.max(1) as f32);
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, (param.unmodulated_normalized_value() + dy.signum() * step).clamp(0.0, 1.0));
            setter.end_set_parameter(param);
        }
    }
    let p = ui.painter();
    let dim = |c: Color32| if on { c } else { c.gamma_multiply(0.4) };
    p.text(rect.center_top() + Vec2::new(0.0, 7.0), Align2::CENTER_CENTER, name, FontId::proportional(11.0), dim(ink));
    let c = rect.center() - Vec2::new(0.0, 2.0);
    let r = 30.0;
    // the scale: eleven ticks over the travel (−135° … +135°)
    for i in 0..11 {
        let a = (-135.0 + 27.0 * i as f32).to_radians();
        let d = Vec2::new(a.sin(), -a.cos());
        p.line_segment([c + d * (r + 3.0), c + d * (r + 7.0)], egui::Stroke::new(1.2, dim(Color32::from_rgb(0xd5, 0xdb, 0xe0))));
    }
    let a = (-135.0 + 270.0 * param.modulated_normalized_value()).to_radians();
    let col = |i: usize| Color32::from_rgb(cap[i], cap[i + 1], cap[i + 2]);
    let ptr = if cap[3] > 0xa0 && cap[4] > 0x80 { Color32::from_rgb(0x18, 0x1b, 0x1e) } else { Color32::WHITE };
    wbs_panel::elma_knob(p, c, r, a, [dim(col(0)), dim(col(3)), dim(col(6)), dim(ptr)], wbs_panel::is_gain(param.name(), param.unit()), 1.0);
    p.text(rect.center_bottom() - Vec2::new(0.0, 8.0), Align2::CENTER_CENTER, param.to_string(), FontId::monospace(10.0), dim(Color32::from_rgb(0xff, 0x3b, 0x2f)));
    resp.on_hover_text(format!("{name}: {param}"));
}

/// A latching key of `param`: lit green while in. Why: RUN and DATE are on / off, as the modules' keys.
fn key(ui: &mut egui::Ui, setter: &ParamSetter, param: &BoolParam, name: &str) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(64.0, 30.0), egui::Sense::click());
    if resp.clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter(param, !param.value());
        setter.end_set_parameter(param);
    }
    let on = param.value();
    let p = ui.painter();
    p.rect_filled(rect, 3.0, if on { Color32::from_rgb(0x16, 0x98, 0x53) } else { Color32::from_rgb(0x24, 0x27, 0x2b) });
    p.rect_stroke(rect, 3.0, egui::Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, name, FontId::proportional(12.0), if on { Color32::from_rgb(0x04, 0x14, 0x0a) } else { Color32::from_rgb(0xe6, 0xea, 0xee) });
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

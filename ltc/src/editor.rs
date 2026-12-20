// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The LTC (Linear Timecode) Generator's panel: the code it sends now on a red screen (hours:minutes:seconds:frames, ';' before the frames in drop
//! frame), then RATE, REFERENCE, OFFSET and LEVEL on barrel Elma knobs, RUN and DATE on latching keys.

use crate::{LtcParameters, Shared, REFERENCE_OFFSET, REFERENCE_TRANSPORT};
use nih_plug::prelude::*;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use wbs_generators::ltc::{label, RATES};
use wbs_panel::egui::{self, Align2, Color32, FontId, Frame, RichText, Vec2};
use wbs_panel::nih_plug_egui::{create_egui_editor, EguiState};

const WIDTH: u32 = 460;
const HEIGHT: u32 = 330;

pub fn default_state() -> Arc<EguiState> {
    EguiState::from_size(WIDTH, HEIGHT)
}

/// The code at sample `ds` of the day: "12:34:56:12" (";" in drop frame).
pub fn timecode_text(rate: usize, sample_rate: u64, day_sample: u64) -> String {
    let rate = RATES[rate.min(RATES.len() - 1)];
    let frame_number = (day_sample as u128 * rate.num as u128 / (sample_rate.max(1) as u128 * rate.den as u128)) as u64;
    let label_parts = label(&rate, frame_number);
    format!("{:02}:{:02}:{:02}{}{:02}", label_parts.h, label_parts.m, label_parts.s, if rate.drop { ';' } else { ':' }, label_parts.f)
}

pub fn create(params: Arc<LtcParameters>, shared: Arc<Shared>) -> Option<Box<dyn Editor>> {
    create_egui_editor(params.editor_state.clone(), (), |context, _| wbs_panel::setup(context), move |context, setter, _| {
        let plate = Color32::from_rgb(0x0e, 0x0f, 0x11);
        let ink = Color32::from_rgb(0xe6, 0xea, 0xee);
        egui::CentralPanel::default().frame(Frame::NONE.fill(plate).inner_margin(14.0)).show(context, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("WBS").strong().color(ink));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new("LTC GENERATOR").strong().color(ink));
                });
            });
            ui.add_space(6.0);
            // the screen
            let (screen, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 70.0), egui::Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(screen, 4.0, Color32::from_rgb(0x08, 0x08, 0x08));
            let sounding = shared.sounding.load(Ordering::Relaxed);
            let rate = shared.rate.load(Ordering::Relaxed) as usize;
            let text = if sounding {
                timecode_text(rate, shared.sample_rate.load(Ordering::Relaxed) as u64, shared.day_sample.load(Ordering::Relaxed))
            } else if params.reference.value() == REFERENCE_TRANSPORT && params.run.value() {
                "--:--:--:--".into()
            } else {
                "STOPPED".into()
            };
            let red = Color32::from_rgb(0xff, 0x3b, 0x2f);
            painter.text(screen.center() - Vec2::new(0.0, 6.0), Align2::CENTER_CENTER, text, FontId::monospace(40.0), if sounding { red } else { red.gamma_multiply(0.35) });
            let rate_entry = RATES[rate.min(RATES.len() - 1)];
            painter.text(screen.center_bottom() - Vec2::new(0.0, 9.0), Align2::CENTER_CENTER, format!("{} · {} fps · {}", rate_entry.model, rate_entry.name(), crate::REFERENCES[params.reference.value().clamp(0, 4) as usize]), FontId::monospace(11.0), red.gamma_multiply(0.7));
            ui.add_space(12.0);
            // RATE · REFERENCE · OFFSET · LEVEL on barrel Elma knobs (LEVEL a gain: the double wing), RUN and DATE keys
            // (user, 2026-12-14: "in the vst plugin we need the elma style knobs and a darker black bg")
            ui.horizontal(|ui| {
                knob(ui, setter, &params.rate, "RATE", [0xff, 0xbf, 0x5a, 0xe8, 0x8a, 0x00, 0x9c, 0x5a, 0x00]);
                knob(ui, setter, &params.reference, "REFERENCE", [0x4d, 0x52, 0x5a, 0x22, 0x25, 0x2a, 0x10, 0x12, 0x15]);
                ui.add_enabled_ui(params.reference.value() == REFERENCE_OFFSET, |ui| {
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
        context.request_repaint_after(std::time::Duration::from_millis(33));
    })
}

/// One barrel Elma knob of `param` with its name above and its value below (`cap`: highlight, body, edge as red, green, blue bytes).
/// Drag up / down (Shift: fine), scroll a step, double-click: its default. A gain turns on the double wing.
fn knob<Parameter: Param>(ui: &mut egui::Ui, setter: &ParamSetter, parameter: &Parameter, name: &str, cap: [u8; 9]) {
    let ink = Color32::from_rgb(0xe6, 0xea, 0xee);
    let on = ui.is_enabled();
    let (area, response) = ui.allocate_exact_size(Vec2::new(92.0, 118.0), egui::Sense::click_and_drag());
    if on {
        if response.drag_started() {
            setter.begin_set_parameter(parameter);
        }
        if response.dragged() {
            let sensitivity = if ui.input(|input| input.modifiers.shift) { 0.0008 } else { 0.004 };
            setter.set_parameter_normalized(parameter, (parameter.unmodulated_normalized_value() - response.drag_delta().y * sensitivity).clamp(0.0, 1.0));
        }
        if response.drag_stopped() {
            setter.end_set_parameter(parameter);
        }
        if response.double_clicked() {
            setter.begin_set_parameter(parameter);
            setter.set_parameter_normalized(parameter, parameter.default_normalized_value());
            setter.end_set_parameter(parameter);
        }
        let scroll = if response.hovered() { ui.input(|input| input.raw_scroll_delta.y) } else { 0.0 };
        if scroll != 0.0 {
            let step = parameter.step_count().map_or(0.01, |steps| 1.0 / steps.max(1) as f32);
            setter.begin_set_parameter(parameter);
            setter.set_parameter_normalized(parameter, (parameter.unmodulated_normalized_value() + scroll.signum() * step).clamp(0.0, 1.0));
            setter.end_set_parameter(parameter);
        }
    }
    let painter = ui.painter();
    let dim = |colour: Color32| if on { colour } else { colour.gamma_multiply(0.4) };
    painter.text(area.center_top() + Vec2::new(0.0, 7.0), Align2::CENTER_CENTER, name, FontId::proportional(11.0), dim(ink));
    let centre = area.center() - Vec2::new(0.0, 2.0);
    let radius = 30.0;
    // the scale: eleven ticks over the travel (−135° … +135°)
    for tick_index in 0..11 {
        let tick_angle = (-135.0 + 27.0 * tick_index as f32).to_radians();
        let tick_direction = Vec2::new(tick_angle.sin(), -tick_angle.cos());
        painter.line_segment([centre + tick_direction * (radius + 3.0), centre + tick_direction * (radius + 7.0)], egui::Stroke::new(1.2, dim(Color32::from_rgb(0xd5, 0xdb, 0xe0))));
    }
    let angle = (-135.0 + 270.0 * parameter.modulated_normalized_value()).to_radians();
    let cap_colour = |index: usize| Color32::from_rgb(cap[index], cap[index + 1], cap[index + 2]);
    let pointer_colour = if cap[3] > 0xa0 && cap[4] > 0x80 { Color32::from_rgb(0x18, 0x1b, 0x1e) } else { Color32::WHITE };
    wbs_panel::elma_knob(painter, centre, radius, angle, [dim(cap_colour(0)), dim(cap_colour(3)), dim(cap_colour(6)), dim(pointer_colour)], wbs_panel::is_gain(parameter.name(), parameter.unit()), 1.0);
    painter.text(area.center_bottom() - Vec2::new(0.0, 8.0), Align2::CENTER_CENTER, parameter.to_string(), FontId::monospace(10.0), dim(Color32::from_rgb(0xff, 0x3b, 0x2f)));
    response.on_hover_text(format!("{name}: {parameter}"));
}

/// A latching key of `param`: lit green while in. Why: RUN and DATE are on / off, as the modules' keys.
fn key(ui: &mut egui::Ui, setter: &ParamSetter, parameter: &BoolParam, name: &str) {
    let (area, response) = ui.allocate_exact_size(Vec2::new(64.0, 30.0), egui::Sense::click());
    if response.clicked() {
        setter.begin_set_parameter(parameter);
        setter.set_parameter(parameter, !parameter.value());
        setter.end_set_parameter(parameter);
    }
    let on = parameter.value();
    let painter = ui.painter();
    painter.rect_filled(area, 3.0, if on { Color32::from_rgb(0x16, 0x98, 0x53) } else { Color32::from_rgb(0x24, 0x27, 0x2b) });
    painter.rect_stroke(area, 3.0, egui::Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Inside);
    painter.text(area.center(), Align2::CENTER_CENTER, name, FontId::proportional(12.0), if on { Color32::from_rgb(0x04, 0x14, 0x0a) } else { Color32::from_rgb(0xe6, 0xea, 0xee) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_text() {
        // 12:34:56 at 48 kilohertz, TC25 and TC29 (drop frame: ';')
        let day_sample = (12 * 3600 + 34 * 60 + 56) * 48000;
        assert_eq!(timecode_text(1, 48000, day_sample), "12:34:56:00");
        assert!(timecode_text(2, 48000, day_sample).contains(';'));
    }
}

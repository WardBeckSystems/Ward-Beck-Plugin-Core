// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The small parts of a face: the wires, the engraving, the push keys and the lamps.

use super::paint::{brightness, colour_of, css_radial, mix_colours, rgba, shade_circle, soft_circle, text_at, INK};
use super::super::layout::{At, Lamp, PanelMillimetres, Push, Text, FACE_BUMP};
use super::super::state::{id_of, put, setting, Wiring};
use crate::egui::{Align2, Color32, Id, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
use crate::map;
use nih_plug::prelude::ParamSetter;

// ---------------------------------------------------------------------------------------------
// The parts

pub(super) fn wire(painter: &Painter, panel: &PanelMillimetres, from: At, to: At) {
    let (left, right) = (from[0].min(to[0]), from[0].max(to[0]));
    let (upper, lower) = (from[1].max(to[1]), from[1].min(to[1]));
    let across = right - left > upper - lower;
    let (start, end) = if across {
        let middle = (upper + lower) / 2.0;
        (panel.at([left, middle]), panel.at([right, middle]))
    } else {
        let middle = (left + right) / 2.0;
        (panel.at([middle, upper]), panel.at([middle, lower]))
    };
    painter.line_segment([start, end], Stroke::new(panel.geometry.pixels(1.5), colour_of(INK)));
}

pub(super) fn engrave(painter: &Painter, panel: &PanelMillimetres, text_part: &Text) {
    let size = panel.pixels(text_part.size.unwrap_or(2.5) + FACE_BUMP);
    let centre = panel.at(text_part.at);
    let drawn = if text_part.down {
        // letter over letter, a line each (writing-mode: vertical-lr, upright)
        let letters: Vec<char> = text_part.lettering.chars().collect();
        let letter_count = letters.len() as f32;
        for (letter_index, letter) in letters.iter().enumerate() {
            let letter_down = centre.y + (letter_index as f32 - (letter_count - 1.0) / 2.0) * size;
            text_at(painter, Pos2::new(centre.x, letter_down), &letter.to_string(), size, 0.0, colour_of(INK), Align2::CENTER_CENTER);
        }
        Rect::from_center_size(centre, Vec2::new(size, size * letter_count))
    } else {
        text_at(painter, centre, &text_part.lettering, size, size * 0.02, colour_of(INK), Align2::CENTER_CENTER)
    };
    if map::on() {
        map::note(painter.ctx(), "text", &text_part.lettering, "", drawn);
    }
}

pub(super) fn push(ui: &mut Ui, setter: &ParamSetter, wiring: &dyn Wiring, panel: &PanelMillimetres, push_part: &Push, id: Id) -> Response {
    let centre = panel.at(push_part.at);
    let radius = panel.pixels(push_part.diameter / 2.0);
    let bind = wiring.bind(&push_part.key);
    let response = ui.interact(
        Rect::from_center_size(centre, Vec2::splat(2.0 * radius)),
        id,
        if bind.is_some() { Sense::click() } else { Sense::hover() },
    );
    let on_now = |ui: &Ui| match (&bind, push_part.value) {
        (Some(binding), Some(value)) => (setting(binding, ui, id_of(&push_part.key, id)) - value).abs() < 0.5,
        (Some(binding), None) => setting(binding, ui, id_of(&push_part.key, id)) > 0.5,
        (None, _) => false,
    };
    if response.clicked() {
        if let Some(binding) = &bind {
            let was = on_now(ui);
            match push_part.value {
                Some(value) => put(binding, ui, setter, id_of(&push_part.key, id), value),
                None => put(binding, ui, setter, id_of(&push_part.key, id), if was { 0.0 } else { 1.0 }),
            }
        }
    }
    let on = on_now(ui);
    let painter = ui.painter();
    let geometry = &panel.geometry;
    let (gradient_stops, cap_radius): (Vec<(f32, Color32)>, f32) = {
        let colour_stops = match push_part.colour.as_str() {
            "red" => vec![(0.0, colour_of(0xff8a75)), (0.55, colour_of(0xd93218)), (1.0, colour_of(0x871908))],
            "black" => vec![(0.0, colour_of(0x5a6068)), (0.6, colour_of(0x202327)), (1.0, colour_of(0x0e1012))],
            _ => vec![(0.0, colour_of(0xffffff)), (0.65, colour_of(0xd5d9de)), (1.0, colour_of(0x8c9298))],
        };
        (
            if on { colour_stops.into_iter().map(|(position, colour)| (position, brightness(colour, 0.9))).collect() } else { colour_stops },
            if on { radius * 0.92 } else { radius },
        )
    };
    if on {
        soft_circle(painter, centre, cap_radius, geometry.pixels(1.0), rgba(0, 0.6));
    } else {
        soft_circle(painter, centre + Vec2::new(0.0, geometry.pixels(2.0)), cap_radius, geometry.pixels(3.0), rgba(0, 0.55));
    }
    let inner = cap_radius - geometry.pixels(1.0);
    let (inset_shift, inset_blur, inset_alpha) =
        if on { (geometry.pixels(1.0), geometry.pixels(3.0), 0.55) } else { (-geometry.pixels(1.0), geometry.pixels(2.0), 0.35) };
    shade_circle(painter, centre, cap_radius, &|point| {
        let base = css_radial(point, centre, cap_radius, (0.35, 0.30), &gradient_stops);
        // the inset shadow: where the cap, moved by the shadow's offset, no longer covers
        let depth = cap_radius - (point - (centre + Vec2::new(0.0, inset_shift))).length();
        let shadow = (1.0 - (depth / inset_blur).clamp(0.0, 1.0)) * inset_alpha;
        mix_colours(base, Color32::BLACK, shadow)
    });
    painter.circle_stroke(centre, inner + geometry.pixels(0.5), Stroke::new(geometry.pixels(1.0), colour_of(0x0c0d0e)));
    if map::on() {
        map::note(ui.ctx(), "push", &push_part.label, if on { "in" } else { "out" }, response.rect);
    }
    response.on_hover_text(if bind.is_some() { push_part.label.clone() } else { format!("{}: the Audio Tap's (not in the plugin)", push_part.label) })
}

pub(super) fn lamp(ui: &Ui, wiring: &dyn Wiring, panel: &PanelMillimetres, lamp_part: &Lamp) {
    let centre = panel.at(lamp_part.at);
    let radius = panel.pixels(lamp_part.size.unwrap_or(4.6)) / 2.0;
    let meter = lamp_part.meter.as_ref().is_none_or(|meter_name| wiring.meter(meter_name) > 0.5);
    let when = lamp_part
        .when
        .iter()
        .all(|key| wiring.bind(key).is_some_and(|binding| setting(&binding, ui, id_of(key, Id::NULL)) > 0.5));
    let lit = meter && when;
    let (off_highlight, off_colour, highlight, lit_colour, glow) = match lamp_part.colour.as_str() {
        "green" => (0x0d4a22, 0x062812, 0x75ffad, 0x12a84e, rgba(0x22c55e, 0.75)),
        "amber" => (0x5a3e00, 0x2e2000, 0xffe875, 0xd99b00, rgba(0xf59e0b, 0.75)),
        _ => (0x6e1406, 0x3a0a02, 0xff8a75, 0xd41e08, rgba(0xef4444, 0.75)),
    };
    let painter = ui.painter();
    let geometry = &panel.geometry;
    if lit {
        soft_circle(painter, centre, radius + geometry.pixels(1.0), geometry.pixels(5.0), glow);
    }
    let gradient_stops = if lit {
        [(0.0, colour_of(highlight)), (0.6, colour_of(lit_colour)), (1.0, colour_of(off_colour))]
    } else {
        [(0.0, colour_of(off_highlight)), (0.7, colour_of(off_colour)), (1.0, Color32::BLACK)]
    };
    shade_circle(painter, centre, radius, &|point| css_radial(point, centre, radius, (0.4, 0.35), &gradient_stops));
    painter.circle_stroke(centre, radius - geometry.pixels(0.5), Stroke::new(geometry.pixels(1.0), colour_of(0x141618)));
    if map::on() {
        map::note(ui.ctx(), "led", &lamp_part.label, if lit { "on" } else { "off" }, Rect::from_center_size(centre, Vec2::splat(2.0 * radius)));
    }
}

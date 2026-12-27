// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The edgewise VU (volume unit) meter: its card, its vane with spring and damping, and its glass. The card is sampled
//! from the XTM (Ward-Beck XTM console) and carries the WBS (Ward-Beck Systems) logo.

use super::paint::{colour_of, draw_logo, gradient_at, linear_rectangle, rgba, text_at};
use super::super::layout::{PanelMillimetres, Vu};
use super::super::state::Wiring;
use crate::egui::epaint::{Mesh, PathShape, PathStroke, Vertex, WHITE_UV};
use crate::egui::{self, Align2, Color32, Id, Pos2, Rect, Stroke, Ui, Vec2};
use crate::map;

// ---------------------------------------------------------------------------------------------
// The edgewise VU meter (the M466M / M467 movement), in its own 144 × 420 drawing (18 … 162, 10 … 430) stretched to
// its hole

/// −20 … +3 VU → the card's height down its drawing
fn vu_card_down(reading: f32) -> f32 {
    const SCALE_POINTS: [(f32, f32); 12] = [
        (-20.0, 375.0),
        (-10.0, 347.0),
        (-7.0, 325.0),
        (-5.0, 301.0),
        (-4.0, 279.0),
        (-3.0, 256.0),
        (-2.0, 231.0),
        (-1.0, 205.0),
        (0.0, 178.0),
        (1.0, 146.0),
        (2.0, 112.0),
        (3.0, 74.0),
    ];
    if reading <= -20.0 || !reading.is_finite() {
        return 375.0;
    }
    if reading >= 3.0 {
        return 74.0;
    }
    for pair in SCALE_POINTS.windows(2) {
        let ((reading_low, down_low), (reading_high, down_high)) = (pair[0], pair[1]);
        if reading <= reading_high {
            return down_low + (reading - reading_low) / (reading_high - reading_low) * (down_high - down_low);
        }
    }
    178.0
}

#[derive(Clone, Copy)]
struct Vane {
    down: f32,
    velocity: f32,
    time: f64,
}

pub(super) fn vu(ui: &Ui, wiring: &dyn Wiring, panel: &PanelMillimetres, meter_part: &Vu, id: Id) {
    let geometry = &panel.geometry;
    // sized from the panel's width only, the same VU meter on every module (vuSize)
    let width = geometry.pixels(meter_part.width / panel.width * panel.width_units);
    let height = geometry.pixels(meter_part.height / panel.width * panel.width_units);
    let centre = panel.at(meter_part.at);
    let bezel_box = Rect::from_center_size(centre, Vec2::new(width, height));
    let (scale_across, scale_down) = (width / 144.0, height / 420.0);
    let at = |across: f32, down: f32| Pos2::new(bezel_box.left() + (across - 18.0) * scale_across, bezel_box.top() + (down - 10.0) * scale_down);
    let rectangle = |left: f32, top: f32, box_width: f32, box_height: f32| Rect::from_min_max(at(left, top), at(left + box_width, top + box_height));
    let painter = ui.painter();
    let smaller_scale = scale_across.min(scale_down);
    // the bezel
    painter.rect_filled(rectangle(18.0, 10.0, 144.0, 420.0), 4.0 * smaller_scale, colour_of(0x0b0b0c));
    let metal = [
        (0.0, colour_of(0x4e4c47)),
        (0.08, colour_of(0xb8b3a6)),
        (0.2, colour_of(0x6e6b63)),
        (0.8, colour_of(0x6e6b63)),
        (0.92, colour_of(0xc9c4b6)),
        (1.0, colour_of(0x3a3834)),
    ];
    linear_rectangle(painter, rectangle(22.0, 14.0, 136.0, 412.0), &metal, true);
    painter.rect_stroke(
        rectangle(22.0, 14.0, 136.0, 412.0),
        3.0 * smaller_scale,
        Stroke::new(1.5 * smaller_scale, colour_of(0x222222)),
        egui::StrokeKind::Middle,
    );
    painter.rect_filled(rectangle(28.0, 20.0, 124.0, 400.0), 2.0 * smaller_scale, colour_of(0x2b2823));
    // the card behind its lens: the meters' cream under their amber lamps (sampled from the XTM's dial)
    let lens = rectangle(32.0, 23.0, 116.0, 394.0);
    let clipped = painter.with_clip_rect(lens.intersect(painter.clip_rect()));
    linear_rectangle(
        &clipped,
        rectangle(28.0, 20.0, 124.0, 400.0),
        &[
            (0.0, colour_of(0xe6b766)),
            (0.1, colour_of(0xf2b852)),
            (0.3, colour_of(0xf6bf55)),
            (0.5, colour_of(0xf7c662)),
            (0.68, colour_of(0xf9d27c)),
            (0.9, colour_of(0xf8cf7a)),
            (1.0, colour_of(0xdfb877)),
        ],
        false,
    );
    linear_rectangle(
        &clipped,
        rectangle(28.0, 20.0, 23.0, 400.0),
        &[(0.0, colour_of(0x171512)), (0.35, colour_of(0x2c2822)), (0.75, colour_of(0x5a4a32)), (1.0, colour_of(0x9a7c4a))],
        true,
    );
    clipped.line_segment([at(51.0, 20.0), at(51.0, 420.0)], Stroke::new(smaller_scale, colour_of(0x5c5446)));
    // the scale
    let red = colour_of(0xb8291c);
    let ink = colour_of(0x262420);
    let line = |start: f32, down: f32, thickness: f32, colour: Color32| {
        clipped.line_segment([at(start, down), at(128.0, down)], Stroke::new(thickness * scale_down, colour))
    };
    let label = |right: f32, baseline: f32, text: &str, size: f32, colour: Color32| {
        // text-anchor end at its baseline
        text_at(&clipped, at(right, baseline - size * 0.36), text, size * scale_down, 0.0, colour, Align2::RIGHT_CENTER);
    };
    line(94.0, 74.0, 2.2, red);
    clipped.line_segment([at(128.0, 74.0), at(128.0, 178.0)], Stroke::new(2.8 * scale_across, red));
    label(89.0, 79.0, "+3", 14.0, red);
    line(104.0, 112.0, 2.0, red);
    label(98.0, 117.0, "+2", 14.0, red);
    line(108.0, 146.0, 2.0, red);
    label(102.0, 151.0, "+1", 14.0, red);
    line(112.0, 178.0, 2.2, red);
    clipped.line_segment([at(128.0, 178.0), at(128.0, 375.0)], Stroke::new(1.8 * scale_across, ink));
    line(104.0, 178.0, 2.0, ink);
    label(98.0, 183.0, "0", 15.0, ink);
    label(82.0, 182.0, "VU", 10.0, ink);
    for tick_down in [205.0, 231.0, 256.0, 279.0] {
        line(112.0, tick_down, 1.5, ink);
    }
    line(104.0, 301.0, 1.9, ink);
    label(98.0, 305.0, "-5", 13.0, ink);
    line(113.0, 325.0, 1.4, ink);
    line(104.0, 347.0, 1.8, ink);
    label(98.0, 351.0, "-10", 12.0, ink);
    line(106.0, 375.0, 1.6, ink);
    label(100.0, 379.0, "-20", 11.0, ink);
    // the dial's WBS logo
    draw_logo(&clipped, &|(across, down)| at(66.0 + across * 0.73, 36.4 + down * 0.73), colour_of(0x3b362e));
    // the vane, its spring and damping (moveVane)
    let now = ui.input(|input| input.time);
    let target = vu_card_down(wiring.meter(&meter_part.meter));
    let mut vane_state =
        ui.ctx().data(|storage| storage.get_temp::<Vane>(id)).unwrap_or(Vane { down: vu_card_down(-20.0), velocity: 0.0, time: now });
    let step_seconds = ((now - vane_state.time) as f32).clamp(0.0, 0.05);
    vane_state.velocity = (vane_state.velocity + (target - vane_state.down) * 175.0 * step_seconds) * (-22.5 * step_seconds).exp();
    vane_state.down += vane_state.velocity * step_seconds;
    vane_state.time = now;
    ui.ctx().data_mut(|storage| storage.insert_temp(id, vane_state));
    let turn = ((vane_state.down - 178.0) / 197.0 * 3.2).to_radians();
    let (sine, cosine) = turn.sin_cos();
    let vane_point = |along: f32, offset: f32| {
        let from_pivot = along - 26.0;
        at(26.0 + from_pivot * cosine - offset * sine, vane_state.down + from_pivot * sine + offset * cosine)
    };
    clipped.add(egui::Shape::convex_polygon(
        vec![vane_point(30.0, 4.0), vane_point(86.0, 4.0), vane_point(86.0, 8.0), vane_point(30.0, 9.0)],
        rgba(0, 0.32),
        Stroke::NONE,
    ));
    let vane = [(0.0, colour_of(0xff5a36)), (0.45, colour_of(0xd92b14)), (1.0, colour_of(0x8c1507))];
    let mut mesh = Mesh::default();
    for (along, offset) in [(26.0, -3.5), (85.0, -1.8), (85.0, 1.8), (26.0, 3.5)] {
        mesh.vertices.push(Vertex { pos: vane_point(along, offset), uv: WHITE_UV, color: gradient_at(&vane, (offset + 3.5) / 7.0) });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    clipped.add(mesh);
    clipped.line_segment([vane_point(28.0, -1.5), vane_point(84.0, -0.8)], Stroke::new(0.8 * scale_down, rgba(0xff9c85, 0.8)));
    clipped.add(egui::Shape::convex_polygon(
        vec![vane_point(26.0, -7.0), vane_point(40.0, -7.0), vane_point(40.0, 7.0), vane_point(26.0, 7.0)],
        colour_of(0x7a1509),
        Stroke::NONE,
    ));
    if (target - vane_state.down).abs() > 0.01 || vane_state.velocity.abs() > 0.01 {
        ui.ctx().request_repaint();
    }
    // the glass: the dome's light across and down, the lens' bright edges, the bezel's line
    let dome_across = [
        (0.0, rgba(0, 0.45)),
        (0.06, rgba(0xfff9e6, 0.45)),
        (0.13, rgba(0xffffff, 0.1)),
        (0.24, rgba(0xffffff, 0.3)),
        (0.34, rgba(0xffffff, 0.05)),
        (0.68, rgba(0, 0.03)),
        (0.86, rgba(0xfff6d6, 0.25)),
        (0.94, rgba(0xffffff, 0.45)),
        (1.0, rgba(0, 0.5)),
    ];
    let dome_down = [
        (0.0, rgba(0xffffff, 0.55)),
        (0.04, rgba(0x1a1712, 0.3)),
        (0.1, rgba(0xffffff, 0.12)),
        (0.5, rgba(0xffffff, 0.0)),
        (0.9, rgba(0xffffff, 0.12)),
        (0.96, rgba(0x1a1712, 0.3)),
        (1.0, rgba(0xffffff, 0.55)),
    ];
    linear_rectangle(&clipped, rectangle(28.0, 20.0, 124.0, 400.0), &dome_across, true);
    linear_rectangle(&clipped, rectangle(28.0, 20.0, 124.0, 400.0), &dome_down, false);
    let curve = |edge: f32, middle: f32| {
        let points: Vec<Pos2> = (0..=16)
            .map(|step| {
                let fraction = step as f32 / 16.0;
                let across = 32.0 + 116.0 * fraction;
                let down = (1.0 - fraction) * (1.0 - fraction) * edge + 2.0 * fraction * (1.0 - fraction) * middle + fraction * fraction * edge;
                at(across, down)
            })
            .collect();
        painter.add(PathShape::line(points, PathStroke::new(2.0 * scale_down, rgba(0xffffff, 0.65))));
    };
    curve(25.0, 19.0);
    curve(415.0, 421.0);
    painter.rect_stroke(
        rectangle(22.0, 14.0, 136.0, 412.0),
        3.0 * smaller_scale,
        Stroke::new(1.5 * smaller_scale, colour_of(0x111111)),
        egui::StrokeKind::Middle,
    );
    if map::on() {
        map::note(ui.ctx(), "vu", "VU", &format!("{:.1}", wiring.meter(&meter_part.meter)), bezel_box);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vu_scale_is_the_xtms() {
        assert_eq!(vu_card_down(0.0), 178.0);
        assert_eq!(vu_card_down(-30.0), 375.0);
        assert_eq!(vu_card_down(5.0), 74.0);
    }
}

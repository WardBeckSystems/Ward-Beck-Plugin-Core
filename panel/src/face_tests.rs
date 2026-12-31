// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Tests of the [`Face`] kit without a window: what it paints, and what its knobs and keys write to the host
//! (WardBeckSystems/WBSps.ca-Site-building-tools#134).

use crate::egui::{Color32, Pos2, Rect, Shape, Ui, Vec2};
use crate::test_screen::{segments, texts, values_set, whole_write, HostCall, RecordingHost, Screen};
use crate::{ink, Button, Cap, Dial, Face, KnobGeometry, KnobStyle, Led, Size, WIDTH};
use nih_plug::prelude::{BoolParam, FloatParam, FloatRange, IntParam, IntRange, Param, ParamSetter};

const LENGTH: f32 = 400.0;
const DIAL: (f32, f32) = (320.0, 80.0);
const KEYS: [f32; 2] = [200.0, 140.0];
const LEVER: (f32, f32) = (60.0, 80.0);

/// The face at one pixel per drawing unit.
fn face() -> Face {
    Face::fit(Rect::from_min_size(Pos2::ZERO, Vec2::new(WIDTH, LENGTH)), LENGTH)
}

/// Runs `steps` on a screen that shows what `draw` draws.
fn with_screen<Answer>(mut draw: impl FnMut(&mut Ui), steps: impl FnOnce(&mut Screen<&mut dyn FnMut(&mut Ui)>) -> Answer) -> Answer {
    steps(&mut Screen::new(Vec2::new(WIDTH, LENGTH), &mut draw as &mut dyn FnMut(&mut Ui)))
}

fn draw_dial<Parameter: Param>(ui: &mut Ui, host: &RecordingHost, parameter: &Parameter) {
    let geometry = KnobGeometry { along: DIAL.0, across: DIAL.1, size: Size::Large };
    let style = KnobStyle { cap: Cap::Red, scale: &[(0.0, "-20"), (1.0, "0")], ticks: 3 };
    face().dial(ui, &ParamSetter::new(host), parameter, geometry, style, Dial::default());
}

fn level(value: f32) -> FloatParam {
    FloatParam::new("Level", value, FloatRange::Linear { min: 0.0, max: 1.0 })
}

#[test]
fn dial_drags_between_one_begin_and_one_end() {
    let (host, parameter) = (RecordingHost::default(), level(0.5));
    let centre = face().screen_point(DIAL.0, DIAL.1);
    with_screen(|ui| draw_dial(ui, &host, &parameter), |screen| {
        screen.press(centre);
        assert_eq!(host.take(), vec![], "a press alone turns nothing");
        screen.move_to(centre - Vec2::new(0.0, 50.0));
        screen.release(centre - Vec2::new(0.0, 50.0));
    });
    let calls = host.take();
    let pointer = parameter.as_ptr();
    assert_eq!(calls.first(), Some(&HostCall::Begin(pointer)), "{calls:?}");
    assert_eq!(calls.last(), Some(&HostCall::End(pointer)), "{calls:?}");
    // 50 pixels up at 0.004 a pixel; the release frame may write once more with no movement
    let values = values_set(&calls);
    assert!((values[0] - 0.7).abs() < 1e-4, "{values:?}");
    assert_eq!(calls.len(), values.len() + 2, "one begin and one end: {calls:?}");
}

#[test]
fn dial_scrolls_one_position_and_double_click_restores() {
    let (host, smooth) = (RecordingHost::default(), level(0.5));
    let centre = face().screen_point(DIAL.0, DIAL.1);
    with_screen(|ui| draw_dial(ui, &host, &smooth), |screen| {
        screen.scroll(centre, 10.0);
        assert_eq!(host.take(), whole_write(smooth.as_ptr(), 0.51), "a pot moves a hundredth");
        screen.click(centre);
        assert_eq!(host.take(), vec![], "one click turns nothing");
        screen.click(centre);
        assert_eq!(host.take(), whole_write(smooth.as_ptr(), 0.5));
    });
    let switch = IntParam::new("Switch", 2, IntRange::Linear { min: 0, max: 4 });
    with_screen(|ui| draw_dial(ui, &host, &switch), |screen| screen.scroll(centre, -10.0));
    assert_eq!(host.take(), whole_write(switch.as_ptr(), 0.25), "a switch moves one position");
}

#[test]
fn dial_paints_its_scale_and_turns_with_its_value() {
    let host = RecordingHost::default();
    let painted = |value: f32| {
        let parameter = level(value);
        with_screen(|ui| draw_dial(ui, &host, &parameter), |screen| screen.rest())
    };
    let middle = painted(0.5);
    assert_eq!(texts(&middle), ["−20", "0"], "a true minus sign");
    // three ticks: at both ends of the travel and, straight up, in its middle
    let ticks = segments(&middle, ink::TICK);
    assert_eq!(ticks.len(), 3);
    let centre = face().screen_point(DIAL.0, DIAL.1);
    assert!((ticks[1][0] - (centre - Vec2::new(0.0, 32.0))).length() < 1e-3, "{ticks:?}");
    assert_eq!(middle, painted(0.5));
    assert_ne!(middle, painted(0.8));
}

#[test]
fn knob_is_the_plain_dial() {
    // `Face::knob` is kept (WardBeckSystems/WBSps.ca-Site-building-tools#134): the short call for a knob with no wing
    // and no ring, so it must paint and write exactly what `Face::dial` with `Dial::default()` does
    let (host, parameter) = (RecordingHost::default(), level(0.3));
    let centre = face().screen_point(DIAL.0, DIAL.1);
    let draw_knob = |ui: &mut Ui| {
        let geometry = KnobGeometry { along: DIAL.0, across: DIAL.1, size: Size::Large };
        let style = KnobStyle { cap: Cap::Red, scale: &[(0.0, "-20"), (1.0, "0")], ticks: 3 };
        face().knob(ui, &ParamSetter::new(&host), &parameter, geometry, style);
    };
    let as_knob = with_screen(draw_knob, |screen| {
        let painted = screen.rest();
        screen.scroll(centre, 10.0);
        painted
    });
    let knob_calls = host.take();
    let as_dial = with_screen(|ui| draw_dial(ui, &host, &parameter), |screen| {
        let painted = screen.rest();
        screen.scroll(centre, 10.0);
        painted
    });
    assert_eq!(as_knob, as_dial);
    assert_eq!(knob_calls, host.take());
    assert_eq!(knob_calls, whole_write(parameter.as_ptr(), 0.31));
}

#[test]
fn keys_and_lever_write_what_they_switch() {
    let host = RecordingHost::default();
    let (first, second, fast) = (BoolParam::new("First", true), BoolParam::new("Second", false), BoolParam::new("Fast", false));
    let draw = |ui: &mut Ui| {
        let setter = ParamSetter::new(&host);
        face().push_radio(ui, &setter, &[&first, &second], &KEYS, 80.0, Size::Small, Button::White);
        face().lever(ui, &setter, &fast, LEVER.0, LEVER.1);
    };
    with_screen(draw, |screen| {
        screen.click(face().screen_point(KEYS[1], 80.0));
        let expected = [whole_write(second.as_ptr(), 1.0), whole_write(first.as_ptr(), 0.0)].concat();
        assert_eq!(host.take(), expected, "the one pressed goes in, the other comes out");
        // the one that is in is put out by its own click, then in again: one of the set is always in
        screen.click(face().screen_point(KEYS[0], 80.0));
        assert_eq!(host.take(), [whole_write(first.as_ptr(), 0.0), whole_write(first.as_ptr(), 1.0)].concat());
        screen.click(face().screen_point(LEVER.0, LEVER.1));
        assert_eq!(host.take(), whole_write(fast.as_ptr(), 1.0));
    });
}

#[test]
fn lamp_and_meter_paint_their_state() {
    let painted = |lit: bool, reading: f32| -> Vec<Shape> {
        with_screen(
            |ui| {
                face().led(ui.painter(), 380.0, 20.0, Led::Green, lit);
                face().edgewise_vu(ui.painter(), 100.0, 300.0, 40.0, 60.0, reading);
            },
            |screen| screen.rest(),
        )
    };
    // the glow round a lit lamp is six more circles
    let circles = |shapes: &[Shape]| shapes.iter().filter(|shape| matches!(shape, Shape::Circle(_))).count();
    assert_eq!(circles(&painted(true, 0.0)), circles(&painted(false, 0.0)) + 6);
    let needle_down = |reading: f32| {
        let needles = segments(&painted(false, reading), Color32::from_rgb(0xd4, 0x24, 0x0e));
        assert_eq!(needles.len(), 1);
        needles[0][0].y
    };
    assert!(needle_down(-20.0) > needle_down(0.0) && needle_down(0.0) > needle_down(3.0));
    assert_eq!(needle_down(3.0), needle_down(12.0), "it stops at the end of its scale");
}

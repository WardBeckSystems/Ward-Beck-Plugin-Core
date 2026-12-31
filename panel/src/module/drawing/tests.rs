// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Tests of the drawn face without a window: what it paints, and what its knobs and keys write to the host
//! (WardBeckSystems/WBSps.ca-Site-building-tools#134).

use super::*;
use crate::egui::Shape;
use crate::module::Bind;
use crate::test_screen::{segments, shapes_near, texts, values_set, whole_write, RecordingHost, Screen};
use nih_plug::prelude::{BoolParam, FloatParam, FloatRange, Param};

/// One part of every kind, far enough apart that a part's shapes can be told from its neighbours'.
const FACE: &str = r#"{"id":"M0","model":"M0","label":"COMPRESSOR / LIMITER","panel":{"w":40,"top":100,"bottom":0,"items":[
    {"kind":"knob","key":"level","label":"LEVEL","at":[8,85],"d":8,"min":0,"max":10},
    {"kind":"knob","key":"steps","label":"STEPS","at":[30,85],"d":8,"min":0,"max":10,"step":1},
    {"kind":"knob","key":"missing","label":"MISSING","at":[8,65],"d":8,"min":0,"max":10},
    {"kind":"push","key":"insert","label":"INSERT","at":[8,45],"d":6,"colour":"white"},
    {"kind":"push","key":"mode","label":"FIRST","at":[20,45],"d":6,"colour":"red","value":0},
    {"kind":"push","key":"mode","label":"SECOND","at":[32,45],"d":6,"colour":"red","value":1},
    {"kind":"push","key":"own","label":"OWN","at":[8,30],"d":6,"colour":"black"},
    {"kind":"led","label":"LAMP","at":[20,30],"colour":"green","meter":"gate"},
    {"kind":"led","label":"IN","at":[32,30],"colour":"red","when":["insert"]},
    {"kind":"wire","from":[8,20],"to":[32,20]},
    {"kind":"text","at":[20,10],"s":"HF"},
    {"kind":"text","at":[34,10],"s":"EQ","down":true}]}}"#;

/// The plug-in behind the face.
struct Plugin {
    level: FloatParam,
    steps: FloatParam,
    insert: BoolParam,
    first: BoolParam,
    second: BoolParam,
    gate: f32,
}

impl Plugin {
    fn new(level: f32, insert: bool, gate: f32) -> Self {
        let range = FloatRange::Linear { min: 0.0, max: 10.0 };
        Plugin {
            level: FloatParam::new("Level", level, range),
            steps: FloatParam::new("Steps", 5.0, range),
            insert: BoolParam::new("Insert", insert),
            first: BoolParam::new("First", true),
            second: BoolParam::new("Second", false),
            gate,
        }
    }
}

impl Wiring for Plugin {
    fn bind(&self, key: &str) -> Option<Bind> {
        match key {
            "level" => Some(Bind::parameter(&self.level)),
            "steps" => Some(Bind::parameter(&self.steps)),
            "insert" => Some(Bind::parameter(&self.insert)),
            "mode" => Some(Bind::radio(&[&self.first, &self.second])),
            "own" => Some(Bind::Local(0.0)),
            _ => None,
        }
    }
    fn meter(&self, _name: &str) -> f32 {
        self.gate
    }
}

/// Where a point of the panel, in millimetres, is on a screen of one pixel per unit.
fn on_screen(across: f32, up: f32) -> Pos2 {
    let rack = Rack::new(FACE);
    let geometry = ModuleGeometry { origin: Pos2::ZERO, pixels_per_unit: 1.0 };
    PanelMillimetres::new(geometry, &rack.faces[0].panel, 1.0).at([across, up])
}

/// Runs `steps` on a screen that shows the face of `plugin`.
fn with_screen<Answer>(plugin: &Plugin, host: &RecordingHost, steps: impl FnOnce(&mut Screen<&mut dyn FnMut(&mut Ui)>) -> Answer) -> Answer {
    let rack = Rack::new(FACE);
    let mut draw = |ui: &mut Ui| rack.show(ui, &ParamSetter::new(host), plugin);
    let mut screen = Screen::new(Vec2::new(MODULE_WIDTH, MODULE_HEIGHT + RAIL), &mut draw as &mut dyn FnMut(&mut Ui));
    steps(&mut screen)
}

fn painted(plugin: &Plugin) -> Vec<Shape> {
    let host = RecordingHost::default();
    let shapes = with_screen(plugin, &host, |screen| screen.rest());
    assert_eq!(host.take(), vec![], "drawing alone writes nothing");
    shapes
}

#[test]
fn face_paints_its_lettering_and_wire() {
    let shapes = painted(&Plugin::new(5.0, false, 0.0));
    let written = texts(&shapes);
    for expected in ["WBS", "M0", "COMPRESSOR", "LIMITER", "HF", "E", "Q"] {
        assert!(written.iter().any(|text| text == expected), "{expected} is missing from {written:?}");
    }
    let wires = segments(&shapes, colour_of(INK));
    let (start, end) = (on_screen(8.0, 20.0), on_screen(32.0, 20.0));
    // within half a pixel: egui puts a line on the pixels
    let is_the_wire = |[from, to]: &[Pos2; 2]| from.distance(start) < 0.5 && to.distance(end) < 0.5;
    assert_eq!(wires.iter().filter(|wire| is_the_wire(wire)).count(), 1, "{wires:?}");
}

#[test]
fn everything_painted_stays_on_the_module() {
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(MODULE_WIDTH, MODULE_HEIGHT + RAIL)).expand(1.0);
    for shape in painted(&Plugin::new(5.0, true, 1.0)) {
        let bounds = shape.visual_bounding_rect();
        assert!(!bounds.is_positive() || screen.contains_rect(bounds), "{bounds:?}");
    }
}

#[test]
fn only_the_part_that_changed_looks_different() {
    let resting = painted(&Plugin::new(5.0, false, 0.0));
    assert_eq!(resting, painted(&Plugin::new(5.0, false, 0.0)), "the same settings paint the same face");
    let looks_the_same = |shapes: &[Shape], (across, up): (f32, f32)| {
        let place = on_screen(across, up);
        let before = shapes_near(&resting, place, 22.0);
        assert!(!before.is_empty(), "nothing painted at {place:?}");
        before == shapes_near(shapes, place, 22.0)
    };
    let (level, insert, gate_lamp, insert_lamp) = ((8.0, 85.0), (8.0, 45.0), (20.0, 30.0), (32.0, 30.0));

    let turned = painted(&Plugin::new(8.0, false, 0.0));
    assert!(!looks_the_same(&turned, level) && looks_the_same(&turned, insert) && looks_the_same(&turned, gate_lamp));
    let gate_open = painted(&Plugin::new(5.0, false, 1.0));
    assert!(!looks_the_same(&gate_open, gate_lamp) && looks_the_same(&gate_open, insert_lamp) && looks_the_same(&gate_open, level));
    let inserted = painted(&Plugin::new(5.0, true, 0.0));
    assert!(!looks_the_same(&inserted, insert) && !looks_the_same(&inserted, insert_lamp) && looks_the_same(&inserted, gate_lamp));
}

#[test]
fn dragged_knob_writes_its_travel() {
    let plugin = Plugin::new(5.0, false, 0.0);
    let host = RecordingHost::default();
    let knob = on_screen(8.0, 85.0);
    with_screen(&plugin, &host, |screen| {
        screen.press(knob);
        assert_eq!(host.take(), vec![], "a press alone turns nothing");
        // 50 pixels up at 0.004 a pixel: a fifth of the travel; then 25 back down
        screen.move_to(knob - Vec2::new(0.0, 50.0));
        screen.move_to(knob - Vec2::new(0.0, 25.0));
        screen.release(knob - Vec2::new(0.0, 25.0));
    });
    let calls = host.take();
    let values = values_set(&calls);
    assert_eq!(values.len(), 2, "{calls:?}");
    assert!((values[0] - 0.7).abs() < 1e-4 && (values[1] - 0.6).abs() < 1e-4, "{values:?}");
    let expected: Vec<_> = values.iter().flat_map(|value| whole_write(plugin.level.as_ptr(), *value)).collect();
    assert_eq!(calls, expected, "each write is begun and ended, on this parameter alone");
}

#[test]
fn shift_drags_finely() {
    let plugin = Plugin::new(5.0, false, 0.0);
    let host = RecordingHost::default();
    let knob = on_screen(8.0, 85.0);
    with_screen(&plugin, &host, |screen| {
        screen.modifiers = egui::Modifiers::SHIFT;
        screen.press(knob);
        screen.move_to(knob - Vec2::new(0.0, 50.0));
        screen.release(knob - Vec2::new(0.0, 50.0));
    });
    let values = values_set(&host.take());
    assert!(values.len() == 1 && (values[0] - 0.54).abs() < 1e-4, "{values:?}");
}

#[test]
fn scroll_moves_one_step_and_double_click_restores() {
    let plugin = Plugin::new(5.0, false, 0.0);
    let host = RecordingHost::default();
    let (level, steps) = (on_screen(8.0, 85.0), on_screen(30.0, 85.0));
    with_screen(&plugin, &host, |screen| {
        screen.scroll(steps, 10.0);
        assert_eq!(host.take(), whole_write(plugin.steps.as_ptr(), 0.6), "a stepped knob moves one step");
        screen.scroll(steps, -10.0);
        assert_eq!(host.take(), whole_write(plugin.steps.as_ptr(), 0.4));
        screen.scroll(level, 10.0);
        assert_eq!(host.take(), whole_write(plugin.level.as_ptr(), 0.51), "a smooth knob moves a hundredth");
        screen.click(level);
        assert_eq!(host.take(), vec![], "one click turns nothing");
        screen.click(level);
        assert_eq!(host.take(), whole_write(plugin.level.as_ptr(), 0.5), "the second restores the default");
    });
}

#[test]
fn keys_write_what_they_switch() {
    let plugin = Plugin::new(5.0, false, 0.0);
    let host = RecordingHost::default();
    with_screen(&plugin, &host, |screen| {
        screen.click(on_screen(8.0, 45.0));
        assert_eq!(host.take(), whole_write(plugin.insert.as_ptr(), 1.0));
        screen.click(on_screen(32.0, 45.0));
        let expected = [whole_write(plugin.first.as_ptr(), 0.0), whole_write(plugin.second.as_ptr(), 1.0)].concat();
        assert_eq!(host.take(), expected, "the second of an interlocked pair lets the first out");
    });
    let inserted = Plugin::new(5.0, true, 0.0);
    with_screen(&inserted, &host, |screen| screen.click(on_screen(8.0, 45.0)));
    assert_eq!(host.take(), whole_write(inserted.insert.as_ptr(), 0.0), "a key that is in comes out");
}

#[test]
fn panels_own_key_stays_in_the_panel() {
    let plugin = Plugin::new(5.0, false, 0.0);
    let host = RecordingHost::default();
    let key = on_screen(8.0, 30.0);
    with_screen(&plugin, &host, |screen| {
        let before = screen.rest();
        screen.click(key);
        let pressed = screen.rest();
        assert_ne!(shapes_near(&before, key, 22.0), shapes_near(&pressed, key, 22.0));
        screen.click(key);
        assert_eq!(before, screen.rest(), "a second click lets it out again");
    });
    assert_eq!(host.take(), vec![], "the host never hears of it");
}

#[test]
fn part_the_plugin_lacks_does_nothing() {
    let plugin = Plugin::new(5.0, false, 0.0);
    let host = RecordingHost::default();
    let knob = on_screen(8.0, 65.0);
    with_screen(&plugin, &host, |screen| {
        let before = screen.rest();
        assert!(!shapes_near(&before, knob, 22.0).is_empty(), "it is drawn");
        screen.press(knob);
        screen.move_to(knob - Vec2::new(0.0, 50.0));
        screen.release(knob - Vec2::new(0.0, 50.0));
        screen.scroll(knob, 10.0);
        assert_eq!(before, screen.rest(), "and stays at rest");
    });
    assert_eq!(host.take(), vec![]);
}

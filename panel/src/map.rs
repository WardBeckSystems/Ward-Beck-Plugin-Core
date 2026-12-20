// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The panel map: where every control of a face sits on screen, for the manuals' callouts
//! (tools/plugin_manuals.py in the WBSps.ca checkout).
//!
//! Opt-in. With `WBS_PANEL_MAP=<file.json>` in the environment, every `Face` call of one settled frame (the
//! `FRAME`th) is noted: its kind (panel, knob, push, lever, led, text, vu), its parameter name or legend, the
//! value shown, and its rectangle in egui points (the editor window's own coordinates). The next frame writes
//! them to the file as JSON (JavaScript Object Notation) once and recording stops. Unset, each call costs one load of a `OnceLock` and a
//! branch; nothing is drawn differently either way.

use crate::egui::{Context, Rect};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// The frame recorded: a few in, so the window has its size and fonts.
const FRAME: u64 = 5;

struct Map {
    path: PathBuf,
    entries: Vec<String>,
    pass: u64,
    pixels_per_point: f32,
    done: bool,
}

static MAP: OnceLock<Option<Mutex<Map>>> = OnceLock::new();

fn map() -> Option<&'static Mutex<Map>> {
    MAP.get_or_init(|| {
        std::env::var_os("WBS_PANEL_MAP").map(|variable| Mutex::new(Map { path: variable.into(), entries: Vec::new(), pass: 0, pixels_per_point: 1.0, done: false }))
    })
    .as_ref()
}

/// True when a map is being made (the callers skip building their strings otherwise).
#[inline]
pub(crate) fn on() -> bool {
    map().is_some()
}

/// Notes one drawn thing of the current frame.
pub(crate) fn note(context: &Context, kind: &str, name: &str, value: &str, rectangle: Rect) {
    let Some(map_state) = map() else { return };
    let Ok(mut map_state) = map_state.lock() else { return };
    if let Some(body) = map_state.step(context.cumulative_pass_nr(), context.pixels_per_point(), kind, name, value, rectangle) {
        let _ = std::fs::write(&map_state.path, body);
    }
}

impl Map {
    /// One note in pass `pass`: kept when it is the recorded frame; the first note after it returns the JSON to
    /// write (once).
    fn step(&mut self, pass: u64, pixels_per_point: f32, kind: &str, name: &str, value: &str, rectangle: Rect) -> Option<String> {
        if self.done {
            return None;
        }
        if pass > FRAME && !self.entries.is_empty() {
            self.done = true;
            return Some(format!(
                "{{\n  \"frame\": {},\n  \"pixels_per_point\": {},\n  \"items\": [\n    {}\n  ]\n}}\n",
                self.pass,
                self.pixels_per_point,
                self.entries.join(",\n    ")
            ));
        }
        if pass == FRAME {
            self.pass = pass;
            self.pixels_per_point = pixels_per_point;
            self.entries.push(format!(
                "{{\"kind\": {}, \"name\": {}, \"value\": {}, \"x\": {:.1}, \"y\": {:.1}, \"w\": {:.1}, \"h\": {:.1}}}",
                json(kind),
                json(name),
                json(value),
                rectangle.left(),
                rectangle.top(),
                rectangle.width(),
                rectangle.height()
            ));
        }
        None
    }
}

/// A JSON string literal.
pub(crate) fn json(text: &str) -> String {
    let mut literal = String::with_capacity(text.len() + 2);
    literal.push('"');
    for character in text.chars() {
        match character {
            '"' => literal.push_str("\\\""),
            '\\' => literal.push_str("\\\\"),
            '\n' => literal.push_str("\\n"),
            character if (character as u32) < 0x20 => literal.push_str(&format!("\\u{:04x}", character as u32)),
            character => literal.push(character),
        }
    }
    literal.push('"');
    literal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escapes() {
        assert_eq!(json("COMP \"THLD\"\\\n"), "\"COMP \\\"THLD\\\"\\\\\\n\"");
        assert_eq!(json("−20 dB"), "\"−20 dB\"");
    }

    #[test]
    fn off_without_the_variable() {
        // the test runner does not set WBS_PANEL_MAP: the map stays off and notes nothing
        if std::env::var_os("WBS_PANEL_MAP").is_none() {
            assert!(!on());
            note(&Context::default(), "knob", "x", "1", Rect::ZERO);
        }
    }

    #[test]
    fn writes_one_frame_once() {
        let mut map_state = Map { path: PathBuf::new(), entries: Vec::new(), pass: 0, pixels_per_point: 1.0, done: false };
        let rectangle = Rect::from_min_size(crate::egui::pos2(10.0, 20.0), crate::egui::vec2(30.0, 40.0));
        for pass in 0..FRAME {
            assert!(map_state.step(pass, 1.0, "knob", "SENS", "0 dB", rectangle).is_none());
        }
        assert!(map_state.step(FRAME, 2.0, "knob", "SENS", "0 dB", rectangle).is_none());
        assert!(map_state.step(FRAME, 2.0, "led", "LIMIT 6", "off", rectangle).is_none());
        let body = map_state.step(FRAME + 1, 2.0, "knob", "SENS", "0 dB", rectangle).expect("written after the frame");
        assert!(body.contains("\"pixels_per_point\": 2"));
        assert!(body.contains("{\"kind\": \"knob\", \"name\": \"SENS\", \"value\": \"0 dB\", \"x\": 10.0, \"y\": 20.0, \"w\": 30.0, \"h\": 40.0}"));
        assert!(body.contains("\"LIMIT 6\""));
        assert!(map_state.step(FRAME + 2, 2.0, "knob", "SENS", "0 dB", rectangle).is_none(), "only once");
    }
}

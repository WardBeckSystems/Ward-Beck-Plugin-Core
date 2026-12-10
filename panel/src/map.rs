// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The panel map: where every control of a face sits on screen, for the manuals' callouts
//! (tools/plugin_manuals.py in the WBSps.ca checkout).
//!
//! Opt-in. With `WBS_PANEL_MAP=<file.json>` in the environment, every `Face` call of one settled frame (the
//! `FRAME`th) is noted: its kind (panel, knob, push, lever, led, text, vu), its parameter name or legend, the
//! value shown, and its rectangle in egui points (the editor window's own coordinates). The next frame writes
//! them to the file as JSON once and recording stops. Unset, each call costs one load of a `OnceLock` and a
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
    ppp: f32,
    done: bool,
}

static MAP: OnceLock<Option<Mutex<Map>>> = OnceLock::new();

fn map() -> Option<&'static Mutex<Map>> {
    MAP.get_or_init(|| {
        std::env::var_os("WBS_PANEL_MAP").map(|p| Mutex::new(Map { path: p.into(), entries: Vec::new(), pass: 0, ppp: 1.0, done: false }))
    })
    .as_ref()
}

/// True when a map is being made (the callers skip building their strings otherwise).
#[inline]
pub(crate) fn on() -> bool {
    map().is_some()
}

/// Notes one drawn thing of the current frame.
pub(crate) fn note(ctx: &Context, kind: &str, name: &str, value: &str, r: Rect) {
    let Some(m) = map() else { return };
    let Ok(mut m) = m.lock() else { return };
    if let Some(body) = m.step(ctx.cumulative_pass_nr(), ctx.pixels_per_point(), kind, name, value, r) {
        let _ = std::fs::write(&m.path, body);
    }
}

impl Map {
    /// One note in pass `pass`: kept when it is the recorded frame; the first note after it returns the JSON to
    /// write (once).
    fn step(&mut self, pass: u64, ppp: f32, kind: &str, name: &str, value: &str, r: Rect) -> Option<String> {
        if self.done {
            return None;
        }
        if pass > FRAME && !self.entries.is_empty() {
            self.done = true;
            return Some(format!(
                "{{\n  \"frame\": {},\n  \"pixels_per_point\": {},\n  \"items\": [\n    {}\n  ]\n}}\n",
                self.pass,
                self.ppp,
                self.entries.join(",\n    ")
            ));
        }
        if pass == FRAME {
            self.pass = pass;
            self.ppp = ppp;
            self.entries.push(format!(
                "{{\"kind\": {}, \"name\": {}, \"value\": {}, \"x\": {:.1}, \"y\": {:.1}, \"w\": {:.1}, \"h\": {:.1}}}",
                json(kind),
                json(name),
                json(value),
                r.left(),
                r.top(),
                r.width(),
                r.height()
            ));
        }
        None
    }
}

/// A JSON string literal.
pub(crate) fn json(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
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
        let mut m = Map { path: PathBuf::new(), entries: Vec::new(), pass: 0, ppp: 1.0, done: false };
        let r = Rect::from_min_size(crate::egui::pos2(10.0, 20.0), crate::egui::vec2(30.0, 40.0));
        for pass in 0..FRAME {
            assert!(m.step(pass, 1.0, "knob", "SENS", "0 dB", r).is_none());
        }
        assert!(m.step(FRAME, 2.0, "knob", "SENS", "0 dB", r).is_none());
        assert!(m.step(FRAME, 2.0, "led", "LIMIT 6", "off", r).is_none());
        let body = m.step(FRAME + 1, 2.0, "knob", "SENS", "0 dB", r).expect("written after the frame");
        assert!(body.contains("\"pixels_per_point\": 2"));
        assert!(body.contains("{\"kind\": \"knob\", \"name\": \"SENS\", \"value\": \"0 dB\", \"x\": 10.0, \"y\": 20.0, \"w\": 30.0, \"h\": 40.0}"));
        assert!(body.contains("\"LIMIT 6\""));
        assert!(m.step(FRAME + 2, 2.0, "knob", "SENS", "0 dB", r).is_none(), "only once");
    }
}

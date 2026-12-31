// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M423K (its id: DLY-1K), a delay (user, 2026-12-09: "I would like a DLY-1k this is a delay this is dialable from 1-1000
//! milliseconds"): every channel later by MILLISECONDS (1 … 1000 milliseconds, to the sample: round(milliseconds · rate / 1000)), nothing else; the
//! time a stream needs to line up with another (a picture, a far speaker, a slower path). IN out: straight through.
//! A change of MILLISECONDS jumps (no pitch glide): the buffer is read from the new place at once.

use super::{flag_setting, number_setting, InsertProcessor};
use serde_json::{json, Map, Value};

const MAXIMUM_MILLISECONDS: f32 = 1000.0;

/// The M423K Delay: every channel later by the same time, 1 … 1000 milliseconds, to the sample.
pub struct Delay {
    insert: bool,
    milliseconds: f32,
    rate: u32,
    lines: Vec<Vec<f32>>,
    write_position: usize,
}

impl Delay {
    /// Makes a delay of 100 milliseconds, IN lit.
    pub fn new() -> Delay {
        Delay { insert: true, milliseconds: 100.0, rate: 0, lines: Vec::new(), write_position: 0 }
    }
}

impl InsertProcessor for Delay {
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        if sample_rate == 0 { return; }
        let line_length = (MAXIMUM_MILLISECONDS * sample_rate as f32 / 1000.0) as usize + 1;
        if sample_rate != self.rate || self.lines.len() != channels.len() {
            self.rate = sample_rate;
            self.lines = vec![vec![0.0; line_length]; channels.len()];
            self.write_position = 0;
        }
        if !self.insert { return; }
        let delay_samples = ((self.milliseconds * sample_rate as f32 / 1000.0).round() as usize).clamp(1, line_length - 1);
        let frames = channels.first().map_or(0, |channel| channel.len());
        let start = self.write_position;
        for (channel, line) in channels.iter_mut().zip(self.lines.iter_mut()) {
            let mut write_position = start;
            for sample in channel.iter_mut() {
                line[write_position] = *sample;
                *sample = line[(write_position + line_length - delay_samples) % line_length];
                write_position = (write_position + 1) % line_length;
            }
        }
        self.write_position = (start + frames) % line_length;
    }
    fn settings(&self) -> Value {
        json!({"insert": self.insert, "ms": self.milliseconds})
    }
    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        for (key, value) in changes {
            match key.as_str() {
                "insert" => self.insert = flag_setting(key, value)?,
                "ms" => self.milliseconds = number_setting(key, value, 1.0, MAXIMUM_MILLISECONDS)?.round(),
                _ => return Err(format!("M423K has no control '{key}'")),
            }
        }
        Ok(())
    }
    fn meters(&self) -> Value {
        json!({"lamp": self.insert, "samples": (self.milliseconds * self.rate as f32 / 1000.0).round()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn later_by_milliseconds_to_the_sample() {
        let mut delay = Delay::new();
        delay.set(json!({"ms": 10.0}).as_object().unwrap()).unwrap();
        let mut impulse = vec![0f32; 1024];
        impulse[0] = 1.0;
        // in blocks, as a host runs it
        let mut out = Vec::new();
        for block in impulse.chunks(128) {
            let mut processed = block.to_vec();
            delay.process(48000, &mut [&mut processed]);
            out.extend(processed);
        }
        assert_eq!(out.iter().position(|&sample| sample == 1.0), Some(480));
        assert!(delay.set(json!({"ms": 1001.0}).as_object().unwrap()).is_err());
        assert!(delay.set(json!({"ms": 0.0}).as_object().unwrap()).is_err());
    }
}

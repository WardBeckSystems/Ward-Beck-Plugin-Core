// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M423K (its id: DLY-1K), a delay (user, 2026-12-09: "I would like a DLY-1k this is a delay this is dialable from 1-1000
//! miliseconds"): every channel later by MS (1 … 1000 ms, to the sample: round(ms · fs / 1000)), nothing else; the
//! time a stream needs to line up with another (a picture, a far speaker, a slower path). IN out: straight through.
//! A change of MS jumps (no pitch glide): the buffer is read from the new place at once.

use super::{flag_setting, number_setting, Dsp};
use serde_json::{json, Map, Value};

const MAX_MS: f32 = 1000.0;

/// The M423K Delay: every channel later by the same time, 1 … 1000 ms, to the sample.
pub struct Delay {
    insert: bool,
    ms: f32,
    rate: u32,
    bufs: Vec<Vec<f32>>,
    w: usize,
}

impl Delay {
    /// Makes a delay of 100 ms, IN lit.
    pub fn new() -> Delay {
        Delay { insert: true, ms: 100.0, rate: 0, bufs: Vec::new(), w: 0 }
    }
}

impl Dsp for Delay {
    fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
        if sample_rate == 0 { return; }
        let len = (MAX_MS * sample_rate as f32 / 1000.0) as usize + 1;
        if sample_rate != self.rate || self.bufs.len() != chans.len() {
            self.rate = sample_rate;
            self.bufs = vec![vec![0.0; len]; chans.len()];
            self.w = 0;
        }
        if !self.insert { return; }
        let d = ((self.ms * sample_rate as f32 / 1000.0).round() as usize).clamp(1, len - 1);
        let frames = chans.first().map_or(0, |c| c.len());
        let w0 = self.w;
        for (ch, buf) in chans.iter_mut().zip(self.bufs.iter_mut()) {
            let mut w = w0;
            for s in ch.iter_mut() {
                buf[w] = *s;
                *s = buf[(w + len - d) % len];
                w = (w + 1) % len;
            }
        }
        self.w = (w0 + frames) % len;
    }
    fn settings(&self) -> Value {
        json!({"insert": self.insert, "ms": self.ms})
    }
    fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
        for (k, v) in c {
            match k.as_str() {
                "insert" => self.insert = flag_setting(k, v)?,
                "ms" => self.ms = number_setting(k, v, 1.0, MAX_MS)?.round(),
                _ => return Err(format!("M423K has no control '{k}'")),
            }
        }
        Ok(())
    }
    fn meters(&self) -> Value {
        json!({"lamp": self.insert, "samples": (self.ms * self.rate as f32 / 1000.0).round()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn later_by_ms_to_the_sample() {
        let mut d = Delay::new();
        d.set(json!({"ms": 10.0}).as_object().unwrap()).unwrap();
        let mut a = vec![0f32; 1024];
        a[0] = 1.0;
        // in blocks, as a host runs it
        let mut out = Vec::new();
        for blk in a.chunks(128) {
            let mut b = blk.to_vec();
            d.process(48000, &mut [&mut b]);
            out.extend(b);
        }
        assert_eq!(out.iter().position(|&x| x == 1.0), Some(480));
        assert!(d.set(json!({"ms": 1001.0}).as_object().unwrap()).is_err());
        assert!(d.set(json!({"ms": 0.0}).as_object().unwrap()).is_err());
    }
}

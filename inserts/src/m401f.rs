// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M401F, a feedback suppressor (the M401 Noise Suppressor family; DSP Modules Audit 2026-12-13, 2026|59, item 1.5,
//! XTM.WBSps.ca#120; user, 2026-12-13: "use WBS catalogue model numbers"). A venue PA, a press room, a studio
//! audience, a talkback loudspeaker or a presenter's wedge rings: the M401F finds each howl and drops a narrow notch
//! on it.
//!
//! Detection: what leaves the module (its channels mixed) in 4096-point frames, every 2048 samples, through the
//! shared FFT (m466s.rs `Fft`). A spectral peak that stands SENS (6 … 24 dB, 12) over its neighbours (4 … 16 bins
//! either side), above −70 dBFS, is followed frame to frame; one that GROWS (0.5 dB or more each frame, three frames
//! in a row, four frames in all) is a howl. A steady tone (music) does not grow, and the onset of a tone into a frame
//! grows for at most two frames at this overlap, so neither is notched.
//!
//! Notches: twelve, all channels alike (linked). Eight dynamic, placed as howls are found, each released after 30 s
//! with no howl at it (the oldest gives way when all eight are in use); four static, placed while SETUP is held (sound
//! check) and kept with the settings (`fixed`). Each is a peaking biquad (RBJ, direct form I, as the M466S hum
//! notches) DEPTH (6 … 18 dB, 12) down, WIDTH 1/10 … 1/80 octave (1/20). A howl that comes back inside a notch
//! deepens it 3 dB, to 18. CLEAR forgets the dynamic notches (with SETUP held: the static ones too).
//! Not late: the notches are IIR and the detector listens beside the audio. IN out: straight through.

use super::m466s::Fft;
use super::{flag, num, Dsp};
use serde_json::{json, Map, Value};

const N: usize = 4096;
const HOP: usize = 2048;
const BINS: usize = N / 2 + 1;
const NOTCHES: usize = 12;
const DYNAMIC: usize = 8;
const RELEASE_S: f32 = 30.0;
const MAX_DEPTH: f32 = 18.0;
/// a peak under this (dBFS) is not a howl yet
const FLOOR_DB: f32 = -70.0;
/// each frame's rise of a howl, and how many in a row
const RISE_DB: f32 = 0.5;
const RISES: u32 = 3;
const TRACKS: usize = 8;
/// the neighbours of a peak: bins NB0 … NB1 away on either side (past the window's main lobe)
const NB0: usize = 4;
const NB1: usize = 16;

/// A peaking biquad's coefficients (RBJ), normalised.
#[derive(Clone, Copy, Default)]
struct Coef {
    b: [f32; 3],
    a: [f32; 2],
}

impl Coef {
    /// Why: one notch, `depth` dB down at `hz`, `oct` octaves wide (the RBJ peaking form, so the depth is limited).
    fn notch(hz: f32, depth: f32, oct: f32, rate: f32) -> Coef {
        if hz <= 0.0 || hz >= rate * 0.45 {
            return Coef { b: [1.0, 0.0, 0.0], a: [0.0, 0.0] };
        }
        let a = 10f32.powf(-depth / 40.0);
        let w = std::f32::consts::TAU * hz / rate;
        let al = w.sin() * (std::f32::consts::LN_2 / 2.0 * oct * w / w.sin()).sinh();
        let a0 = 1.0 + al / a;
        Coef { b: [(1.0 + al * a) / a0, -2.0 * w.cos() / a0, (1.0 - al * a) / a0], a: [-2.0 * w.cos() / a0, (1.0 - al / a) / a0] }
    }
}

#[derive(Clone, Copy, Default)]
struct Notch {
    on: bool,
    fixed: bool,
    hz: f32,
    depth: f32,
    /// seconds with no howl at it (a dynamic notch goes at RELEASE_S)
    quiet: f32,
    /// when it was placed (analysis frames), for "the oldest gives way"
    born: u64,
    c: Coef,
}

/// A peak followed from frame to frame.
#[derive(Clone, Copy, Default)]
struct Track {
    bin: f32,
    db: f32,
    frames: u32,
    rises: u32,
}

pub struct M401F {
    insert: bool,
    setup: bool,
    depth: f32,
    /// WIDTH as n of 1/n octave
    width: f32,
    sens: f32,
    rate: u32,
    win: Vec<f32>,
    ring: Vec<f32>,
    pos: usize,
    fill: usize,
    re: Vec<f32>,
    im: Vec<f32>,
    db: Vec<f32>,
    fft: Fft,
    notches: [Notch; NOTCHES],
    /// each channel's filter memory, per notch: x1 x2 y1 y2
    mem: Vec<[[f32; 4]; NOTCHES]>,
    tracks: [Track; TRACKS],
    cand: [(f32, f32); TRACKS],
    frame: u64,
    /// seconds since the last howl was caught (the HOWL lamp), and where it was (the screen)
    since: f32,
    last_hz: f32,
}

impl M401F {
    pub fn new() -> M401F {
        let win = (0..N).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos()).collect();
        M401F {
            insert: true, setup: false, depth: 12.0, width: 20.0, sens: 12.0, rate: 0, win, ring: vec![0.0; N], pos: 0, fill: 0,
            re: vec![0.0; N], im: vec![0.0; N], db: vec![-200.0; BINS], fft: Fft::new(N), notches: [Notch::default(); NOTCHES],
            mem: Vec::new(), tracks: [Track::default(); TRACKS], cand: [(0.0, 0.0); TRACKS], frame: 0, since: 1e9, last_hz: 0.0,
        }
    }

    /// Why: a change of WIDTH or rate re-shapes every notch.
    fn recoef(&mut self) {
        let (oct, rate) = (1.0 / self.width, self.rate.max(1) as f32);
        for n in self.notches.iter_mut().filter(|n| n.on) {
            n.c = Coef::notch(n.hz, n.depth, oct, rate);
        }
    }

    /// Why: a howl at `hz` was caught: deepen the notch it is in, or place a new one (static in SETUP while one is free).
    fn catch(&mut self, hz: f32) {
        self.since = 0.0;
        self.last_hz = hz;
        let half = hz * (2f32.powf(0.5 / self.width) - 1.0);
        if let Some(n) = self.notches.iter_mut().filter(|n| n.on && (n.hz - hz).abs() <= half).min_by(|a, b| (a.hz - hz).abs().total_cmp(&(b.hz - hz).abs())) {
            n.quiet = 0.0;
            if n.depth < MAX_DEPTH {
                n.depth = (n.depth + 3.0).min(MAX_DEPTH);
            } else {
                n.hz = 0.5 * (n.hz + hz);
            }
            n.c = Coef::notch(n.hz, n.depth, 1.0 / self.width, self.rate as f32);
            return;
        }
        let range = if self.setup && self.notches[DYNAMIC..].iter().any(|n| !n.on) { DYNAMIC..NOTCHES } else { 0..DYNAMIC };
        let slot = range.clone().find(|&i| !self.notches[i].on).unwrap_or_else(|| range.min_by_key(|&i| self.notches[i].born).unwrap());
        self.notches[slot] = Notch { on: true, fixed: slot >= DYNAMIC, hz, depth: self.depth, quiet: 0.0, born: self.frame, c: Coef::notch(hz, self.depth, 1.0 / self.width, self.rate as f32) };
        for m in self.mem.iter_mut() {
            m[slot] = [0.0; 4];
        }
    }

    /// Why: one frame of what leaves the module: find the peaks, follow them, catch the ones that grow.
    fn analyse(&mut self) {
        self.frame += 1;
        let dt = HOP as f32 / self.rate as f32;
        self.since += dt;
        for n in self.notches[..DYNAMIC].iter_mut().filter(|n| n.on) {
            n.quiet += dt;
            if n.quiet >= RELEASE_S {
                n.on = false;
            }
        }
        for i in 0..N {
            self.re[i] = self.ring[(self.pos + i) % N] * self.win[i];
            self.im[i] = 0.0;
        }
        self.fft.run(&mut self.re, &mut self.im, false);
        // dBFS of a sine: |X| = A · N / 4 under the Hann window
        let norm = 4.0 / N as f32;
        for k in 0..BINS {
            let p = (self.re[k] * self.re[k] + self.im[k] * self.im[k]) * norm * norm;
            self.db[k] = 10.0 * (p + 1e-20).log10();
        }
        // the peaks that stand out, strongest first
        let mut nc = 0;
        let lo = ((60.0 * N as f32 / self.rate as f32) as usize).max(NB1 + 1);
        let hi = ((0.45 * N as f32) as usize).min(BINS - NB1 - 1);
        for k in lo..hi {
            let b = self.db[k];
            if b < FLOOR_DB || b < self.db[k - 1] || b < self.db[k + 1] || b <= self.db[k - 2] || b <= self.db[k + 2] {
                continue;
            }
            let mut s = 0.0;
            for j in NB0..=NB1 {
                s += 10f32.powf(self.db[k - j] / 10.0) + 10f32.powf(self.db[k + j] / 10.0);
            }
            let nb = 10.0 * (s / (2 * (NB1 - NB0 + 1)) as f32 + 1e-20).log10();
            if b - nb < self.sens {
                continue;
            }
            let (a, c) = (self.db[k - 1], self.db[k + 1]);
            let den = a - 2.0 * b + c;
            let p = if den.abs() > 1e-9 { (0.5 * (a - c) / den).clamp(-0.5, 0.5) } else { 0.0 };
            let peak = (k as f32 + p, b - 0.25 * (a - c) * p);
            if nc < TRACKS {
                self.cand[nc] = peak;
                nc += 1;
            } else if let Some(w) = (0..TRACKS).min_by(|&i, &j| self.cand[i].1.total_cmp(&self.cand[j].1)) {
                if self.cand[w].1 < peak.1 {
                    self.cand[w] = peak;
                }
            }
        }
        // follow: each track takes the candidate nearest it (within 1.5 bins), or ends
        let mut used = [false; TRACKS];
        let mut caught = [0f32; TRACKS];
        let mut nh = 0;
        for t in self.tracks.iter_mut().filter(|t| t.frames > 0) {
            let near = (0..nc).filter(|&i| !used[i] && (self.cand[i].0 - t.bin).abs() <= 1.5).min_by(|&i, &j| (self.cand[i].0 - t.bin).abs().total_cmp(&(self.cand[j].0 - t.bin).abs()));
            match near {
                Some(i) => {
                    used[i] = true;
                    let (bin, db) = self.cand[i];
                    t.rises = if db >= t.db + RISE_DB { t.rises + 1 } else { 0 };
                    t.frames += 1;
                    t.bin = bin;
                    t.db = db;
                    if t.rises >= RISES && t.frames > RISES {
                        caught[nh] = bin;
                        nh += 1;
                        *t = Track::default();
                    }
                }
                None => *t = Track::default(),
            }
        }
        for i in (0..nc).filter(|&i| !used[i]) {
            if let Some(t) = self.tracks.iter_mut().find(|t| t.frames == 0) {
                *t = Track { bin: self.cand[i].0, db: self.cand[i].1, frames: 1, rises: 0 };
            }
        }
        for &bin in &caught[..nh] {
            self.catch(bin * self.rate as f32 / N as f32);
        }
    }

    fn size(&mut self, rate: u32, chans: usize) {
        if rate != self.rate {
            self.rate = rate;
            self.recoef();
        }
        if self.mem.len() != chans {
            self.mem = vec![[[0.0; 4]; NOTCHES]; chans];
        }
    }
}

impl Default for M401F {
    fn default() -> Self {
        M401F::new()
    }
}

impl Dsp for M401F {
    fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
        if sample_rate == 0 || chans.is_empty() {
            return;
        }
        if sample_rate != self.rate || self.mem.len() != chans.len() {
            self.size(sample_rate, chans.len());
        }
        if !self.insert {
            return;
        }
        for (ch, mem) in chans.iter_mut().zip(self.mem.iter_mut()) {
            for (n, m) in self.notches.iter().zip(mem.iter_mut()).filter(|(n, _)| n.on) {
                let c = n.c;
                for s in ch.iter_mut() {
                    let y = c.b[0] * *s + c.b[1] * m[0] + c.b[2] * m[1] - c.a[0] * m[2] - c.a[1] * m[3];
                    *m = [*s, m[0], y, m[2]];
                    *s = y;
                }
            }
        }
        let frames = chans[0].len();
        let g = 1.0 / chans.len() as f32;
        for i in 0..frames {
            self.ring[self.pos] = chans.iter().map(|c| c.get(i).copied().unwrap_or(0.0)).sum::<f32>() * g;
            self.pos = (self.pos + 1) % N;
            self.fill += 1;
            if self.fill >= HOP {
                self.fill = 0;
                self.analyse();
            }
        }
    }
    fn settings(&self) -> Value {
        let fixed: Vec<Value> = self.notches[DYNAMIC..].iter().filter(|n| n.on).map(|n| json!([n.hz.round(), n.depth])).collect();
        json!({"insert": self.insert, "setup": self.setup, "depth_db": self.depth, "width": self.width, "sens_db": self.sens, "clear": false, "fixed": fixed})
    }
    fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
        let mut s = (self.insert, self.setup, self.depth, self.width, self.sens);
        let mut clear = false;
        let mut fixed: Option<Vec<(f32, f32)>> = None;
        for (k, v) in c {
            match k.as_str() {
                "insert" => s.0 = flag(k, v)?,
                "setup" => s.1 = flag(k, v)?,
                "depth_db" => s.2 = num(k, v, 6.0, MAX_DEPTH)?,
                "width" => s.3 = num(k, v, 10.0, 80.0)?,
                "sens_db" => s.4 = num(k, v, 6.0, 24.0)?,
                "clear" => clear = flag(k, v)?,
                "fixed" => {
                    let list = v.as_array().ok_or("fixed must be a list of [hz, depth_db]")?;
                    let mut out = Vec::new();
                    for e in list.iter().take(NOTCHES - DYNAMIC) {
                        let hz = e.get(0).and_then(Value::as_f64).ok_or("fixed: [hz, depth_db]")? as f32;
                        let d = e.get(1).and_then(Value::as_f64).unwrap_or(self.depth as f64) as f32;
                        if !(20.0..=20000.0).contains(&hz) {
                            return Err(format!("fixed: {hz} Hz is outside 20 … 20000"));
                        }
                        out.push((hz, d.clamp(6.0, MAX_DEPTH)));
                    }
                    fixed = Some(out);
                }
                _ => return Err(format!("M401F has no control '{k}'")),
            }
        }
        let width_changed = s.3 != self.width;
        (self.insert, self.setup, self.depth, self.width, self.sens) = s;
        if clear {
            let upto = if self.setup { NOTCHES } else { DYNAMIC };
            self.notches[..upto].iter_mut().for_each(|n| n.on = false);
            self.tracks = [Track::default(); TRACKS];
        }
        if let Some(f) = fixed {
            for (i, n) in self.notches[DYNAMIC..].iter_mut().enumerate() {
                *n = match f.get(i) {
                    Some(&(hz, depth)) => Notch { on: true, fixed: true, hz, depth, ..Notch::default() },
                    None => Notch::default(),
                };
            }
            self.recoef();
        }
        if width_changed {
            self.recoef();
        }
        Ok(())
    }
    fn meters(&self) -> Value {
        let mut v = json!({"lamp": self.insert, "setup": self.setup && self.insert, "howl": self.insert && self.since < 1.0, "last_hz": self.last_hz.round(),
                           "count": self.notches.iter().filter(|n| n.on).count(),
                           "notches": self.notches.iter().map(|n| if n.on { json!({"hz": n.hz.round(), "depth_db": n.depth, "fixed": n.fixed}) } else { Value::Null }).collect::<Vec<_>>()});
        for (i, n) in self.notches.iter().enumerate() {
            v[format!("n{}", i + 1)] = json!(self.insert && n.on);
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: u32 = 48000;

    fn noise(seed: &mut u32, a: f32) -> f32 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        a * ((*seed as f32 / u32::MAX as f32) * 2.0 - 1.0)
    }

    /// A band-pass (RBJ, 0 dB at its centre), one sample at a time: the room's resonances in the loop.
    struct Bp {
        b: [f32; 3],
        a: [f32; 2],
        m: [f32; 4],
    }
    impl Bp {
        fn new(hz: f32, q: f32) -> Bp {
            let w = std::f32::consts::TAU * hz / FS as f32;
            let al = w.sin() / (2.0 * q);
            let a0 = 1.0 + al;
            Bp { b: [al / a0, 0.0, -al / a0], a: [-2.0 * w.cos() / a0, (1.0 - al) / a0], m: [0.0; 4] }
        }
        fn run(&mut self, x: f32) -> f32 {
            let y = self.b[0] * x + self.b[1] * self.m[0] + self.b[2] * self.m[1] - self.a[0] * self.m[2] - self.a[1] * self.m[3];
            self.m = [x, self.m[0], y, self.m[2]];
            y
        }
    }

    /// The simulated loop: a talker (noise, −50 dBFS) into the module, its output back to its input after 10 ms through
    /// two room resonances (2500 Hz, and 1200 Hz 2 dB lower), the loop gain rising from −6 dB to +3 dB over unity in
    /// 6 s and held there 6 s more. Gives the output and the module.
    fn feedback_loop(on: bool) -> (Vec<f32>, M401F) {
        let mut m = M401F::new();
        m.set(json!({"insert": on}).as_object().unwrap()).unwrap();
        let (d, blk, n) = (480usize, 64usize, FS as usize * 12);
        let (mut r1, mut r2) = (Bp::new(2500.0, 30.0), Bp::new(1200.0, 30.0));
        let mut y = vec![0f32; n];
        let mut seed = 1234u32;
        let mut i = 0;
        while i < n {
            let mut b = vec![0f32; blk];
            for (j, s) in b.iter_mut().enumerate() {
                let t = (i + j) as f32 / FS as f32;
                let g_db = (-6.0 + 9.0 * t / 6.0).min(3.0);
                let back = if i + j >= d { y[i + j - d] } else { 0.0 };
                let fb = 10f32.powf(g_db / 20.0) * (r1.run(back) + 0.8 * r2.run(back));
                *s = noise(&mut seed, 0.003) + fb;
            }
            m.process(FS, &mut [&mut b]);
            for (j, s) in b.iter().enumerate() {
                // a loudspeaker clips, it does not grow without end
                y[i + j] = s.clamp(-4.0, 4.0);
            }
            i += blk;
        }
        (y, m)
    }

    #[test]
    fn holds_a_loop_at_plus_3_db_under_full_scale_with_3_notches_at_most() {
        let (y, m) = feedback_loop(true);
        let peak = y.iter().fold(0f32, |a, s| a.max(s.abs()));
        let count = m.meters()["count"].as_u64().unwrap();
        assert!(peak < 1.0, "peak {:.2} dBFS, {}", 20.0 * peak.log10(), m.meters());
        assert!((1..=3).contains(&count), "{count} notches: {}", m.meters());
        // on the room's two resonances, within 10 Hz
        let hz: Vec<f64> = m.meters()["notches"].as_array().unwrap().iter().filter_map(|n| n["hz"].as_f64()).collect();
        assert!(hz.iter().any(|h| (h - 2500.0).abs() < 10.0), "{hz:?}");
        // and without it the same loop howls
        let (y, _) = feedback_loop(false);
        assert!(y.iter().any(|s| s.abs() >= 1.0), "the loop must howl without the M401F");
    }

    #[test]
    fn a_sustained_sine_of_music_is_not_notched_in_10_s() {
        let mut m = M401F::new();
        let mut seed = 9u32;
        let mut t = 0usize;
        for _ in 0..(FS as usize * 10 / 256) {
            let mut b: Vec<f32> = (0..256).map(|j| 0.25 * (std::f32::consts::TAU * 1000.0 * (t + j) as f32 / FS as f32).sin() + noise(&mut seed, 0.001)).collect();
            let mut c = b.clone();
            m.process(FS, &mut [&mut b, &mut c]);
            t += 256;
        }
        assert_eq!(m.meters()["count"], json!(0), "{}", m.meters());
    }

    #[test]
    fn static_notches_kept_clear_and_ranges() {
        let mut m = M401F::new();
        m.set(json!({"fixed": [[1000.0, 12.0], [3150.0, 9.0]]}).as_object().unwrap()).unwrap();
        // a 1 kHz tone through the static notch at 1 kHz: 12 dB down, once settled
        let mut b: Vec<f32> = (0..FS as usize).map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / FS as f32).sin()).collect();
        m.process(FS, &mut [&mut b]);
        let rms = (b[FS as usize / 2..].iter().map(|s| s * s).sum::<f32>() / (FS as f32 / 2.0)).sqrt();
        let db = 20.0 * (rms * 2f32.sqrt()).log10();
        assert!((db + 12.0).abs() < 0.5, "{db:.2} dB at the notch");
        assert_eq!(m.settings()["fixed"], json!([[1000.0, 12.0], [3150.0, 9.0]]));
        // CLEAR keeps the static ones unless SETUP is held
        m.set(json!({"clear": true}).as_object().unwrap()).unwrap();
        assert_eq!(m.meters()["count"], json!(2));
        m.set(json!({"setup": true, "clear": true}).as_object().unwrap()).unwrap();
        assert_eq!(m.meters()["count"], json!(0));
        assert!(m.set(json!({"width": 5.0}).as_object().unwrap()).is_err());
        assert!(m.set(json!({"depth_db": 30.0}).as_object().unwrap()).is_err());
    }
}

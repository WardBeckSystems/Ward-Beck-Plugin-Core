// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The M466L's TRUE PEAK mode: a look-ahead limiter on the true peak, and the true peak itself (ITU-R BS.1770-4
//! Annex 2, 4x oversampled). Was the M466P Peak Limiter Module (Peak-Limiter.WBSps.ca, XTM.WBSps.ca#118), retired
//! 2026-12-13|59 and consolidated into the M466L (user, 2026-12-13: "this limiter should be retired and consolidated
//! with the M466L"). The M466L (m466parts.rs) runs this instead of the M466's 50:1 limiter while its TP key is in.
//!
//! The signal, per sample (all channels alike when LINK is in, else each its own):
//!
//! 1. DRIVE (0 … +20 dB) before everything: more level into the same ceiling.
//! 2. The detector: the true peak of each channel (`TruePeak`, 4x oversampled), the largest over the channels; the
//!    gain it needs is CEILING / peak (1 under the ceiling). A true peak found at sample n belongs to the samples
//!    n − 11 … n.
//! 3. RELEASE (10 … 1000 ms): the needed gain falls at once and rises back with this time constant (one pole).
//! 4. The look-ahead: the lowest gain of the last W = L + 11 samples, then its mean over L samples, and the audio
//!    delayed by L + 10 samples. The ramp down is thus L samples long and done before the peak, and the gain on every
//!    sample of a peak's span is at most what that peak needs (the proof is in `process`). L + 10 is LOOK-AHEAD
//!    (0.5 … 5 ms) to the sample: the latency the module reports is the look-ahead.
//! 5. A hard ceiling as the last stage: no sample leaves above CEILING.
//!
//! Why the look-ahead and not the M466's 50 µs attack: a limiter that reacts after the peak lets the peak's first
//! samples and every inter-sample over through; one that has seen the peak coming takes the gain down before it.
//!
//! The true peak's table and steps are the meters' oversampler (XTM#116, `assembly/core/truePeak.ts`), so what the
//! limiter holds down is what the meters read.

use serde_json::{json, Map, Value};
use std::collections::VecDeque;

/// The 48 coefficients: `COEF[p][k]` = phase p, tap k (tap k multiplies the sample k back).
pub const COEF: [[f32; 12]; 4] = [
    [0.0017089843750, 0.0109863281250, -0.0196533203125, 0.0332031250000, -0.0594482421875, 0.1373291015625, 0.9721679687500, -0.1022949218750, 0.0476074218750, -0.0266113281250, 0.0148925781250, -0.0083007812500],
    [-0.0291748046875, 0.0292968750000, -0.0517578125000, 0.0891113281250, -0.1665039062500, 0.4650878906250, 0.7797851562500, -0.2003173828125, 0.1015625000000, -0.0582275390625, 0.0330810546875, -0.0189208984375],
    [-0.0189208984375, 0.0330810546875, -0.0582275390625, 0.1015625000000, -0.2003173828125, 0.7797851562500, 0.4650878906250, -0.1665039062500, 0.0891113281250, -0.0517578125000, 0.0292968750000, -0.0291748046875],
    [-0.0083007812500, 0.0148925781250, -0.0266113281250, 0.0476074218750, -0.1022949218750, 0.9721679687500, 0.1373291015625, -0.0594482421875, 0.0332031250000, -0.0196533203125, 0.0109863281250, 0.0017089843750],
];

/// The span of one true peak, in samples: the samples n − SPAN + 1 … n make the peak found at n.
pub const SPAN: usize = 12;

/// The interpolator of one channel: the last 12 samples, written twice so a window is always contiguous.
#[derive(Clone, Debug, Default)]
pub struct TruePeak {
    h: [f32; 24],
    pos: usize,
}

impl TruePeak {
    /// Pushes one sample and gives its true peak magnitude (linear). Why: the detector and the tests' meter.
    #[inline]
    pub fn step(&mut self, x: f32) -> f32 {
        let p = self.pos;
        self.h[p] = x;
        self.h[p + 12] = x;
        let mut m = x.abs();
        for c in &COEF {
            let mut y = 0f32;
            for (k, ck) in c.iter().enumerate() {
                y += ck * self.h[p + 12 - k];
            }
            m = m.max(y.abs());
        }
        self.pos = if p == 11 { 0 } else { p + 1 };
        m
    }
}

/// The true peak of a whole signal in dBTP (−200 at silence). Why: the tests measure what leaves the limiter.
pub fn dbtp(x: &[f32]) -> f64 {
    let mut tp = TruePeak::default();
    let m = x.iter().fold(0f32, |m, &v| m.max(tp.step(v)));
    if m > 0.0 {
        20.0 * (m as f64).log10()
    } else {
        -200.0
    }
}

/// The ranges of the controls. Why: `set` checks each against them, and the face draws them.
pub const CEILING_DBTP: (f32, f32) = (-12.0, 0.0);
pub const LOOKAHEAD_MS: (f32, f32) = (0.5, 5.0);
pub const RELEASE_MS: (f32, f32) = (10.0, 1000.0);
pub const DRIVE_DB: (f32, f32) = (0.0, 20.0);
/// How fast the gain-reduction meter falls back, dB/s. Why: a face that reads every 100 ms must still see a short peak.
const FALL_DB_S: f32 = 20.0;

/// Why: a flag setting, checked (the insert grammar of Ward-Beck-Plugin-Core).
fn flag(k: &str, v: &Value) -> Result<bool, String> {
    v.as_bool().ok_or_else(|| format!("{k} must be true or false"))
}

/// Why: a number setting, checked against the panel's range.
fn num(k: &str, v: &Value, (lo, hi): (f32, f32)) -> Result<f32, String> {
    let x = v.as_f64().ok_or_else(|| format!("{k} must be a number"))? as f32;
    if !(lo..=hi).contains(&x) {
        return Err(format!("{k} must be {lo} … {hi}"));
    }
    Ok(x)
}

/// dB of a linear value. Why: the meters.
fn db(x: f32) -> f32 {
    if x > 0.0 {
        20.0 * x.log10()
    } else {
        -200.0
    }
}

/// The gain chain of one detector (all channels when linked, else one channel): the release, the window minimum and
/// the ramp (a running mean).
struct Chain {
    env: f32,
    n: u64,
    /// the window minimum: (sample number, gain), the gains rising from front to back
    mins: VecDeque<(u64, f32)>,
    ramp: Vec<f32>,
    pos: usize,
    sum: f64,
}

impl Chain {
    /// A chain at unity gain for a ramp of `l` samples and a window of `w`. Why: a new look-ahead starts clean.
    fn new(l: usize, w: usize) -> Chain {
        Chain { env: 1.0, n: 0, mins: VecDeque::with_capacity(w + 1), ramp: vec![1.0; l], pos: 0, sum: l as f64 }
    }

    /// Takes the gain one sample needs and gives the gain for the sample L + 10 back. No allocation.
    #[inline]
    fn step(&mut self, need: f32, rel: f32, w: usize) -> f32 {
        self.env = need.min(self.env + (1.0 - self.env) * rel);
        while self.mins.back().is_some_and(|b| b.1 >= self.env) {
            self.mins.pop_back();
        }
        self.mins.push_back((self.n, self.env));
        while self.mins.front().is_some_and(|f| f.0 + w as u64 <= self.n) {
            self.mins.pop_front();
        }
        self.n += 1;
        let h = self.mins.front().map_or(1.0, |f| f.1);
        let l = self.ramp.len();
        self.sum += h as f64 - self.ramp[self.pos] as f64;
        self.ramp[self.pos] = h;
        self.pos = if self.pos + 1 == l { 0 } else { self.pos + 1 };
        if self.pos == 0 {
            // the running sum is made again each turn of the ramp, so no rounding piles up
            self.sum = self.ramp.iter().map(|&v| v as f64).sum();
        }
        (self.sum / l as f64) as f32
    }
}

/// The true-peak look-ahead limiter of the M466L (TP in): its controls, the delay line, the detectors and the meters.
pub struct TpLimiter {
    insert: bool,
    drive_db: f32,
    ceiling_dbtp: f32,
    lookahead_ms: f32,
    release_ms: f32,
    link: bool,
    /// what the buffers are made for: rate, channels, look-ahead samples, link
    shape: (u32, usize, usize, bool),
    la: usize,
    delay: Vec<Vec<f32>>,
    w: usize,
    tp: Vec<TruePeak>,
    chains: Vec<Chain>,
    need: Vec<f32>,
    out_tp: Vec<TruePeak>,
    gr_db: f32,
    out_dbtp: f32,
}

impl Default for TpLimiter {
    fn default() -> TpLimiter {
        TpLimiter::new()
    }
}

impl TpLimiter {
    /// In, CEILING −1 dBTP (the usual delivery rule), LOOK-AHEAD 1.5 ms, RELEASE 100 ms, DRIVE 0, LINK in.
    pub fn new() -> TpLimiter {
        TpLimiter {
            insert: true,
            drive_db: 0.0,
            ceiling_dbtp: -1.0,
            lookahead_ms: 1.5,
            release_ms: 100.0,
            link: true,
            shape: (0, 0, 0, true),
            la: 0,
            delay: Vec::new(),
            w: 0,
            tp: Vec::new(),
            chains: Vec::new(),
            need: Vec::new(),
            out_tp: Vec::new(),
            gr_db: 0.0,
            out_dbtp: -200.0,
        }
    }

    /// The look-ahead in samples at `rate`: LOOK-AHEAD to the sample, at least one true peak's span. Why: the latency.
    pub fn lookahead_samples(&self, rate: u32) -> usize {
        ((self.lookahead_ms as f64 * rate as f64 / 1000.0).round() as usize).max(SPAN)
    }

    /// Makes the buffers again when the rate, the channel count, the look-ahead or LINK changed. Why: `process` must
    /// not allocate in the steady state; a change of these is rare (a new source, a turn of LOOK-AHEAD).
    fn shape(&mut self, rate: u32, chans: usize) {
        let la = self.lookahead_samples(rate);
        let want = (rate, chans, la, self.link);
        if want == self.shape {
            return;
        }
        self.shape = want;
        self.la = la;
        let l = la - (SPAN - 2);
        let groups = if self.link { 1 } else { chans };
        self.delay = vec![vec![0.0; la + 1]; chans];
        self.w = 0;
        self.tp = vec![TruePeak::default(); chans];
        self.out_tp = vec![TruePeak::default(); chans];
        self.chains = (0..groups).map(|_| Chain::new(l, l + SPAN - 1)).collect();
        self.need = vec![1.0; groups];
    }

    /// Limits `chans` in place (planar). No allocation in the steady state.
    ///
    /// Why the gain is low enough: a peak found at sample k needs gain g on the samples k − 11 … k. The sample m leaves
    /// L + 10 samples later with the mean of the window minima h[m + 11 … m + L + 10]; each of those is the lowest
    /// gain of the W = L + 11 samples up to it, which include k for every m in k − 11 … k. So every term is ≤ g, and
    /// so is the mean.
    pub fn process(&mut self, sample_rate: u32, chans: &mut [&mut [f32]]) {
        if sample_rate == 0 || chans.is_empty() {
            return;
        }
        let frames = chans.iter().map(|c| c.len()).min().unwrap_or(0);
        let dt = frames as f32 / sample_rate as f32;
        if !self.insert {
            self.gr_db = (self.gr_db - FALL_DB_S * dt).max(0.0);
            return;
        }
        self.shape(sample_rate, chans.len());
        let (la, dlen) = (self.la, self.la + 1);
        let wmin = la - (SPAN - 2) + SPAN - 1;
        let drive = 10f32.powf(self.drive_db / 20.0);
        let ceil = 10f32.powf(self.ceiling_dbtp / 20.0);
        let rel = 1.0 - (-1.0 / (self.release_ms * 0.001 * sample_rate as f32)).exp();
        let mut low = 1f32;
        let mut out_pk = 0f32;
        for i in 0..frames {
            // the detector: each channel's true peak, after DRIVE; the gain needed, per chain
            self.need.iter_mut().for_each(|g| *g = 1.0);
            for (c, ch) in chans.iter().enumerate() {
                let x = ch[i] * drive;
                self.delay[c][self.w] = x;
                let p = self.tp[c].step(x);
                let g = if p > ceil { ceil / p } else { 1.0 };
                let k = if self.link { 0 } else { c };
                self.need[k] = self.need[k].min(g);
            }
            let r = (self.w + dlen - la) % dlen;
            if self.link {
                let g = self.chains[0].step(self.need[0], rel, wmin);
                low = low.min(g);
                for (c, ch) in chains_mut(chans) {
                    let y = (self.delay[c][r] * g).clamp(-ceil, ceil);
                    ch[i] = y;
                    out_pk = out_pk.max(self.out_tp[c].step(y));
                }
            } else {
                for (c, ch) in chains_mut(chans) {
                    let g = self.chains[c].step(self.need[c], rel, wmin);
                    low = low.min(g);
                    let y = (self.delay[c][r] * g).clamp(-ceil, ceil);
                    ch[i] = y;
                    out_pk = out_pk.max(self.out_tp[c].step(y));
                }
            }
            self.w = if self.w + 1 == dlen { 0 } else { self.w + 1 };
        }
        let gr = -db(low).min(0.0);
        self.gr_db = gr.max(self.gr_db - FALL_DB_S * dt).max(0.0);
        self.out_dbtp = db(out_pk).max(self.out_dbtp - FALL_DB_S * dt);
    }

    /// The controls as JSON. Why: the face and the API read them.
    pub fn settings(&self) -> Value {
        json!({"insert": self.insert, "drive_db": self.drive_db, "ceiling_dbtp": self.ceiling_dbtp, "lookahead_ms": self.lookahead_ms, "release_ms": self.release_ms, "link": self.link})
    }

    /// Changes the controls named in `c`, each checked; nothing changes when one is wrong. Why: the insert grammar.
    pub fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
        let mut n = TpLimiter { shape: self.shape, ..TpLimiter::new() };
        (n.insert, n.drive_db, n.ceiling_dbtp, n.lookahead_ms, n.release_ms, n.link) = (self.insert, self.drive_db, self.ceiling_dbtp, self.lookahead_ms, self.release_ms, self.link);
        for (k, v) in c {
            match k.as_str() {
                "insert" => n.insert = flag(k, v)?,
                "link" => n.link = flag(k, v)?,
                "drive_db" => n.drive_db = num(k, v, DRIVE_DB)?,
                "ceiling_dbtp" => n.ceiling_dbtp = num(k, v, CEILING_DBTP)?,
                "lookahead_ms" => n.lookahead_ms = num(k, v, LOOKAHEAD_MS)?,
                "release_ms" => n.release_ms = num(k, v, RELEASE_MS)?,
                _ => return Err(format!("M466L has no control {k}")),
            }
        }
        (self.insert, self.drive_db, self.ceiling_dbtp, self.lookahead_ms, self.release_ms, self.link) = (n.insert, n.drive_db, n.ceiling_dbtp, n.lookahead_ms, n.release_ms, n.link);
        Ok(())
    }

    /// The meters: IN lamp, gain reduction (held, falling 20 dB/s), LIM (1 dB or more), the output's true peak, and
    /// the latency (the look-ahead, to the sample; 0 when out). Why: the face's GR bar and lamps; a host that lines
    /// up paths reads the latency.
    pub fn meters(&self) -> Value {
        let la = if self.insert { self.lookahead_samples(if self.shape.0 > 0 { self.shape.0 } else { 48_000 }) } else { 0 };
        let rate = if self.shape.0 > 0 { self.shape.0 } else { 48_000 };
        json!({
            "lamp": self.insert,
            "gr_db": (self.gr_db * 10.0).round() / 10.0,
            "lim": self.insert && self.gr_db >= 1.0,
            "out_dbtp": if self.out_dbtp > -120.0 { json!((self.out_dbtp * 10.0).round() / 10.0) } else { Value::Null },
            "latency_samples": la,
            "latency_ms": (la as f64 * 1000.0 / rate as f64 * 1000.0).round() / 1000.0,
        })
    }
}

/// The channels with their numbers. Why: the per-sample loops write one sample of each channel.
#[inline]
fn chains_mut<'a, 'b>(chans: &'a mut [&'b mut [f32]]) -> impl Iterator<Item = (usize, &'a mut &'b mut [f32])> {
    chans.iter_mut().enumerate()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The done-when of XTM#116, the same here: √2 sin(πn/2 + π/4) reads +3.0 ± 0.1 dBTP.
    #[test]
    fn quarter_rate_sine_at_45_degrees_reads_plus_3() {
        let x: Vec<f32> = (0..4800).map(|n| (2f64.sqrt() * (std::f64::consts::FRAC_PI_2 * n as f64 + std::f64::consts::FRAC_PI_4).sin()) as f32).collect();
        assert!((dbtp(&x) - 3.0).abs() <= 0.1, "{}", dbtp(&x));
    }

    const RATE: u32 = 48_000;

    /// Runs `x` (planar) through `m` in 256-frame blocks, as a host does.
    fn run(m: &mut TpLimiter, x: &mut [Vec<f32>]) {
        let n = x[0].len();
        let mut i = 0;
        while i < n {
            let end = (i + 256).min(n);
            let mut chans: Vec<&mut [f32]> = x.iter_mut().map(|c| &mut c[i..end]).collect();
            m.process(RATE, &mut chans);
            i = end;
        }
    }

    /// A programme full of inter-sample overs, 4 s: a sine at fs/4 at 45° (+3 dBTP on 0 dBFS samples), a chord of
    /// high tones near fs/4 and fs/3 summed in and out of phase, bursts of a 10 kHz square, and noise; its samples at
    /// 0 dBFS peak. Why: the done-when of #118 needs overs between the samples, where a sample-peak limiter is blind.
    pub(crate) fn programme() -> Vec<Vec<f32>> {
        let n = 4 * RATE as usize;
        let mut seed = 12345u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        let pi = std::f32::consts::PI;
        let mut l = Vec::with_capacity(n);
        let mut r = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / RATE as f32;
            let q = (pi / 2.0 * i as f32 + pi / 4.0).sin() * std::f32::consts::SQRT_2;
            let chord = (2.0 * pi * 11_900.0 * t).sin() + (2.0 * pi * 15_950.0 * t + 0.7).sin() + 0.6 * (2.0 * pi * 997.0 * t).sin();
            let sq = if ((t * 10_000.0) as u32) % 2 == 0 { 1.0 } else { -1.0 };
            let part = (t * 2.0) as u32 % 4;
            let a = match part {
                0 => q,
                1 => chord / 2.6,
                2 => sq * if (t * 20.0) as u32 % 2 == 0 { 1.0 } else { 0.1 },
                _ => (0.5 * chord + 0.5 * noise()) / 1.8,
            };
            l.push(a);
            r.push(-0.8 * a + 0.2 * noise());
        }
        let pk = l.iter().chain(r.iter()).fold(0f32, |m, v| m.max(v.abs()));
        for v in l.iter_mut().chain(r.iter_mut()) {
            *v /= pk;
        }
        vec![l, r]
    }

    /// The done-when of #118: a programme with inter-sample overs never exceeds CEILING + 0.1 dBTP, at every CEILING,
    /// LOOK-AHEAD and LINK tried, with DRIVE pushing it.
    #[test]
    fn programme_never_exceeds_the_ceiling_by_more_than_a_tenth() {
        let src = programme();
        assert!(dbtp(&src[0]) > 2.0, "the programme has overs: {}", dbtp(&src[0]));
        for (ceil, la, link, drive) in [(-1.0, 1.5, true, 0.0), (-1.0, 0.5, true, 6.0), (-6.0, 5.0, false, 0.0), (0.0, 2.0, true, 12.0), (-12.0, 1.0, false, 20.0)] {
            let mut m = TpLimiter::new();
            m.set(json!({"ceiling_dbtp": ceil, "lookahead_ms": la, "link": link, "drive_db": drive}).as_object().unwrap()).unwrap();
            let mut x = src.clone();
            run(&mut m, &mut x);
            for (c, ch) in x.iter().enumerate() {
                let tp = dbtp(ch);
                assert!(tp <= ceil as f64 + 0.1, "ceiling {ceil} look-ahead {la} link {link} drive {drive}: channel {c} reads {tp:.3} dBTP");
            }
        }
    }

    /// The latency is LOOK-AHEAD to the sample: a click under the ceiling leaves exactly that many samples later,
    /// untouched; and the meter reports it.
    #[test]
    fn latency_is_the_look_ahead_to_the_sample() {
        for ms in [0.5f32, 1.5, 2.7, 5.0] {
            let mut m = TpLimiter::new();
            m.set(json!({"lookahead_ms": ms}).as_object().unwrap()).unwrap();
            let mut x = vec![vec![0f32; 2048]];
            x[0][100] = 0.25;
            run(&mut m, &mut x);
            let want = (ms as f64 * 48.0).round() as usize;
            let at = x[0].iter().position(|v| *v != 0.0).unwrap();
            assert_eq!(at, 100 + want, "look-ahead {ms} ms");
            assert_eq!(x[0][at], 0.25);
            assert_eq!(m.meters()["latency_samples"], want);
        }
    }

    /// Under the ceiling nothing changes but the delay; out, nothing changes at all.
    #[test]
    fn quiet_programme_passes_untouched_and_out_is_straight_through() {
        let mut m = TpLimiter::new();
        let s: Vec<f32> = (0..9600).map(|i| 0.3 * (i as f32 * 0.05).sin()).collect();
        let mut x = vec![s.clone()];
        run(&mut m, &mut x);
        let la = m.lookahead_samples(RATE);
        for i in la..9600 {
            assert!((x[0][i] - s[i - la]).abs() < 1e-6);
        }
        assert_eq!(m.meters()["gr_db"], 0.0);
        let mut m = TpLimiter::new();
        m.set(json!({"insert": false}).as_object().unwrap()).unwrap();
        let mut x = vec![s.clone()];
        run(&mut m, &mut x);
        assert_eq!(x[0], s);
        assert_eq!(m.meters()["latency_samples"], 0);
    }

    /// The gain comes back with RELEASE: 100 ms after a burst, it is back within 1 dB of unity after 5 time constants.
    #[test]
    fn release_brings_the_gain_back() {
        let mut m = TpLimiter::new();
        let mut x = vec![(0..48_000).map(|i| if i < 4800 { (i as f32 * 0.3).sin() } else { 0.1 * (i as f32 * 0.3).sin() }).collect::<Vec<f32>>()];
        run(&mut m, &mut x);
        let tail = &x[0][4800 + 24_000..];
        let pk = tail.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!(db(pk) > -20.0 - 1.0, "the quiet part is back near −20 dBFS: {}", db(pk));
    }

    /// Wrong settings are refused, and nothing changes.
    #[test]
    fn settings_are_checked() {
        let mut m = TpLimiter::new();
        assert!(m.set(json!({"ceiling_dbtp": 3.0}).as_object().unwrap()).is_err());
        assert!(m.set(json!({"lookahead_ms": 1.0, "release_ms": 2.0}).as_object().unwrap()).is_err());
        assert_eq!(m.settings()["lookahead_ms"], 1.5);
        assert!(m.set(json!({"slope": 1}).as_object().unwrap()).is_err());
    }
}

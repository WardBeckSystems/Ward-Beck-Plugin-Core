// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M705E (its id: AEC-1), an acoustic echo canceller (user, 2026-12-12: "i would like an echo cancelation … these should be in the
//! process rack"): a microphone (the program, every channel) hears the far end coming back out of a loudspeaker (the
//! KEY input, the far end's feed to that speaker, its channels summed). The AEC learns the room's path from the KEY to
//! each microphone, its echo, and takes the echo it predicts away, leaving the talker in the room.
//!
//! The kind: the multi-delay block frequency-domain adaptive filter (partitioned, overlap-save; the one in most
//! conference phones): blocks of 256 samples, a 512-point FFT, the TAIL (20 … 500 ms of room) in partitions of 256;
//! NLMS, each bin's step over the KEY's power in that bin across the whole tail; the gradient constrained (taps past a
//! block zeroed) two partitions a block, in turn. One filter per channel, one KEY for all.
//!
//!   ADAPT     how fast it learns, 0 … 100 % (0: frozen, the path it has)
//!   TAIL      how long a room it can cancel, 20 … 500 ms
//!   SUPPRESS  the residual echo, taken down that much more while only the far end talks, 0 … 40 dB
//!   KEY DLY   the KEY held back 0 … 1000 ms, when the KEY arrives earlier than its echo (a far speaker, a slow path)
//!   RESET     forget the room
//!
//! Double talk (both ends talking): once it has learned the room (6 dB of echo gone), a block whose error jumps over
//! four times what is left of the echo is the room talking: it stops learning (and suppressing) until it falls back.
//! Two seconds of it on end is more likely the room changed (a microphone moved): it learns again, slowly. Nor does it
//! learn while the far
//! end is silent. Diverging (its echo far louder than the microphone for a while): it forgets and starts again.
//! 256 samples late (5.3 ms at 48 kHz). Without a KEY, or IN out: straight through, not late.

use super::m466s::Fft;
use super::{flag, num, Dsp};
use serde_json::{json, Map, Value};

const N: usize = 256;
const M: usize = 2 * N;
const K: usize = N + 1;
const MAX_TAIL_MS: f32 = 500.0;
const MAX_KEY_MS: f32 = 1000.0;
/// far end under this (block RMS, about −80 dBFS): nothing to learn from
const QUIET: f32 = 1e-4;

#[derive(Clone)]
struct Chan {
    /// the microphone's block coming in, the output going out (N late)
    inq: Vec<f32>,
    outq: Vec<f32>,
    /// the filter: P partitions of K bins
    wr: Vec<Vec<f32>>,
    wi: Vec<Vec<f32>>,
    /// smoothed powers: microphone, error, echo estimate
    pd: f32,
    pe: f32,
    py: f32,
    gain: f32,
    diverging: u32,
    /// the error left once learned (the double-talk reference), blocks of double talk on end
    pe_ref: f32,
    pd_ref: f32,
    dt_blocks: u32,
}

impl Chan {
    fn new(p: usize) -> Chan {
        Chan { inq: vec![0.0; N], outq: vec![0.0; N], wr: vec![vec![0.0; K]; p], wi: vec![vec![0.0; K]; p], pd: 0.0, pe: 0.0, py: 0.0, gain: 1.0, diverging: 0, pe_ref: 0.0, pd_ref: 0.0, dt_blocks: 0 }
    }
    fn forget(&mut self) {
        self.wr.iter_mut().chain(self.wi.iter_mut()).for_each(|w| w.fill(0.0));
        self.pd = 0.0;
        self.pe = 0.0;
        self.py = 0.0;
        self.diverging = 0;
        self.pe_ref = 0.0;
        self.pd_ref = 0.0;
        self.dt_blocks = 0;
    }
}

/// The M705E Echo Canceller: one filter for each microphone channel, one KEY (the far end) for all.
pub struct Aec {
    insert: bool,
    adapt: f32,
    tail_ms: f32,
    suppress_db: f32,
    key_ms: f32,
    rate: u32,
    parts: usize,
    pos: usize,
    chans: Vec<Chan>,
    /// the KEY: its delay line, the block coming in, the last two blocks (the FFT's frame)
    kline: Vec<f32>,
    kw: usize,
    kq: Vec<f32>,
    kframe: Vec<f32>,
    /// the KEY's spectra, newest first (a ring: xs[(head + p) % parts] is p blocks old), and each one's power per bin
    xr: Vec<Vec<f32>>,
    xi: Vec<Vec<f32>>,
    xp: Vec<Vec<f32>>,
    head: usize,
    /// Σ over the tail of the KEY's power, per bin
    xsum: Vec<f32>,
    /// the KEY's power per bin smoothed over blocks, and each bin's step from it
    xs: Vec<f32>,
    den: Vec<f32>,
    turn: usize,
    dt_hold: u32,
    far: bool,
    dt: bool,
    erle_db: f32,
    key_dbfs: f32,
    keyed_now: bool,
    // scratch
    fft: Fft,
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Aec {
    /// Makes an echo canceller, IN lit, with the defaults: ADAPT 70 %, TAIL 200 ms, SUPPRESS 12 dB, KEY DLY 0 ms.
    pub fn new() -> Aec {
        let mut a = Aec {
            insert: true, adapt: 70.0, tail_ms: 200.0, suppress_db: 12.0, key_ms: 0.0,
            rate: 0, parts: 1, pos: 0, chans: Vec::new(),
            kline: Vec::new(), kw: 0, kq: vec![0.0; N], kframe: vec![0.0; M],
            xr: Vec::new(), xi: Vec::new(), xp: Vec::new(), head: 0, xsum: vec![0.0; K], xs: vec![0.0; K], den: vec![0.0; K],
            turn: 0, dt_hold: 0, far: false, dt: false, erle_db: 0.0, key_dbfs: -120.0, keyed_now: false,
            fft: Fft::new(M), re: vec![0.0; M], im: vec![0.0; M],
        };
        a.size(48000, 0);
        a
    }

    /// (Re)size for a rate, a channel count and the TAIL: everything learned goes.
    fn size(&mut self, rate: u32, chans: usize) {
        self.rate = rate;
        self.parts = ((self.tail_ms * rate as f32 / 1000.0 / N as f32).ceil() as usize).max(1);
        self.chans = vec![Chan::new(self.parts); chans];
        self.kline = vec![0.0; (MAX_KEY_MS * rate as f32 / 1000.0) as usize + 1];
        self.kw = 0;
        self.kq.fill(0.0);
        self.kframe.fill(0.0);
        self.xr = vec![vec![0.0; K]; self.parts];
        self.xi = vec![vec![0.0; K]; self.parts];
        self.xp = vec![vec![0.0; K]; self.parts];
        self.xsum.fill(0.0);
        self.xs.fill(0.0);
        self.head = 0;
        self.pos = 0;
        self.turn = 0;
        self.erle_db = 0.0;
    }

    /// One block: the KEY's new spectrum, then each channel's echo taken away and its filter learned.
    fn block(&mut self) {
        let parts = self.parts;
        // the KEY's frame: the last block and this one
        self.kframe.copy_within(N.., 0);
        self.kframe[N..].copy_from_slice(&self.kq);
        let krms = (self.kq.iter().map(|s| s * s).sum::<f32>() / N as f32).sqrt();
        self.head = (self.head + parts - 1) % parts;
        let h = self.head;
        self.re.copy_from_slice(&self.kframe);
        self.im.fill(0.0);
        self.fft.run(&mut self.re, &mut self.im, false);
        for k in 0..K {
            self.xsum[k] -= self.xp[h][k];
            let p = self.re[k] * self.re[k] + self.im[k] * self.im[k];
            self.xr[h][k] = self.re[k];
            self.xi[h][k] = self.im[k];
            self.xp[h][k] = p;
            self.xsum[k] += p;
            self.xs[k] = if self.xs[k] == 0.0 { p } else { 0.9 * self.xs[k] + 0.1 * p };
        }
        self.far = krms > QUIET;
        // the step: NLMS over the tail's power per bin (δ keeps a silent bin from blowing up)
        let mu = self.adapt / 100.0 * 0.35;
        let delta = 1e-9 * (parts * M * N) as f32;
        // each bin's step: μ over the tail's power in it (its smoothed power × the partitions; never under a hundredth
        // of the average bin's, so a bin the KEY barely reaches cannot take a giant step)
        let mean = self.xs.iter().sum::<f32>() / K as f32;
        for k in 0..K {
            let pw = (parts as f32 * self.xs[k]).max(self.xsum[k]).max(0.01 * parts as f32 * mean);
            // |X_k|² ≈ 2N·σ² a frame, so 2μ / (P·|X|²) = μ / (L·σ²), the NLMS step over a tail of L = P·N taps
            self.den[k] = 2.0 * mu / (pw + delta);
        }
        let sup = 10f32.powf(-self.suppress_db / 20.0);
        let (re, im, fft) = (&mut self.re, &mut self.im, &mut self.fft);
        let mut any_dt = false;
        let (mut erle_sum, mut erle_n) = (0f32, 0usize);
        let constrain = [self.turn % parts, (self.turn + 1) % parts];
        self.turn = (self.turn + 2) % parts;
        for ch in self.chans.iter_mut() {
            // the echo it predicts: Σ W_p · X_p, back to time, its last N samples
            re.fill(0.0);
            im.fill(0.0);
            for p in 0..parts {
                let x = (h + p) % parts;
                // every slice cut to K, so the loop runs without bounds checks (and vectorizes)
                let (xr, xi, wr, wi) = (&self.xr[x][..K], &self.xi[x][..K], &ch.wr[p][..K], &ch.wi[p][..K]);
                let (yr, yi) = (&mut re[..K], &mut im[..K]);
                for k in 0..K {
                    yr[k] += wr[k] * xr[k] - wi[k] * xi[k];
                    yi[k] += wr[k] * xi[k] + wi[k] * xr[k];
                }
            }
            for k in 1..N {
                re[M - k] = re[k];
                im[M - k] = -im[k];
            }
            fft.run(re, im, true);
            let (mut pd, mut pe, mut py) = (0f32, 0f32, 0f32);
            let mut e = [0f32; N];
            for i in 0..N {
                let y = re[N + i] / M as f32;
                let d = ch.inq[i];
                e[i] = d - y;
                pd += d * d;
                pe += e[i] * e[i];
                py += y * y;
            }
            ch.pd = 0.9 * ch.pd + 0.1 * pd;
            ch.pe = 0.9 * ch.pe + 0.1 * pe;
            ch.py = 0.9 * ch.py + 0.1 * py;
            let ch_erle = 10.0 * ((ch.pd + 1e-12) / (ch.pe + 1e-12)).log10();
            // double talk: learned, and the error four times over what is usually left (2 s on end: the room changed)
            let learned = ch.pd_ref > 4.0 * ch.pe_ref;
            let jump = self.far && learned && pe > 4.0 * ch.pe_ref + 1e-10;
            ch.dt_blocks = if jump { ch.dt_blocks + 1 } else { 0 };
            let moved = ch.dt_blocks as f32 * N as f32 > 2.0 * self.rate as f32;
            let dt = jump && !moved;
            if self.far && !jump {
                ch.pe_ref = if ch.pe_ref == 0.0 { pe } else { 0.95 * ch.pe_ref + 0.05 * pe };
                ch.pd_ref = if ch.pd_ref == 0.0 { pd } else { 0.95 * ch.pd_ref + 0.05 * pd };
            }
            let mu_ch = if moved { 0.25 } else { 1.0 };
            any_dt |= dt;
            if self.far {
                erle_sum += ch_erle;
                erle_n += 1;
            }
            // diverging: its echo far louder than the microphone, block after block
            ch.diverging = if ch.py > 10.0 * ch.pd + 1e-9 { ch.diverging + 1 } else { 0 };
            if ch.diverging > 20 {
                ch.forget();
            }
            // learn: E = FFT([0, e]); W_p += μ · conj(X_p) · E / Σ|X|²
            if mu > 0.0 && self.far && !dt && self.dt_hold == 0 {
                re[..N].fill(0.0);
                re[N..].copy_from_slice(&e);
                im.fill(0.0);
                fft.run(re, im, false);
                let (er, ei, den) = (&re[..K], &im[..K], &self.den[..K]);
                for p in 0..parts {
                    let x = (h + p) % parts;
                    let (xr, xi) = (&self.xr[x][..K], &self.xi[x][..K]);
                    let (wr, wi) = (&mut ch.wr[p][..K], &mut ch.wi[p][..K]);
                    for k in 0..K {
                        let g = den[k] * mu_ch;
                        wr[k] += g * (xr[k] * er[k] + xi[k] * ei[k]);
                        wi[k] += g * (xr[k] * ei[k] - xi[k] * er[k]);
                    }
                }
                // the gradient constraint, two partitions in turn: back to time, the second half zeroed, forward
                for &p in &constrain {
                    re[..K].copy_from_slice(&ch.wr[p]);
                    im[..K].copy_from_slice(&ch.wi[p]);
                    for k in 1..N {
                        re[M - k] = re[k];
                        im[M - k] = -im[k];
                    }
                    fft.run(re, im, true);
                    for v in re[N..].iter_mut() {
                        *v = 0.0;
                    }
                    for v in re[..N].iter_mut() {
                        *v /= M as f32;
                    }
                    im.fill(0.0);
                    fft.run(re, im, false);
                    ch.wr[p].copy_from_slice(&re[..K]);
                    ch.wi[p].copy_from_slice(&im[..K]);
                }
            }
            // the residual: down by SUPPRESS while only the far end talks, back up at once when the room talks
            let target = if self.far && !dt && self.dt_hold == 0 { sup } else { 1.0 };
            for i in 0..N {
                let a = if target < ch.gain { 0.002 } else { 0.05 };
                ch.gain += (target - ch.gain) * a;
                ch.outq[i] = e[i] * ch.gain;
            }
        }
        self.dt_hold = if any_dt { 8 } else { self.dt_hold.saturating_sub(1) };
        self.dt = self.dt_hold > 0 && self.far;
        if erle_n > 0 {
            let mean = erle_sum / erle_n as f32;
            self.erle_db = 0.8 * self.erle_db + 0.2 * mean.clamp(-20.0, 60.0);
        }
        self.key_dbfs = 20.0 * krms.max(1e-6).log10();
    }

    fn run(&mut self, chans: &mut [&mut [f32]], key: &[&[f32]]) {
        let frames = chans.first().map_or(0, |c| c.len());
        let klen = self.kline.len();
        let kd = ((self.key_ms * self.rate as f32 / 1000.0).round() as usize).min(klen - 1);
        let kn = key.len().max(1) as f32;
        for i in 0..frames {
            // the KEY, its channels summed, held back KEY DLY
            let k: f32 = key.iter().map(|c| c.get(i).copied().unwrap_or(0.0)).sum::<f32>() / kn;
            self.kline[self.kw] = k;
            self.kq[self.pos] = self.kline[(self.kw + klen - kd) % klen];
            self.kw = (self.kw + 1) % klen;
            for (c, ch) in chans.iter_mut().zip(self.chans.iter_mut()) {
                ch.inq[self.pos] = c[i];
                c[i] = ch.outq[self.pos];
            }
            self.pos += 1;
            if self.pos == N {
                self.pos = 0;
                self.block();
            }
        }
    }
}

impl Dsp for Aec {
    fn process(&mut self, _sample_rate: u32, _chans: &mut [&mut [f32]]) {
        // no KEY: nothing to cancel, straight through
        self.keyed_now = false;
        self.far = false;
        self.dt = false;
    }
    fn process_keyed(&mut self, sample_rate: u32, chans: &mut [&mut [f32]], key: &[&[f32]]) {
        if sample_rate == 0 || key.is_empty() {
            return self.process(sample_rate, chans);
        }
        if sample_rate != self.rate || self.chans.len() != chans.len() {
            self.size(sample_rate, chans.len());
        }
        self.keyed_now = true;
        if !self.insert {
            return;
        }
        self.run(chans, key);
    }
    fn keyed(&self) -> bool {
        true
    }
    fn settings(&self) -> Value {
        json!({"insert": self.insert, "adapt": self.adapt, "tail_ms": self.tail_ms, "suppress_db": self.suppress_db, "key_ms": self.key_ms, "reset": false})
    }
    fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
        let mut tail = self.tail_ms;
        let mut reset = false;
        let mut s = (self.insert, self.adapt, self.suppress_db, self.key_ms);
        for (k, v) in c {
            match k.as_str() {
                "insert" => s.0 = flag(k, v)?,
                "adapt" => s.1 = num(k, v, 0.0, 100.0)?,
                "suppress_db" => s.2 = num(k, v, 0.0, 40.0)?,
                "key_ms" => s.3 = num(k, v, 0.0, MAX_KEY_MS)?.round(),
                "tail_ms" => tail = num(k, v, 20.0, MAX_TAIL_MS)?.round(),
                // a key, not a state: pressed, the room is forgotten
                "reset" => reset = flag(k, v)?,
                _ => return Err(format!("M705E has no control '{k}'")),
            }
        }
        (self.insert, self.adapt, self.suppress_db, self.key_ms) = s;
        if tail != self.tail_ms {
            self.tail_ms = tail;
            let n = self.chans.len();
            self.size(self.rate, n);
        } else if reset {
            self.chans.iter_mut().for_each(Chan::forget);
            self.erle_db = 0.0;
        }
        Ok(())
    }
    fn meters(&self) -> Value {
        let on = self.insert && self.keyed_now;
        json!({"lamp": self.insert, "far": on && self.far, "dt": on && self.dt, "keyed": self.keyed_now,
               "erle_db": if on { self.erle_db } else { 0.0 }, "key_dbfs": self.key_dbfs,
               "cancel6": on && self.erle_db > 6.0, "cancel20": on && self.erle_db > 20.0,
               "latency_ms": N as f32 * 1000.0 / self.rate.max(1) as f32})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a noise source (xorshift), white, about −10 dBFS
    fn noise(n: usize, seed: u32) -> Vec<f32> {
        let mut s = seed;
        (0..n).map(|_| { s ^= s << 13; s ^= s >> 17; s ^= s << 5; (s as f32 / u32::MAX as f32 - 0.5) * 0.6 }).collect()
    }

    /// the room: a few reflections, the first 3 ms late
    fn room(x: &[f32]) -> Vec<f32> {
        let taps = [(144usize, 0.5f32), (400, -0.3), (1100, 0.2), (3000, -0.1), (6000, 0.05)];
        (0..x.len()).map(|i| taps.iter().filter(|(d, _)| i >= *d).map(|(d, g)| g * x[i - d]).sum()).collect()
    }

    fn run(a: &mut Aec, mic: &[f32], key: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        for (m, k) in mic.chunks(480).zip(key.chunks(480)) {
            let mut b = m.to_vec();
            a.process_keyed(48000, &mut [&mut b], &[k]);
            out.extend(b);
        }
        out
    }

    fn pow(v: &[f32]) -> f32 {
        v.iter().map(|s| s * s).sum::<f32>() / v.len() as f32
    }

    #[test]
    fn learns_the_room_and_cancels_its_echo() {
        let mut a = Aec::new();
        a.set(json!({"suppress_db": 0.0, "adapt": 100.0}).as_object().unwrap()).unwrap();
        let far = noise(48000 * 4, 7);
        let mic = room(&far);
        let out = run(&mut a, &mic, &far);
        // the last second, against the microphone (the output is N late)
        let n = out.len();
        let erle = 10.0 * (pow(&mic[n - 48000 - N..n - N]) / pow(&out[n - 48000..])).log10();
        assert!(erle > 25.0, "ERLE {erle:.1} dB");
        assert!(a.meters()["cancel20"].as_bool().unwrap(), "{}", a.meters());
    }

    #[test]
    fn keeps_the_talker_in_the_room() {
        // the room learned, then the near end talks over the far end: the talker comes through (not cancelled)
        let mut a = Aec::new();
        a.set(json!({"suppress_db": 0.0}).as_object().unwrap()).unwrap();
        let far = noise(48000 * 5, 7);
        let near = noise(48000 * 5, 99);
        let echo = room(&far);
        let mic: Vec<f32> = (0..far.len()).map(|i| echo[i] + if i >= 48000 * 3 { near[i] } else { 0.0 }).collect();
        let out = run(&mut a, &mic, &far);
        let n = out.len();
        // the last second: the output ≈ the talker (within 1 dB), the echo gone
        let talker = &near[n - 48000 - N..n - N];
        let err: Vec<f32> = out[n - 48000..].iter().zip(talker).map(|(o, t)| o - t).collect();
        let snr = 10.0 * (pow(talker) / pow(&err)).log10();
        assert!(snr > 15.0, "talker over residual {snr:.1} dB");
    }

    #[test]
    fn no_key_is_straight_through() {
        let mut a = Aec::new();
        let mut b = vec![0.25f32; 64];
        a.process(48000, &mut [&mut b]);
        assert!(b.iter().all(|&s| s == 0.25));
        a.process_keyed(48000, &mut [&mut b], &[]);
        assert!(b.iter().all(|&s| s == 0.25));
        assert!(a.set(json!({"tail_ms": 600.0}).as_object().unwrap()).is_err());
        a.set(json!({"tail_ms": 100.0, "reset": true}).as_object().unwrap()).unwrap();
        assert_eq!(a.settings()["tail_ms"], json!(100.0));
    }
}


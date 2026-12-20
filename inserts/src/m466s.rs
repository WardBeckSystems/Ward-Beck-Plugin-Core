// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M466S Noise Reduction (user, 2026-12-07: "in the filters I would like a M466S that is a Noise reduction plugin. It
//! should be styled on the M466 but be a noise reduction set up with controls").
//!
//! Spectral, the Wiener kind: each channel framed 1024 samples, a √Hann window, hop 256 (75 % overlap), FFT; a noise
//! profile per bin; a gain per bin from the bin's signal-to-noise; inverse FFT and overlap-add. 1024 samples of delay
//! (21 ms at 48 kHz).
//!
//! The noise profile N(k): LEARN held in captures it (the mean of the frames while it is in: play only the noise);
//! ADAPT follows it all the time (each bin's minimum, smoothed, rising 3 dB a second, so a steady fan or hiss is
//! found again whatever is playing). Both off: the profile stays as it is.
//!
//! The gain: the a-priori SNR, decision-directed (SMOOTH 0 … 100 % = α 0.5 … 0.99: the higher, the less the
//! "birdies" of musical noise, the more the tails are smeared),
//!     ξ = α·G²prev·P/N + (1 − α)·max(P / (THLD·N) − 1, 0),   G = ξ / (1 + ξ)
//! THLD (−10 … +20 dB) how far over the profile a bin must be to be kept; then smoothed across three bins, held no
//! lower than the floor REDUCTION sets (0 … 40 dB: the most it ever takes away, never a hard gate), and RLS (10 …
//! 1000 ms) how slowly a bin's gain falls (it rises at once, so the start of a word is never lost).
//!
//! HUM: notches on the mains and its next four harmonics (50 Hz, or 60 with 60 in), before the spectral part.
//! INS: the whole module in or out; NR: the spectral part in or out (HUM still works with NR out).
//!
//! Meters: `red_db` (how much it is taking away, the energy-weighted mean), `nr_led` (more than 3 dB), `led6`,
//! `led12`, `noise_dbfs` (the profile's level), `learning`.

use super::{flag_setting, number_setting, Dsp};
use rustfft::{num_complex::Complex, FftPlanner};
use serde_json::{json, Map, Value};
use std::sync::Arc;

const N: usize = 1024;
const HOP: usize = N / 4;
const BINS: usize = N / 2 + 1;
const HARMONICS: usize = 5;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub insert: bool,
    pub nr: bool,
    pub learn: bool,
    pub adapt: bool,
    pub hum: bool,
    pub hum60: bool,
    pub reduction_db: f32,
    pub thld_db: f32,
    pub smooth: f32,
    pub rls_ms: f32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { insert: true, nr: true, learn: false, adapt: true, hum: false, hum60: false, reduction_db: 12.0, thld_db: 6.0, smooth: 60.0, rls_ms: 100.0 }
    }
}

/// An FFT of one size, planned once (rustfft; GPU audit 3.4): forward and inverse on split re / im buffers, in place,
/// through a buffer and scratch of its own, so running it allocates nothing. The inverse is unscaled, as the radix-2
/// FFT it replaced (same sign convention: forward e^-i).
pub(crate) struct Fft {
    fwd: Arc<dyn rustfft::Fft<f32>>,
    inv: Arc<dyn rustfft::Fft<f32>>,
    buf: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
}

impl Fft {
    pub(crate) fn new(n: usize) -> Fft {
        let mut planner = FftPlanner::new();
        let (fwd, inv) = (planner.plan_fft_forward(n), planner.plan_fft_inverse(n));
        let scratch = vec![Complex::default(); fwd.get_inplace_scratch_len().max(inv.get_inplace_scratch_len())];
        Fft { fwd, inv, buf: vec![Complex::default(); n], scratch }
    }

    /// In place on `re` / `im` (each the planned size); `inv`: the inverse, unscaled.
    pub(crate) fn run(&mut self, re: &mut [f32], im: &mut [f32], inv: bool) {
        for ((c, &r), &i) in self.buf.iter_mut().zip(re.iter()).zip(im.iter()) {
            *c = Complex::new(r, i);
        }
        let plan = if inv { &self.inv } else { &self.fwd };
        plan.process_with_scratch(&mut self.buf, &mut self.scratch);
        for ((c, r), i) in self.buf.iter().zip(re.iter_mut()).zip(im.iter_mut()) {
            *r = c.re;
            *i = c.im;
        }
    }
}

/// A notch (RBJ), direct form I.
#[derive(Clone, Copy, Default)]
struct Notch {
    b: [f32; 3],
    a: [f32; 2],
    x: [f32; 2],
    y: [f32; 2],
}

impl Notch {
    fn new(hz: f32, q: f32, rate: f32) -> Notch {
        if hz >= rate * 0.45 {
            return Notch { b: [1.0, 0.0, 0.0], ..Default::default() };
        }
        let w = 2.0 * std::f32::consts::PI * hz / rate;
        let al = w.sin() / (2.0 * q);
        let a0 = 1.0 + al;
        Notch { b: [1.0 / a0, -2.0 * w.cos() / a0, 1.0 / a0], a: [-2.0 * w.cos() / a0, (1.0 - al) / a0], ..Default::default() }
    }
    fn run(&mut self, v: f32) -> f32 {
        let y = self.b[0] * v + self.b[1] * self.x[0] + self.b[2] * self.x[1] - self.a[0] * self.y[0] - self.a[1] * self.y[1];
        self.x = [v, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// One channel's STFT state.
struct Chan {
    inp: Vec<f32>,
    out: Vec<f32>,
    acc: Vec<f32>,
    rover: usize,
    /// the noise profile (power per bin), the smoothed power, the gains and the last frame's clean estimate
    noise: Vec<f32>,
    smooth_p: Vec<f32>,
    gain: Vec<f32>,
    learn_sum: Vec<f32>,
    learn_n: u32,
    /// frames seen (the first few seed the smoothed power)
    frames: u32,
    notch: [Notch; HARMONICS],
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Chan {
    fn new() -> Chan {
        Chan {
            inp: vec![0.0; N],
            out: vec![0.0; N],
            acc: vec![0.0; N],
            rover: N - HOP,
            noise: vec![1e10; BINS],
            smooth_p: vec![0.0; BINS],
            gain: vec![1.0; BINS],
            learn_sum: vec![0.0; BINS],
            learn_n: 0,
            frames: 0,
            notch: [Notch::default(); HARMONICS],
            re: vec![0.0; N],
            im: vec![0.0; N],
        }
    }
}

pub struct M466S {
    rate: f32,
    s: Settings,
    win: Vec<f32>,
    chans: Vec<Chan>,
    fft: Fft,
    /// scratch: each bin's gain before smoothing across bins
    g: Vec<f32>,
    hum_for: Option<(bool, f32)>,
    /// meters
    red_db: f32,
    noise_db: f32,
    was_learning: bool,
}

impl M466S {
    pub fn new(rate: f32) -> M466S {
        // √Hann (periodic): analysis × synthesis = Hann, which at 75 % overlap adds up to 2
        let win = (0..N).map(|i| (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / N as f32).cos()).sqrt()).collect();
        M466S { rate, s: Settings::default(), win, chans: Vec::new(), fft: Fft::new(N), g: vec![0.0; BINS], hum_for: None, red_db: 0.0, noise_db: -120.0, was_learning: false }
    }
    pub fn set_sample_rate(&mut self, rate: f32) {
        self.rate = rate;
        self.hum_for = None;
    }
    pub fn settings(&self) -> Settings {
        self.s
    }
    pub fn set(&mut self, s: Settings) {
        self.s = s;
    }

    #[allow(clippy::needless_range_loop)] // bins indexed side by side across several arrays
    fn frame(&mut self, c: usize) {
        let s = self.s;
        let ch = &mut self.chans[c];
        for i in 0..N {
            ch.re[i] = ch.inp[i] * self.win[i];
            ch.im[i] = 0.0;
        }
        self.fft.run(&mut ch.re, &mut ch.im, false);
        let alpha = 0.5 + 0.49 * (s.smooth / 100.0).clamp(0.0, 1.0);
        let over = 10f32.powf(s.thld_db / 10.0);
        let floor = 10f32.powf(-s.reduction_db.max(0.0) / 20.0);
        let hop_s = HOP as f32 / self.rate;
        let fall = (-hop_s / (s.rls_ms.max(1.0) / 1000.0)).exp();
        let rise = 10f32.powf(3.0 / 10.0 * hop_s);
        let g = &mut self.g;
        let (mut pin, mut pout) = (0.0f32, 0.0f32);
        for k in 0..BINS {
            let p = ch.re[k] * ch.re[k] + ch.im[k] * ch.im[k];
            // the profile
            if s.learn {
                ch.learn_sum[k] += p;
            } else if s.adapt {
                ch.smooth_p[k] = if ch.frames < 8 { p.max(ch.smooth_p[k] * 0.5 + p * 0.5) } else { 0.9 * ch.smooth_p[k] + 0.1 * p };
                // a minimum, rising slowly (×2: the minimum of a noisy power sits under its mean)
                let m = ch.smooth_p[k] * 2.0;
                ch.noise[k] = if m < ch.noise[k] { m.max(1e-12) } else { ch.noise[k] * rise };
            }
            let nn = ch.noise[k].max(1e-12);
            let post = p / (over * nn);
            let prev = ch.gain[k] * ch.gain[k] * p / nn;
            let xi = alpha * prev + (1.0 - alpha) * (post - 1.0).max(0.0);
            g[k] = xi / (1.0 + xi);
        }
        if s.learn {
            ch.learn_n += 1;
        }
        ch.frames = ch.frames.saturating_add(1);
        // across three bins (fewer lone birdies), the floor, then the release
        for k in 0..BINS {
            let a = g[k.saturating_sub(1)];
            let b = g[(k + 1).min(BINS - 1)];
            let m = (0.25 * a + 0.5 * g[k] + 0.25 * b).max(floor).min(1.0);
            let prev = ch.gain[k];
            ch.gain[k] = if m >= prev { m } else { m + (prev - m) * fall };
        }
        for k in 0..BINS {
            let gk = if s.nr && !s.learn { ch.gain[k] } else { 1.0 };
            let p = ch.re[k] * ch.re[k] + ch.im[k] * ch.im[k];
            pin += p;
            pout += p * gk * gk;
            ch.re[k] *= gk;
            ch.im[k] *= gk;
            if k > 0 && k < N / 2 {
                ch.re[N - k] = ch.re[k];
                ch.im[N - k] = -ch.im[k];
            }
        }
        self.fft.run(&mut ch.re, &mut ch.im, true);
        let scale = 0.5 / N as f32;
        for i in 0..N {
            ch.acc[i] += ch.re[i] * self.win[i] * scale;
        }
        ch.out[..HOP].copy_from_slice(&ch.acc[..HOP]);
        ch.acc.copy_within(HOP.., 0);
        for v in &mut ch.acc[N - HOP..] {
            *v = 0.0;
        }
        ch.inp.copy_within(HOP.., 0);
        // the meters (channel 0 speaks for the module)
        if c == 0 {
            let r = if pin > 1e-12 && s.nr && !s.learn { -10.0 * (pout / pin).max(1e-6).log10() } else { 0.0 };
            self.red_db = 0.7 * self.red_db + 0.3 * r;
            let np: f32 = ch.noise.iter().sum::<f32>() / (N as f32 * N as f32 * 0.375);
            self.noise_db = if np > 1e-14 { 10.0 * np.log10() } else { -120.0 };
        }
    }

    pub fn process(&mut self, chans: &mut [&mut [f32]]) {
        if !self.s.insert {
            self.red_db = 0.0;
            return;
        }
        while self.chans.len() < chans.len() {
            self.chans.push(Chan::new());
        }
        // the hum notches follow the mains
        let want = (self.s.hum60, self.rate);
        if self.hum_for != Some(want) {
            let f0 = if self.s.hum60 { 60.0 } else { 50.0 };
            for ch in &mut self.chans {
                ch.notch = std::array::from_fn(|h| Notch::new(f0 * (h + 1) as f32, 12.0, self.rate));
            }
            self.hum_for = Some(want);
        }
        // LEARN let go: the mean of what it heard is the profile
        if self.was_learning && !self.s.learn {
            for ch in &mut self.chans {
                if ch.learn_n > 0 {
                    for k in 0..BINS {
                        ch.noise[k] = (ch.learn_sum[k] / ch.learn_n as f32).max(1e-12);
                    }
                }
            }
        }
        if self.s.learn && !self.was_learning {
            for ch in &mut self.chans {
                ch.learn_sum.iter_mut().for_each(|v| *v = 0.0);
                ch.learn_n = 0;
            }
        }
        self.was_learning = self.s.learn;
        for (c, buf) in chans.iter_mut().enumerate() {
            for x in buf.iter_mut() {
                let mut v = *x;
                if self.s.hum {
                    for n in &mut self.chans[c].notch {
                        v = n.run(v);
                    }
                }
                let ch = &mut self.chans[c];
                let r = ch.rover;
                ch.inp[r] = v;
                *x = ch.out[r - (N - HOP)];
                ch.rover += 1;
                if ch.rover >= N {
                    ch.rover = N - HOP;
                    self.frame(c);
                }
            }
        }
    }
}

pub struct Insert {
    rate: u32,
    dsp: M466S,
}

impl Default for Insert {
    fn default() -> Self {
        Insert { rate: 48000, dsp: M466S::new(48000.0) }
    }
}

impl Dsp for Insert {
    rate_and_process!();

    fn settings(&self) -> Value {
        let s = self.dsp.settings();
        json!({"insert": s.insert, "nr": s.nr, "learn": s.learn, "adapt": s.adapt, "hum": s.hum, "hum60": s.hum60,
               "reduction_db": s.reduction_db, "thld_db": s.thld_db, "smooth": s.smooth, "rls_ms": s.rls_ms})
    }

    fn set(&mut self, c: &Map<String, Value>) -> Result<(), String> {
        let mut s = self.dsp.settings();
        for (k, v) in c {
            match k.as_str() {
                "insert" => s.insert = flag_setting(k, v)?,
                "nr" => s.nr = flag_setting(k, v)?,
                "learn" => s.learn = flag_setting(k, v)?,
                "adapt" => s.adapt = flag_setting(k, v)?,
                "hum" => s.hum = flag_setting(k, v)?,
                "hum60" => s.hum60 = flag_setting(k, v)?,
                "reduction_db" => s.reduction_db = number_setting(k, v, 0.0, 40.0)?,
                "thld_db" => s.thld_db = number_setting(k, v, -10.0, 20.0)?,
                "smooth" => s.smooth = number_setting(k, v, 0.0, 100.0)?,
                "rls_ms" => s.rls_ms = number_setting(k, v, 10.0, 1000.0)?,
                _ => return Err(format!("M466S has no control '{k}'")),
            }
        }
        self.dsp.set(s);
        Ok(())
    }

    fn meters(&self) -> Value {
        let d = &self.dsp;
        let on = d.s.insert && d.s.nr;
        json!({"red_db": (d.red_db * 10.0).round() / 10.0, "nr_led": on && d.red_db > 3.0, "led6": on && d.red_db > 6.0, "led12": on && d.red_db > 12.0,
               "noise_dbfs": (d.noise_db * 10.0).round() / 10.0, "learning": d.s.learn})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize, a: f32, seed: &mut u32) -> Vec<f32> {
        (0..n)
            .map(|_| {
                *seed ^= *seed << 13;
                *seed ^= *seed >> 17;
                *seed ^= *seed << 5;
                a * ((*seed as f32 / u32::MAX as f32) * 2.0 - 1.0)
            })
            .collect()
    }
    fn rms(v: &[f32]) -> f32 {
        (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
    }

    #[test]
    fn unity_with_nr_out() {
        let mut d = M466S::new(48000.0);
        d.set(Settings { nr: false, ..Settings::default() });
        let x: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let mut y = x.clone();
        d.process(&mut [&mut y[..]]);
        // N samples late, otherwise the same
        let lag = N;
        let err = (lag..9600).map(|i| (y[i] - x[i - lag]).abs()).fold(0.0, f32::max);
        assert!(err < 1e-3, "perfect reconstruction: {err}");
    }

    #[test]
    fn hiss_comes_down_a_tone_stays() {
        let mut seed = 1u32;
        let mut d = M466S::new(48000.0);
        d.set(Settings { reduction_db: 20.0, ..Settings::default() });
        // five seconds of hiss: ADAPT finds it
        let mut h = noise(240000, 0.05, &mut seed);
        d.process(&mut [&mut h[..]]);
        let tail = &h[200000..];
        let down = 20.0 * (rms(tail) / (0.05 / 3f32.sqrt())).log10();
        assert!(down < -10.0, "the hiss comes down: {down} dB");
        assert!(d.red_db > 6.0, "REDUCTION shows it: {}", d.red_db);
        // a tone over the hiss keeps its level
        let mut x: Vec<f32> = noise(48000, 0.05, &mut seed).iter().enumerate().map(|(i, n)| n + 0.3 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin()).collect();
        d.process(&mut [&mut x[..]]);
        let kept = 20.0 * (rms(&x[24000..]) / (0.3 / 2f32.sqrt())).log10();
        assert!(kept.abs() < 1.5, "the tone stays: {kept} dB");
    }

    #[test]
    fn learn_then_reduce() {
        let mut seed = 7u32;
        let mut d = M466S::new(48000.0);
        d.set(Settings { learn: true, adapt: false, ..Settings::default() });
        let mut h = noise(48000, 0.05, &mut seed);
        d.process(&mut [&mut h[..]]);
        assert!(rms(&h[9600..]) > 0.02, "while learning, nothing is taken away");
        d.set(Settings { learn: false, adapt: false, reduction_db: 12.0, ..Settings::default() });
        let mut h = noise(96000, 0.05, &mut seed);
        d.process(&mut [&mut h[..]]);
        let down = 20.0 * (rms(&h[48000..]) / (0.05 / 3f32.sqrt())).log10();
        assert!(down < -8.0 && down > -13.0, "down by about REDUCTION, no more: {down} dB");
    }

    #[test]
    fn hum_notches() {
        let mut d = M466S::new(48000.0);
        d.set(Settings { nr: false, hum: true, hum60: true, ..Settings::default() });
        let mut x: Vec<f32> = (0..96000).map(|i| 0.3 * (2.0 * std::f32::consts::PI * 60.0 * i as f32 / 48000.0).sin()).collect();
        d.process(&mut [&mut x[..]]);
        assert!(rms(&x[48000..]) < 0.01, "60 Hz gone: {}", rms(&x[48000..]));
    }
}

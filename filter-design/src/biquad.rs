// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Second-order sections: coefficients, their response, and a cascade of them run over planar audio.
//!
//! The same transposed direct form II as the M464's `filter.rs` and the M462 family's `eq.rs`, with the coefficients
//! and the state in f64: a 48 dB/oct high pass at 10 Hz puts its poles within 0.002 of the unit circle at 48 kHz, too
//! close for f32 state.

/// The most channels a cascade runs (the Tap's flows: 1 … 64).
pub const MAX_CH: usize = 64;

/// One section, a0 normalised to 1: y = b0 x + b1 x[-1] + b2 x[-2] − a1 y[-1] − a2 y[-2].
/// A first-order section has b2 = a2 = 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coef {
    pub b: [f64; 3],
    pub a: [f64; 2],
}

impl Coef {
    /// Straight through.
    pub const UNITY: Coef = Coef { b: [1.0, 0.0, 0.0], a: [0.0, 0.0] };

    /// Gives a section from its six coefficients, a0 included. Why: the designs write them as the bilinear transform
    /// gives them.
    pub fn new(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Coef {
        Coef { b: [b0 / a0, b1 / a0, b2 / a0], a: [a1 / a0, a2 / a0] }
    }

    /// Gives the complex response at `hz` (re, im). Why: magnitude for the tests and curves, phase for the crossover.
    pub fn response(&self, hz: f64, rate: f64) -> (f64, f64) {
        let w = std::f64::consts::TAU * hz / rate;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let (nr, ni) = (self.b[0] + self.b[1] * c1 + self.b[2] * c2, -(self.b[1] * s1 + self.b[2] * s2));
        let (dr, di) = (1.0 + self.a[0] * c1 + self.a[1] * c2, -(self.a[0] * s1 + self.a[1] * s2));
        let d = dr * dr + di * di;
        ((nr * dr + ni * di) / d, (ni * dr - nr * di) / d)
    }

    /// Gives the magnitude at `hz` in dB. Why: the known-answer tests compare it with the analogue prototype.
    pub fn db(&self, hz: f64, rate: f64) -> f64 {
        let (re, im) = self.response(hz, rate);
        10.0 * (re * re + im * im).max(1e-300).log10()
    }
}

/// Gives the product of the responses of `coefs` at `hz` (re, im). Why: a cascade's, or a crossover way's, response.
pub fn response(coefs: &[Coef], hz: f64, rate: f64) -> (f64, f64) {
    coefs.iter().fold((1.0, 0.0), |(r, i), c| {
        let (cr, ci) = c.response(hz, rate);
        (r * cr - i * ci, r * ci + i * cr)
    })
}

/// Gives the magnitude of `coefs` in series at `hz`, dB. Why: the tests and the faces' curves.
pub fn db(coefs: &[Coef], hz: f64, rate: f64) -> f64 {
    coefs.iter().map(|c| c.db(hz, rate)).sum()
}

/// Sections in series over up to [`MAX_CH`] channels, the room for `cap` sections taken once.
///
/// Why: [`Cascade::process`] never allocates (it runs on the Tap's audio thread); a new design only copies
/// coefficients in.
pub struct Cascade {
    coefs: Vec<Coef>,
    n: usize,
    /// state per channel and section: z[ch * cap + s]
    z: Vec<[f64; 2]>,
}

impl Cascade {
    /// Makes an empty cascade with room for `cap` sections. Why: each module knows its largest design.
    pub fn new(cap: usize) -> Cascade {
        Cascade { coefs: vec![Coef::UNITY; cap], n: 0, z: vec![[0.0; 2]; cap * MAX_CH] }
    }

    /// Takes a new design (at most `cap` sections; more are dropped). The state of the sections that stay is kept, so a
    /// knob turned while audio runs does not click; a section that was not running starts from rest.
    ///
    /// Why: the faces move the frequency continuously.
    pub fn set(&mut self, coefs: &[Coef]) {
        let cap = self.coefs.len();
        let n = coefs.len().min(cap);
        if n > self.n {
            for ch in 0..MAX_CH {
                for s in self.n..n {
                    self.z[ch * cap + s] = [0.0; 2];
                }
            }
        }
        self.coefs[..n].copy_from_slice(&coefs[..n]);
        self.n = n;
    }

    /// The sections running. Why: tests and curves.
    pub fn coefs(&self) -> &[Coef] {
        &self.coefs[..self.n]
    }

    /// Clears the state. Why: a filter switched in starts from rest.
    pub fn reset(&mut self) {
        self.z.iter_mut().for_each(|z| *z = [0.0; 2]);
    }

    /// Runs one sample of channel `ch` through every section. Why: the crossover splits sample by sample.
    #[inline]
    pub fn run(&mut self, ch: usize, x: f64) -> f64 {
        let cap = self.coefs.len();
        let mut y = x;
        for (c, z) in self.coefs[..self.n].iter().zip(self.z[ch * cap..].iter_mut()) {
            let out = c.b[0] * y + z[0];
            z[0] = c.b[1] * y - c.a[0] * out + z[1];
            z[1] = c.b[2] * y - c.a[1] * out;
            y = out;
        }
        y
    }

    /// Runs planar audio in place, section by section over each channel's block (channels past [`MAX_CH`] pass).
    /// A blown-up state (a NaN in) is cleared at the end of the block.
    ///
    /// Why: the inserts hand over the Tap's own buffers.
    pub fn process(&mut self, chans: &mut [&mut [f32]]) {
        let cap = self.coefs.len();
        for (ch, buf) in chans.iter_mut().enumerate().take(MAX_CH) {
            for s in 0..self.n {
                let c = self.coefs[s];
                let mut z = self.z[ch * cap + s];
                for x in buf.iter_mut() {
                    let xi = *x as f64;
                    let out = c.b[0] * xi + z[0];
                    z[0] = c.b[1] * xi - c.a[0] * out + z[1];
                    z[1] = c.b[2] * xi - c.a[1] * out;
                    *x = out as f32;
                }
                if !(z[0].is_finite() && z[1].is_finite()) {
                    z = [0.0; 2];
                }
                self.z[ch * cap + s] = z;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_cascade_matches_its_response() {
        // a 2nd-order low pass at 1 kHz (Q 0.7071), measured with a 3 kHz sine after it settles
        let rate = 48000.0;
        let k = (std::f64::consts::PI * 1000.0 / rate).tan();
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let c = Coef::new(k * k, 2.0 * k * k, k * k, 1.0 + k / q + k * k, 2.0 * (k * k - 1.0), 1.0 - k / q + k * k);
        let mut cas = Cascade::new(4);
        cas.set(&[c, c]);
        let hz = 3000.0;
        let mut a: Vec<f32> = (0..48000).map(|i| (std::f64::consts::TAU * hz * i as f64 / rate).sin() as f32).collect();
        cas.process(&mut [&mut a]);
        // the level by RMS over whole cycles (16 samples a cycle): a sample peak misses the crest
        let rms = (a[24000..].iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / 24000.0).sqrt();
        let got = 20.0 * (rms * 2f64.sqrt()).log10();
        let want = db(cas.coefs(), hz, rate);
        assert!((got - want).abs() < 0.01, "{got} vs {want} dB");
    }

    #[test]
    fn a_nan_does_not_stick() {
        let mut cas = Cascade::new(1);
        cas.set(&[Coef::new(0.5, 0.0, 0.0, 1.0, -0.5, 0.0)]);
        let mut a = vec![f32::NAN; 4];
        cas.process(&mut [&mut a]);
        let mut b = vec![1.0f32; 64];
        cas.process(&mut [&mut b]);
        assert!(b.iter().all(|x| x.is_finite()));
    }
}

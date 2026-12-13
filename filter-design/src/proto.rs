// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The analogue prototypes (Butterworth, Bessel, Linkwitz-Riley, orders 1 … 8) and their digital sections.
//!
//! A prototype is a low pass normalised to 1 rad/s: Butterworth and Bessel −3 dB there, Linkwitz-Riley −6 dB (a
//! Butterworth of half the order, squared). The high pass is the same poles through s → 1/s, the all-pass the same
//! poles over their mirror. Each pole pair becomes one second-order section, a real pole one first-order section, by
//! the bilinear transform pre-warped at the corner: the corner lands on its frequency at any rate (as the M464's
//! `filter.rs`).
//!
//! Two ways to the same response, kept apart on purpose: [`poles`] (roots, for the sections) and [`lowpass_db`] (the
//! closed forms and the Bessel polynomial itself, for the tests).

use crate::biquad::Coef;
use crate::matched;
use std::f64::consts::PI;

/// The alignment of a filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// maximally flat; −3 dB at the corner
    Butterworth,
    /// maximally flat delay (the cleanest step); −3 dB at the corner
    Bessel,
    /// a Butterworth squared: −6 dB at the corner, so that a low and a high pass sum flat (crossovers)
    LinkwitzRiley,
}

impl Family {
    /// The short name the API and the face use. Why: settings are JSON words.
    pub fn word(self) -> &'static str {
        match self {
            Family::Butterworth => "bw",
            Family::Bessel => "bes",
            Family::LinkwitzRiley => "lr",
        }
    }
    /// Reads a short name. Why: the inverse of [`Family::word`].
    pub fn from_word(w: &str) -> Option<Family> {
        match w {
            "bw" => Some(Family::Butterworth),
            "bes" => Some(Family::Bessel),
            "lr" => Some(Family::LinkwitzRiley),
            _ => None,
        }
    }
    /// Gives the order that `slope_db` (6 … 48) asks for: one order a 6 dB/oct, a Linkwitz-Riley rounded up to even.
    /// Why: the faces set the slope, the designs need the order.
    pub fn order(self, slope_db: u32) -> usize {
        let n = (slope_db.clamp(6, 48) as usize).div_ceil(6);
        if self == Family::LinkwitzRiley {
            n.div_ceil(2) * 2
        } else {
            n
        }
    }
}

/// A complex number. Why: the poles; no dependency for so little.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct C {
    pub re: f64,
    pub im: f64,
}

impl C {
    fn mul(self, o: C) -> C {
        C { re: self.re * o.re - self.im * o.im, im: self.re * o.im + self.im * o.re }
    }
    fn sub(self, o: C) -> C {
        C { re: self.re - o.re, im: self.im - o.im }
    }
    fn div(self, o: C) -> C {
        let d = o.re * o.re + o.im * o.im;
        C { re: (self.re * o.re + self.im * o.im) / d, im: (self.im * o.re - self.re * o.im) / d }
    }
    fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }
}

/// Gives the coefficients of the reverse Bessel polynomial θn, lowest power first: a_k = (2n−k)! / (2^(n−k) k! (n−k)!).
/// Why: the Bessel prototype is a0 / θn(s).
pub fn bessel_poly(n: usize) -> Vec<f64> {
    let f = |m: usize| (1..=m).map(|i| i as f64).product::<f64>();
    (0..=n).map(|k| f(2 * n - k) / (2f64.powi((n - k) as i32) * f(k) * f(n - k))).collect()
}

/// Gives |a0 / θn(jw)|². Why: the Bessel magnitude straight from the polynomial.
fn bessel_mag2(p: &[f64], w: f64) -> f64 {
    // θ(jw): even powers real (with sign (−1)^(k/2)), odd powers imaginary
    let (mut re, mut im) = (0.0, 0.0);
    for (k, a) in p.iter().enumerate() {
        let t = a * w.powi(k as i32);
        match k % 4 {
            0 => re += t,
            1 => im += t,
            2 => re -= t,
            _ => im -= t,
        }
    }
    p[0] * p[0] / (re * re + im * im)
}

/// Gives the frequency (rad/s) where the unnormalised Bessel polynomial of order `n` is 3 dB down (bisection).
/// Why: the Bessel family is normalised to −3 dB at the corner, as the Butterworth.
pub fn bessel_w3(n: usize) -> f64 {
    let p = bessel_poly(n);
    let (mut lo, mut hi) = (1e-3, 100.0);
    for _ in 0..200 {
        let mid = (lo * hi as f64).sqrt();
        if bessel_mag2(&p, mid) > 0.5 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo * hi).sqrt()
}

/// Gives the roots of a monic-able polynomial (lowest power first) by Durand-Kerner. Why: the Bessel poles.
fn roots(p: &[f64]) -> Vec<C> {
    let n = p.len() - 1;
    let lead = p[n];
    let eval = |z: C| p.iter().rev().fold(C { re: 0.0, im: 0.0 }, |acc, a| acc.mul(z).sub(C { re: -a / lead, im: 0.0 }));
    let r = (p[0] / lead).abs().powf(1.0 / n as f64);
    let mut z: Vec<C> = (0..n)
        .map(|k| {
            let t = 2.0 * PI * k as f64 / n as f64 + 0.4;
            C { re: r * t.cos(), im: r * t.sin() }
        })
        .collect();
    for _ in 0..500 {
        for i in 0..n {
            let mut d = C { re: 1.0, im: 0.0 };
            for j in 0..n {
                if i != j {
                    d = d.mul(z[i].sub(z[j]));
                }
            }
            z[i] = z[i].sub(eval(z[i]).div(d));
        }
    }
    z
}

/// Gives the poles of the low-pass prototype of `family`, order `n` (1 … 16, a Bessel 1 … 8; a Linkwitz-Riley's
/// even), normalised as the module says (Butterworth / Bessel −3 dB at 1 rad/s, Linkwitz-Riley −6 dB). Why: each pair
/// becomes a section; the M418 Crossover's ways go to 96 dB/oct (order 16).
pub fn poles(family: Family, n: usize) -> Vec<C> {
    let n = n.clamp(1, if family == Family::Bessel { 8 } else { 16 });
    let butter = |n: usize| -> Vec<C> {
        (1..=n)
            .map(|k| {
                let t = PI * (2 * k + n - 1) as f64 / (2 * n) as f64;
                C { re: t.cos(), im: t.sin() }
            })
            .collect()
    };
    match family {
        Family::Butterworth => butter(n),
        Family::LinkwitzRiley => {
            let half = butter((n / 2).max(1));
            half.iter().chain(half.iter()).copied().collect()
        }
        Family::Bessel => {
            let w3 = bessel_w3(n);
            roots(&bessel_poly(n)).into_iter().map(|z| C { re: z.re / w3, im: z.im / w3 }).collect()
        }
    }
}

/// Gives the magnitude in dB of the low-pass prototype at `w` (rad/s, the corner at 1), from the closed forms
/// (Butterworth 1 / (1 + w^2n), Linkwitz-Riley its half-order square) and the Bessel polynomial.
/// Why: the reference the known-answer tests hold the sections to, worked out without the poles.
pub fn lowpass_db(family: Family, n: usize, w: f64) -> f64 {
    match family {
        Family::Butterworth => -10.0 * (1.0 + w.powi(2 * n as i32)).log10(),
        Family::LinkwitzRiley => -20.0 * (1.0 + w.powi(n as i32)).log10(),
        Family::Bessel => 10.0 * bessel_mag2(&bessel_poly(n), w * bessel_w3(n)).log10(),
    }
}

/// What a set of prototype poles becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    LowPass,
    HighPass,
    AllPass,
}

/// Gives the pole pairs as (ω0, Q) and the real poles as (ω0, 0), each once. Why: one section each.
pub fn sections_of(poles: &[C]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for p in poles {
        if p.im > 1e-9 {
            let w0 = p.abs();
            out.push((w0, w0 / (-2.0 * p.re)));
        } else if p.im.abs() <= 1e-9 {
            out.push((-p.re, 0.0));
        }
    }
    out
}

/// Gives the bilinear constant for corner `hz` at `rate`: K = tan(π f / fs), the corner kept below 0.49 fs.
/// Why: every section of one design shares it, so the whole design is pre-warped at its corner.
pub fn k_of(hz: f64, rate: f64) -> f64 {
    (PI * hz.clamp(1.0, rate * 0.49) / rate).tan()
}

/// Gives the digital section of prototype section (ω0, Q) (Q 0: a real pole at −ω0) as `kind`, with bilinear constant
/// `k` (see [`k_of`]). Why: the bilinear transform s → (1/K)(z−1)/(z+1), written out per section.
pub fn section(w0: f64, q: f64, kind: Kind, k: f64) -> Coef {
    if q == 0.0 {
        // a / (s + a); high pass s / (s + 1/a); all-pass (a − s) / (a + s)
        let a = if kind == Kind::HighPass { 1.0 / w0 } else { w0 };
        let g = a * k;
        return match kind {
            Kind::LowPass => Coef::new(g, g, 0.0, 1.0 + g, g - 1.0, 0.0),
            Kind::HighPass => Coef::new(1.0, -1.0, 0.0, 1.0 + g, g - 1.0, 0.0),
            Kind::AllPass => Coef::new(g - 1.0, g + 1.0, 0.0, 1.0 + g, g - 1.0, 0.0),
        };
    }
    let w = if kind == Kind::HighPass { 1.0 / w0 } else { w0 };
    let g = w * k;
    let (a0, a1, a2) = (1.0 + g / q + g * g, 2.0 * (g * g - 1.0), 1.0 - g / q + g * g);
    match kind {
        Kind::LowPass => Coef::new(g * g, 2.0 * g * g, g * g, a0, a1, a2),
        Kind::HighPass => Coef::new(1.0, -2.0, 1.0, a0, a1, a2),
        Kind::AllPass => Coef::new(a2, a1, a0, a0, a1, a2),
    }
}

/// Gives the sections of `family`, order `n`, as `kind` with its corner at `hz`. Why: the variable filter and the
/// crossover's ways.
pub fn design(family: Family, n: usize, kind: Kind, hz: f64, rate: f64) -> Vec<Coef> {
    let k = k_of(hz, rate);
    sections_of(&poles(family, n)).into_iter().map(|(w0, q)| section(w0, q, kind, k)).collect()
}

/// Gives the sections of `family`, order `n`, as `kind` with its corner at `hz`, magnitude-matched to the prototype up
/// to Nyquist ([`crate::matched`]); a section too high to match, and the all-pass, are bilinear.
///
/// Why: a high cut at 12.5 kHz must read as its prototype at 16 and 20 kHz too (the known answer of #124); the bilinear
/// design is several dB off there at 48 kHz.
pub fn design_matched(family: Family, n: usize, kind: Kind, hz: f64, rate: f64) -> Vec<Coef> {
    if kind == Kind::AllPass {
        return design(family, n, kind, hz, rate);
    }
    let wc = 2.0 * PI * hz.clamp(1.0, rate * 0.49) / rate;
    let k = k_of(hz, rate);
    sections_of(&poles(family, n))
        .into_iter()
        .map(|(w0, q)| {
            let hp = kind == Kind::HighPass;
            let wp = if hp { wc / w0 } else { wc * w0 };
            let m = if q == 0.0 {
                if hp {
                    matched::first(wp, |w| w * w / (wp * wp + w * w), wp)
                } else {
                    matched::first(wp, |w| wp * wp / (wp * wp + w * w), wp)
                }
            } else {
                let den = move |w: f64| (wp * wp - w * w).powi(2) + (w * wp / q).powi(2);
                if hp {
                    matched::second_highpass(wp, q, |w| w.powi(4) / den(w), wp)
                } else {
                    matched::second(wp, q, |w| wp.powi(4) / den(w), wp)
                }
            };
            m.unwrap_or_else(|| section(w0, q, kind, k))
        })
        .collect()
}

/// Gives the frequency at which the analogue prototype has the response that the bilinear design has at `hz`:
/// fc · tan(π f / fs) / tan(π fc / fs). Why: the exact known answer of a pre-warped design at every frequency.
pub fn warped(hz: f64, fc: f64, rate: f64) -> f64 {
    fc * (PI * hz / rate).tan() / k_of(fc, rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The magnitude of the prototype from its poles. Why: the poles must give the closed forms.
    fn from_poles(p: &[C], w: f64) -> f64 {
        let jw = C { re: 0.0, im: w };
        let num: f64 = p.iter().map(|z| z.abs()).product();
        let den: f64 = p.iter().map(|z| jw.sub(*z).abs()).product();
        20.0 * (num / den).log10()
    }

    #[test]
    fn the_poles_give_the_closed_forms() {
        for f in [Family::Butterworth, Family::Bessel, Family::LinkwitzRiley] {
            for n in 1..=8 {
                if f == Family::LinkwitzRiley && n % 2 == 1 {
                    continue;
                }
                let p = poles(f, n);
                assert_eq!(p.len(), n);
                assert!(p.iter().all(|z| z.re < 0.0), "{f:?} {n} stable");
                for w in [0.1, 0.5, 1.0, 2.0, 5.0] {
                    let (a, b) = (from_poles(&p, w), lowpass_db(f, n, w));
                    assert!((a - b).abs() < 1e-6, "{f:?} {n} at {w}: {a} vs {b}");
                }
            }
        }
    }

    #[test]
    fn corners() {
        for n in 1..=8 {
            assert!((lowpass_db(Family::Butterworth, n, 1.0) + 3.0103).abs() < 1e-3);
            assert!((lowpass_db(Family::Bessel, n, 1.0) + 3.0103).abs() < 1e-3);
        }
        for n in [2, 4, 6, 8] {
            assert!((lowpass_db(Family::LinkwitzRiley, n, 1.0) + 6.0206).abs() < 1e-3);
        }
        // the Bessel polynomial of order 3: s³ + 6s² + 15s + 15
        assert_eq!(bessel_poly(3), vec![15.0, 15.0, 6.0, 1.0]);
        // the textbook −3 dB frequency of the 2nd-order Bessel: 1.3617 rad/s (unnormalised)
        assert!((bessel_w3(2) - 1.3617).abs() < 1e-3);
    }

    #[test]
    fn orders_from_slopes() {
        assert_eq!(Family::Butterworth.order(6), 1);
        assert_eq!(Family::Butterworth.order(48), 8);
        assert_eq!(Family::Bessel.order(18), 3);
        assert_eq!(Family::LinkwitzRiley.order(18), 4);
        assert_eq!(Family::LinkwitzRiley.order(6), 2);
        assert_eq!(Family::Butterworth.order(60), 8);
    }
}

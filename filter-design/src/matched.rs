// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Magnitude-matched sections: the analogue prototype's response held up to Nyquist.
//!
//! The bilinear transform squeezes the whole analogue axis into 0 … fs/2: a corner at 12.5 kHz at 48 kHz comes out
//! several dB off its prototype an octave away (the "cramping" of a high EQ). Here the poles are the prototype's own,
//! mapped by z = e^(sT) (impulse invariance), and the numerator is fitted so that the magnitude equals the prototype's
//! at DC, at Nyquist and at the section's own frequency (the method of M. Vicanek, "Matched Second Order Digital
//! Filters", 2016, applied to any second-order prototype).
//!
//! The fit works on |N(e^jω)|² = B0·φ0 + B1·φ1 + B2·φ2, with φ1 = sin²(ω/2), φ0 = 1 − φ1, φ2 = 4·φ0·φ1 and
//! B0 = (b0+b1+b2)², B1 = (b0−b1+b2)², B2 = −4·b0·b2 (the same form for the denominator, A0 A1 A2).
//!
//! Not for crossovers: matched low and high passes no longer sum to an all-pass (the bilinear ones do, exactly).

use crate::biquad::Coef;
use std::f64::consts::PI;

/// Gives (φ0, φ1, φ2) at `w` rad/sample. Why: the fit's basis.
fn phis(w: f64) -> (f64, f64, f64) {
    let p1 = (w / 2.0).sin().powi(2);
    let p0 = 1.0 - p1;
    (p0, p1, 4.0 * p0 * p1)
}

/// The highest section frequency matched (rad/sample); above it the pole would alias. Why: [`second`] gives None there.
pub const MAX_W: f64 = 0.9 * PI;

/// Gives the matched second-order section whose poles are those of s² + s·w0/q + w0² (w0 in rad/sample), its
/// numerator fitted to the prototype's squared magnitude `m2` (a function of the analogue frequency, rad/sample) at
/// DC, Nyquist and `wm`. None when the poles are above [`MAX_W`] or the fit has no real numerator (the caller falls
/// back to the bilinear section).
///
/// Why: one fit for every shape (low and high pass sections, band pass, notch, bell, shelves).
pub fn second(w0: f64, q: f64, m2: impl Fn(f64) -> f64, wm: f64) -> Option<Coef> {
    if !(w0 > 0.0 && w0 < MAX_W && q > 0.0) {
        return None;
    }
    let zeta = 1.0 / (2.0 * q);
    let r = (-zeta * w0).exp();
    let a1 = if zeta < 1.0 { -2.0 * r * (w0 * (1.0 - zeta * zeta).sqrt()).cos() } else { -2.0 * r * (w0 * (zeta * zeta - 1.0).sqrt()).cosh() };
    fit(a1, r * r, m2, wm)
}

/// Gives the section with denominator 1 + a1 z⁻¹ + a2 z⁻² and the numerator (three taps) whose squared magnitude puts
/// the whole section on `m2` at DC, Nyquist and `wm`. None when no real numerator does. Why: [`second`] and [`first`].
fn fit(a1: f64, a2: f64, m2: impl Fn(f64) -> f64, wm: f64) -> Option<Coef> {
    let (a0s, a1s, a2s) = ((1.0 + a1 + a2).powi(2), (1.0 - a1 + a2).powi(2), -4.0 * a2);
    let den = |w: f64| {
        let (p0, p1, p2) = phis(w);
        a0s * p0 + a1s * p1 + a2s * p2
    };
    let wm = wm.clamp(1e-6, MAX_W);
    let b0s = m2(0.0) * a0s;
    let b1s = m2(PI) * a1s;
    let (p0, p1, p2) = phis(wm);
    let b2s = (m2(wm) * den(wm) - b0s * p0 - b1s * p1) / p2;
    if !(b0s >= 0.0 && b1s >= 0.0 && b2s.is_finite()) {
        return None;
    }
    let (s0, s1) = (b0s.sqrt(), b1s.sqrt());
    let w = (s0 + s1) / 2.0;
    let b1 = (s0 - s1) / 2.0;
    let disc = w * w + b2s;
    if disc < -1e-9 * (w * w).max(1e-30) {
        return None;
    }
    let b0 = (w + disc.max(0.0).sqrt()) / 2.0;
    Some(Coef { b: [b0, b1, w - b0], a: [a1, a2] })
}

/// Gives the matched second-order high pass: poles as [`second`], the numerator b0·(1 − z⁻¹)² (the prototype's
/// double zero at DC kept), b0 fitted to `m2` at `wm`. Why: a free numerator keeps only one zero at DC, and the
/// stopband falls at 6 dB/oct instead of 12.
pub fn second_highpass(w0: f64, q: f64, m2: impl Fn(f64) -> f64, wm: f64) -> Option<Coef> {
    let c = second(w0, q, |_| 1.0, wm)?; // the poles only
    let (a0s, a1s, a2s) = ((1.0 + c.a[0] + c.a[1]).powi(2), (1.0 - c.a[0] + c.a[1]).powi(2), -4.0 * c.a[1]);
    let wm = wm.clamp(1e-6, MAX_W);
    let (p0, p1, p2) = phis(wm);
    let b0 = (m2(wm) * (a0s * p0 + a1s * p1 + a2s * p2)).sqrt() / (4.0 * p1);
    Some(Coef { b: [b0, -2.0 * b0, b0], a: c.a })
}

/// Gives the section for the prototype's real pole at s = −a (a in rad/sample): the pole mapped by z = e^(−a), with a
/// three-tap numerator fitted to `m2` at DC, `wm` (normally `a`, the corner) and Nyquist. None above [`MAX_W`].
///
/// Why: the real pole of an odd-order prototype (and both of a Linkwitz-Riley 12 dB/oct); a two-tap numerator left it
/// over 1 dB off two octaves above a 2 kHz corner at 48 kHz.
pub fn first(a: f64, m2: impl Fn(f64) -> f64, wm: f64) -> Option<Coef> {
    if !(a > 0.0 && a < MAX_W) {
        return None;
    }
    fit(-(-a).exp(), 0.0, m2, wm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fit_basis_is_the_magnitude() {
        // |N|² from the basis equals |N|² straight, for an arbitrary numerator
        let b: [f64; 3] = [0.3, -0.7, 0.2];
        for w in [0.1, 1.0, 2.5, 3.1] {
            let (p0, p1, p2) = phis(w);
            let basis = (b[0] + b[1] + b[2]).powi(2) * p0 + (b[0] - b[1] + b[2]).powi(2) * p1 - 4.0 * b[0] * b[2] * p2;
            let re = b[0] + b[1] * w.cos() + b[2] * (2.0 * w).cos();
            let im = b[1] * w.sin() + b[2] * (2.0 * w).sin();
            assert!((basis - (re * re + im * im)).abs() < 1e-12);
        }
    }

    #[test]
    fn a_matched_low_pass_meets_its_prototype_at_the_three_points() {
        let (w0, q) = (2.0 * PI * 15000.0 / 48000.0, 0.7071);
        let m2 = |w: f64| w0.powi(4) / ((w0 * w0 - w * w).powi(2) + (w * w0 / q).powi(2));
        let c = second(w0, q, m2, w0).unwrap();
        for w in [1e-4, w0, PI] {
            let got = c.db(w * 48000.0 / (2.0 * PI), 48000.0);
            assert!((got - 10.0 * m2(w).log10()).abs() < 1e-6, "{w}: {got}");
        }
    }

    #[test]
    fn a_matched_first_order_meets_its_prototype_at_the_three_points() {
        let a = 2.0 * PI * 9000.0 / 48000.0;
        for hp in [false, true] {
            let m2 = |w: f64| if hp { w * w / (a * a + w * w) } else { a * a / (a * a + w * w) };
            let c = first(a, m2, a).unwrap();
            // the high pass's DC point is its zero: −∞ both
            if hp {
                assert!(c.b.iter().sum::<f64>().abs() < 1e-12);
            }
            for w in if hp { vec![a, PI] } else { vec![1e-4, a, PI] } {
                let got = c.db(w * 48000.0 / (2.0 * PI), 48000.0);
                assert!((got - 10.0 * m2(w).log10()).abs() < 1e-6, "hp {hp} {w}: {got}");
            }
        }
    }
}

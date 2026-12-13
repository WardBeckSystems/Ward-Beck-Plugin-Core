// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Equaliser sections: bell, low and high shelf (the M462 family's `eq.rs` sections, the RBJ cookbook, in f64 with a
//! Q on the shelves too), and the resonant band pass and notch of the variable filter.
//!
//! Each is also given as its analogue prototype's magnitude, for the known-answer tests: a bilinear design pre-warped at
//! its centre equals its prototype at [`crate::proto::warped`] frequency.

use crate::biquad::Coef;
use crate::matched;
use std::f64::consts::PI;

/// The shape of an equaliser section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Bell,
    LowShelf,
    HighShelf,
    /// the deep cut at one frequency (gain unused)
    Notch,
    /// the resonant band pass, 0 dB at its centre (gain unused)
    BandPass,
}

/// Gives the Q of a section whose −3 dB points (bell: half-gain points) are `oct` octaves apart.
/// Why: the faces set widths in octaves, the sections take Q.
pub fn q_of_width(oct: f64) -> f64 {
    let n = 2f64.powf(oct.max(0.01));
    n.sqrt() / (n - 1.0)
}

/// Gives the section of `shape` at `hz`, Q `q` (the shelves: the Q of their mid-slope), `gain_db`, pre-warped at `hz`.
///
/// Why: the M462 family's bells and shelves, used by the parametric and graphic equalisers. The RBJ forms are the
/// bilinear transforms (pre-warped at the centre) of the analogue prototypes in [`analogue_db`].
pub fn section(shape: Shape, hz: f64, q: f64, gain_db: f64, rate: f64) -> Coef {
    let a = 10f64.powf(gain_db / 40.0);
    let w = 2.0 * PI * hz.clamp(1.0, rate * 0.49) / rate;
    let (sn, cs) = w.sin_cos();
    let al = sn / (2.0 * q.max(0.05));
    match shape {
        Shape::Bell => Coef::new(1.0 + al * a, -2.0 * cs, 1.0 - al * a, 1.0 + al / a, -2.0 * cs, 1.0 - al / a),
        Shape::Notch => Coef::new(1.0, -2.0 * cs, 1.0, 1.0 + al, -2.0 * cs, 1.0 - al),
        Shape::BandPass => Coef::new(al, 0.0, -al, 1.0 + al, -2.0 * cs, 1.0 - al),
        Shape::LowShelf | Shape::HighShelf => {
            let k = 2.0 * a.sqrt() * al;
            if shape == Shape::LowShelf {
                Coef::new(
                    a * ((a + 1.0) - (a - 1.0) * cs + k),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cs),
                    a * ((a + 1.0) - (a - 1.0) * cs - k),
                    (a + 1.0) + (a - 1.0) * cs + k,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cs),
                    (a + 1.0) + (a - 1.0) * cs - k,
                )
            } else {
                Coef::new(
                    a * ((a + 1.0) + (a - 1.0) * cs + k),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cs),
                    a * ((a + 1.0) + (a - 1.0) * cs - k),
                    (a + 1.0) - (a - 1.0) * cs + k,
                    2.0 * ((a - 1.0) - (a + 1.0) * cs),
                    (a + 1.0) - (a - 1.0) * cs - k,
                )
            }
        }
    }
}

/// Gives the section of `shape` as [`section`] does, magnitude-matched to its prototype up to Nyquist
/// ([`crate::matched`]); the bilinear section when it cannot be matched (a centre above 0.9 · Nyquist).
///
/// Why: a bell or shelf at 10 kHz and up keeps its width and gain at 48 kHz (no "cramping"), so a 32-band equaliser
/// sums to its analytic response across the band (#125, #126).
pub fn section_matched(shape: Shape, hz: f64, q: f64, gain_db: f64, rate: f64) -> Coef {
    let gainful = matches!(shape, Shape::Bell | Shape::LowShelf | Shape::HighShelf);
    if gainful && gain_db.abs() < 1e-6 {
        return Coef::UNITY;
    }
    let wc = 2.0 * PI * hz.clamp(1.0, rate * 0.49) / rate;
    let a = 10f64.powf(gain_db / 40.0);
    let q = q.max(0.05);
    let (wp, qp) = match shape {
        Shape::Bell => (wc, q * a),
        Shape::LowShelf => (wc / a.sqrt(), q),
        Shape::HighShelf => (wc * a.sqrt(), q),
        Shape::Notch | Shape::BandPass => (wc, q),
    };
    let m2 = |w: f64| 10f64.powf(analogue_db(shape, w / wc, q, gain_db) / 10.0);
    matched::second(wp, qp, m2, wc).unwrap_or_else(|| section(shape, hz, q, gain_db, rate))
}

/// Gives the magnitude in dB of the analogue prototype of a section at `w` = f / f0:
/// bell (s² + s·A/Q + 1) / (s² + s/(A·Q) + 1); low shelf A·(s² + √A/Q s + A) / (A s² + √A/Q s + 1);
/// high shelf A·(A s² + √A/Q s + 1) / (s² + √A/Q s + A); notch (s² + 1) / (s² + s/Q + 1);
/// band pass (s/Q) / (s² + s/Q + 1).
///
/// Why: the known answer, from the prototypes as the cookbook states them, not from the digital coefficients.
pub fn analogue_db(shape: Shape, w: f64, q: f64, gain_db: f64) -> f64 {
    let a = 10f64.powf(gain_db / 40.0);
    // |c2 (jw)² + c1 jw + c0|²
    let m2 = |c2: f64, c1: f64, c0: f64| (c0 - c2 * w * w).powi(2) + (c1 * w).powi(2);
    let r = match shape {
        Shape::Bell => m2(1.0, a / q, 1.0) / m2(1.0, 1.0 / (a * q), 1.0),
        Shape::LowShelf => a * a * m2(1.0, a.sqrt() / q, a) / m2(a, a.sqrt() / q, 1.0),
        Shape::HighShelf => a * a * m2(a, a.sqrt() / q, 1.0) / m2(1.0, a.sqrt() / q, a),
        Shape::Notch => m2(1.0, 0.0, 1.0) / m2(1.0, 1.0 / q, 1.0),
        Shape::BandPass => (w / q).powi(2) / m2(1.0, 1.0 / q, 1.0),
    };
    10.0 * r.max(1e-300).log10()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::warped;

    #[test]
    fn every_shape_is_its_prototype_pre_warped() {
        let rate = 48000.0;
        for shape in [Shape::Bell, Shape::LowShelf, Shape::HighShelf, Shape::Notch, Shape::BandPass] {
            for (hz, q, g) in [(100.0, 0.7, 12.0), (1000.0, 4.0, -9.0), (8000.0, 1.4, 6.0), (40.0, 0.3, -15.0)] {
                let c = section(shape, hz, q, g, rate);
                for f in [20.0, 63.0, 250.0, 1000.0, 4000.0, 12500.0, 20000.0] {
                    let want = analogue_db(shape, warped(f, hz, rate) / hz, q, g);
                    let got = c.db(f, rate);
                    if want > -100.0 {
                        assert!((got - want).abs() < 1e-6, "{shape:?} {hz} Hz Q {q} {g} dB at {f}: {got} vs {want}");
                    }
                }
            }
        }
    }

    #[test]
    fn centres_and_widths() {
        let rate = 48000.0;
        assert!((section(Shape::Bell, 1000.0, 2.0, 12.0, rate).db(1000.0, rate) - 12.0).abs() < 1e-9);
        assert!((section(Shape::BandPass, 1000.0, 2.0, 0.0, rate).db(1000.0, rate)).abs() < 1e-9);
        assert!(section(Shape::Notch, 1000.0, 2.0, 0.0, rate).db(1000.0, rate) < -200.0);
        // one octave wide: Q √2
        assert!((q_of_width(1.0) - 2f64.sqrt()).abs() < 1e-12);
    }
}

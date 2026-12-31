// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Equaliser sections: bell, low and high shelf (the M462 family's `eq.rs` sections, the RBJ (Robert Bristow-Johnson) audio equaliser cookbook, in f64 with a
//! Q on the shelves too), and the resonant band pass and notch of the variable filter.
//!
//! Each is also given as its analogue prototype's magnitude, for the known-answer tests: a bilinear design prewarped at
//! its centre equals its prototype at [`crate::prototype::warped`] frequency.

use crate::biquad::Coefficients;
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
    /// the resonant band pass, 0 decibels at its centre (gain unused)
    BandPass,
}

/// Gives the Q of a section whose −3 decibels points (bell: half-gain points) are `octaves` octaves apart.
/// Why: the faces set widths in octaves, the sections take Q.
pub fn quality_of_width(octaves: f64) -> f64 {
    let width_ratio = 2f64.powf(octaves.max(0.01));
    width_ratio.sqrt() / (width_ratio - 1.0)
}

/// Gives the section of `shape` at `centre_hertz`, Q `quality` (the shelves: the Q of their mid-slope), `gain_decibels`, prewarped at `centre_hertz`.
///
/// Why: the M462 family's bells and shelves, used by the parametric and graphic equalisers. The RBJ forms are the
/// bilinear transforms (prewarped at the centre) of the analogue prototypes in [`analogue_decibels`].
pub fn section(shape: Shape, centre_hertz: f64, quality: f64, gain_decibels: f64, rate: f64) -> Coefficients {
    let amplitude = 10f64.powf(gain_decibels / 40.0);
    let angle = 2.0 * PI * centre_hertz.clamp(1.0, rate * 0.49) / rate;
    let (sine, cosine) = angle.sin_cos();
    let alpha = sine / (2.0 * quality.max(0.05));
    match shape {
        Shape::Bell => Coefficients::new(1.0 + alpha * amplitude, -2.0 * cosine, 1.0 - alpha * amplitude, 1.0 + alpha / amplitude, -2.0 * cosine, 1.0 - alpha / amplitude),
        Shape::Notch => Coefficients::new(1.0, -2.0 * cosine, 1.0, 1.0 + alpha, -2.0 * cosine, 1.0 - alpha),
        Shape::BandPass => Coefficients::new(alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cosine, 1.0 - alpha),
        Shape::LowShelf | Shape::HighShelf => {
            let shelf_term = 2.0 * amplitude.sqrt() * alpha;
            if shape == Shape::LowShelf {
                Coefficients::new(
                    amplitude * ((amplitude + 1.0) - (amplitude - 1.0) * cosine + shelf_term),
                    2.0 * amplitude * ((amplitude - 1.0) - (amplitude + 1.0) * cosine),
                    amplitude * ((amplitude + 1.0) - (amplitude - 1.0) * cosine - shelf_term),
                    (amplitude + 1.0) + (amplitude - 1.0) * cosine + shelf_term,
                    -2.0 * ((amplitude - 1.0) + (amplitude + 1.0) * cosine),
                    (amplitude + 1.0) + (amplitude - 1.0) * cosine - shelf_term,
                )
            } else {
                Coefficients::new(
                    amplitude * ((amplitude + 1.0) + (amplitude - 1.0) * cosine + shelf_term),
                    -2.0 * amplitude * ((amplitude - 1.0) + (amplitude + 1.0) * cosine),
                    amplitude * ((amplitude + 1.0) + (amplitude - 1.0) * cosine - shelf_term),
                    (amplitude + 1.0) - (amplitude - 1.0) * cosine + shelf_term,
                    2.0 * ((amplitude - 1.0) - (amplitude + 1.0) * cosine),
                    (amplitude + 1.0) - (amplitude - 1.0) * cosine - shelf_term,
                )
            }
        }
    }
}

/// Gives the section of `shape` as [`section`] does, magnitude-matched to its prototype up to Nyquist
/// ([`crate::matched`]); the bilinear section when it cannot be matched (a centre above 0.9 · Nyquist).
///
/// Why: a bell or shelf at 10 kilohertz and up keeps its width and gain at 48 kilohertz (no "cramping"), so a 32-band equaliser
/// sums to its analytic response across the band (#125, #126).
pub fn section_matched(shape: Shape, centre_hertz: f64, requested_quality: f64, gain_decibels: f64, rate: f64) -> Coefficients {
    let gainful = matches!(shape, Shape::Bell | Shape::LowShelf | Shape::HighShelf);
    if gainful && gain_decibels.abs() < 1e-6 {
        return Coefficients::UNITY;
    }
    let centre_angle = 2.0 * PI * centre_hertz.clamp(1.0, rate * 0.49) / rate;
    let amplitude = 10f64.powf(gain_decibels / 40.0);
    let quality = requested_quality.max(0.05);
    let (pole_angle, pole_quality) = match shape {
        Shape::Bell => (centre_angle, quality * amplitude),
        Shape::LowShelf => (centre_angle / amplitude.sqrt(), quality),
        Shape::HighShelf => (centre_angle * amplitude.sqrt(), quality),
        Shape::Notch | Shape::BandPass => (centre_angle, quality),
    };
    let squared_magnitude = |angle: f64| 10f64.powf(analogue_decibels(shape, angle / centre_angle, quality, gain_decibels) / 10.0);
    matched::second(pole_angle, pole_quality, squared_magnitude, centre_angle).unwrap_or_else(|| section(shape, centre_hertz, quality, gain_decibels, rate))
}

/// Gives the magnitude in decibels of the analogue prototype of a section at `normalised_frequency` = frequency / centre:
/// bell (s² + s·A/Q + 1) / (s² + s/(A·Q) + 1); low shelf A·(s² + √A/Q s + A) / (A s² + √A/Q s + 1);
/// high shelf A·(A s² + √A/Q s + 1) / (s² + √A/Q s + A); notch (s² + 1) / (s² + s/Q + 1);
/// band pass (s/Q) / (s² + s/Q + 1).
///
/// Why: the known answer, from the prototypes as the cookbook states them, not from the digital coefficients.
pub fn analogue_decibels(shape: Shape, normalised_frequency: f64, quality: f64, gain_decibels: f64) -> f64 {
    let amplitude = 10f64.powf(gain_decibels / 40.0);
    // |c2 (jw)² + c1 jw + c0|²
    let squared_magnitude_of = |coefficient_2: f64, coefficient_1: f64, coefficient_0: f64| (coefficient_0 - coefficient_2 * normalised_frequency * normalised_frequency).powi(2) + (coefficient_1 * normalised_frequency).powi(2);
    let power_ratio = match shape {
        Shape::Bell => squared_magnitude_of(1.0, amplitude / quality, 1.0) / squared_magnitude_of(1.0, 1.0 / (amplitude * quality), 1.0),
        Shape::LowShelf => amplitude * amplitude * squared_magnitude_of(1.0, amplitude.sqrt() / quality, amplitude) / squared_magnitude_of(amplitude, amplitude.sqrt() / quality, 1.0),
        Shape::HighShelf => amplitude * amplitude * squared_magnitude_of(amplitude, amplitude.sqrt() / quality, 1.0) / squared_magnitude_of(1.0, amplitude.sqrt() / quality, amplitude),
        Shape::Notch => squared_magnitude_of(1.0, 0.0, 1.0) / squared_magnitude_of(1.0, 1.0 / quality, 1.0),
        Shape::BandPass => (normalised_frequency / quality).powi(2) / squared_magnitude_of(1.0, 1.0 / quality, 1.0),
    };
    10.0 * power_ratio.max(1e-300).log10()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prototype::warped;

    #[test]
    fn every_shape_is_its_prototype_prewarped() {
        let rate = 48000.0;
        for shape in [Shape::Bell, Shape::LowShelf, Shape::HighShelf, Shape::Notch, Shape::BandPass] {
            for (centre_hertz, quality, gain_decibels) in [(100.0, 0.7, 12.0), (1000.0, 4.0, -9.0), (8000.0, 1.4, 6.0), (40.0, 0.3, -15.0)] {
                let section_coefficients = section(shape, centre_hertz, quality, gain_decibels, rate);
                for frequency_hertz in [20.0, 63.0, 250.0, 1000.0, 4000.0, 12500.0, 20000.0] {
                    let want = analogue_decibels(shape, warped(frequency_hertz, centre_hertz, rate) / centre_hertz, quality, gain_decibels);
                    let got = section_coefficients.decibels(frequency_hertz, rate);
                    if want > -100.0 {
                        assert!((got - want).abs() < 1e-6, "{shape:?} {centre_hertz} Hz Q {quality} {gain_decibels} dB at {frequency_hertz}: {got} vs {want}");
                    }
                }
            }
        }
    }

    #[test]
    fn centres_and_widths() {
        let rate = 48000.0;
        assert!((section(Shape::Bell, 1000.0, 2.0, 12.0, rate).decibels(1000.0, rate) - 12.0).abs() < 1e-9);
        assert!((section(Shape::BandPass, 1000.0, 2.0, 0.0, rate).decibels(1000.0, rate)).abs() < 1e-9);
        assert!(section(Shape::Notch, 1000.0, 2.0, 0.0, rate).decibels(1000.0, rate) < -200.0);
        // one octave wide: Q √2
        assert!((quality_of_width(1.0) - 2f64.sqrt()).abs() < 1e-12);
    }
}

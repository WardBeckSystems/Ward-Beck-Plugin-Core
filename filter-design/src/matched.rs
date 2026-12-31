// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Magnitude-matched sections: the analogue prototype's response held up to Nyquist.
//!
//! The bilinear transform squeezes the whole analogue axis into 0 … rate / 2: a corner at 12.5 kilohertz at 48 kilohertz comes out
//! several decibels off its prototype an octave away (the "cramping" of a high equaliser). Here the poles are the prototype's own,
//! mapped by z = e^(sT) (impulse invariance), and the numerator is fitted so that the magnitude equals the prototype's
//! at DC, at Nyquist and at the section's own frequency (the method of M. Vicanek, "Matched Second Order Digital
//! Filters", 2016, applied to any second-order prototype).
//!
//! The fit works on |N(e^jω)|² = B0·φ0 + B1·φ1 + B2·φ2, with φ1 = sin²(ω/2), φ0 = 1 − φ1, φ2 = 4·φ0·φ1 and
//! B0 = (b0+b1+b2)², B1 = (b0−b1+b2)², B2 = −4·b0·b2 (the same form for the denominator, A0 A1 A2).
//!
//! Not for crossovers: matched low and high passes no longer sum to an all-pass (the bilinear ones do, exactly).

use crate::biquad::Coefficients;
use std::f64::consts::PI;

/// Gives (φ0, φ1, φ2) at `angle` radians per sample. Why: the fit's basis.
fn phis(angle: f64) -> (f64, f64, f64) {
    let basis_1 = (angle / 2.0).sin().powi(2);
    let basis_0 = 1.0 - basis_1;
    (basis_0, basis_1, 4.0 * basis_0 * basis_1)
}

/// The highest section frequency matched (radians per sample); above it the pole would alias. Why: [`second`] gives None there.
pub const MAXIMUM_ANGLE: f64 = 0.9 * PI;

/// Gives the matched second-order section whose poles are those of s² + s·w0/q + w0² (w0 in radians per sample, `pole_angle`), its
/// numerator fitted to the prototype's squared magnitude `squared_magnitude` (a function of the analogue frequency, radians per sample) at
/// DC, Nyquist and `match_angle`. None when the poles are above [`MAXIMUM_ANGLE`] or the fit has no real numerator (the caller falls
/// back to the bilinear section).
///
/// Why: one fit for every shape (low and high pass sections, band pass, notch, bell, shelves).
pub fn second(pole_angle: f64, quality: f64, squared_magnitude: impl Fn(f64) -> f64, match_angle: f64) -> Option<Coefficients> {
    if !(pole_angle > 0.0 && pole_angle < MAXIMUM_ANGLE && quality > 0.0) {
        return None;
    }
    let zeta = 1.0 / (2.0 * quality);
    let pole_radius = (-zeta * pole_angle).exp();
    let a1 = if zeta < 1.0 { -2.0 * pole_radius * (pole_angle * (1.0 - zeta * zeta).sqrt()).cos() } else { -2.0 * pole_radius * (pole_angle * (zeta * zeta - 1.0).sqrt()).cosh() };
    fit(a1, pole_radius * pole_radius, squared_magnitude, match_angle)
}

/// Gives the section with denominator 1 + a1 z⁻¹ + a2 z⁻² and the numerator (three taps) whose squared magnitude puts
/// the whole section on `squared_magnitude` at DC (direct current, 0 hertz), Nyquist and `match_angle`. None when no real numerator does. Why: [`second`] and [`first`].
fn fit(a1: f64, a2: f64, squared_magnitude: impl Fn(f64) -> f64, match_angle: f64) -> Option<Coefficients> {
    let (denominator_weight_0, denominator_weight_1, denominator_weight_2) = ((1.0 + a1 + a2).powi(2), (1.0 - a1 + a2).powi(2), -4.0 * a2);
    let denominator_squared = |angle: f64| {
        let (basis_0, basis_1, basis_2) = phis(angle);
        denominator_weight_0 * basis_0 + denominator_weight_1 * basis_1 + denominator_weight_2 * basis_2
    };
    let match_angle = match_angle.clamp(1e-6, MAXIMUM_ANGLE);
    let numerator_weight_0 = squared_magnitude(0.0) * denominator_weight_0;
    let numerator_weight_1 = squared_magnitude(PI) * denominator_weight_1;
    let (basis_0, basis_1, basis_2) = phis(match_angle);
    let numerator_weight_2 = (squared_magnitude(match_angle) * denominator_squared(match_angle) - numerator_weight_0 * basis_0 - numerator_weight_1 * basis_1) / basis_2;
    if !(numerator_weight_0 >= 0.0 && numerator_weight_1 >= 0.0 && numerator_weight_2.is_finite()) {
        return None;
    }
    let (root_0, root_1) = (numerator_weight_0.sqrt(), numerator_weight_1.sqrt());
    let half_sum = (root_0 + root_1) / 2.0;
    let numerator_1 = (root_0 - root_1) / 2.0;
    let discriminant = half_sum * half_sum + numerator_weight_2;
    if discriminant < -1e-9 * (half_sum * half_sum).max(1e-30) {
        return None;
    }
    let numerator_0 = (half_sum + discriminant.max(0.0).sqrt()) / 2.0;
    Some(Coefficients { numerator: [numerator_0, numerator_1, half_sum - numerator_0], denominator: [a1, a2] })
}

/// Gives the matched second-order high pass: poles as [`second`], the numerator b0·(1 − z⁻¹)² (the prototype's
/// double zero at DC kept), b0 fitted to `squared_magnitude` at `match_angle`. Why: a free numerator keeps only one zero at DC, and the
/// stopband falls at 6 decibels per octave instead of 12.
pub fn second_highpass(pole_angle: f64, quality: f64, squared_magnitude: impl Fn(f64) -> f64, match_angle: f64) -> Option<Coefficients> {
    let poles_only = second(pole_angle, quality, |_| 1.0, match_angle)?; // the poles only
    let (denominator_weight_0, denominator_weight_1, denominator_weight_2) = ((1.0 + poles_only.denominator[0] + poles_only.denominator[1]).powi(2), (1.0 - poles_only.denominator[0] + poles_only.denominator[1]).powi(2), -4.0 * poles_only.denominator[1]);
    let match_angle = match_angle.clamp(1e-6, MAXIMUM_ANGLE);
    let (basis_0, basis_1, basis_2) = phis(match_angle);
    let numerator_gain = (squared_magnitude(match_angle) * (denominator_weight_0 * basis_0 + denominator_weight_1 * basis_1 + denominator_weight_2 * basis_2)).sqrt() / (4.0 * basis_1);
    Some(Coefficients { numerator: [numerator_gain, -2.0 * numerator_gain, numerator_gain], denominator: poles_only.denominator })
}

/// Gives the section for the prototype's real pole at s = −a (a in radians per sample, `pole_angle`): the pole mapped by z = e^(−a), with a
/// three-tap numerator fitted to `squared_magnitude` at DC, `match_angle` (normally `pole_angle`, the corner) and Nyquist. None above [`MAXIMUM_ANGLE`].
///
/// Why: the real pole of an odd-order prototype (and both of a Linkwitz-Riley 12 decibels per octave); a two-tap numerator left it
/// over 1 decibel off two octaves above a 2 kilohertz corner at 48 kilohertz.
pub fn first(pole_angle: f64, squared_magnitude: impl Fn(f64) -> f64, match_angle: f64) -> Option<Coefficients> {
    if !(pole_angle > 0.0 && pole_angle < MAXIMUM_ANGLE) {
        return None;
    }
    fit(-(-pole_angle).exp(), 0.0, squared_magnitude, match_angle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fit_basis_is_the_magnitude() {
        // |N|² from the basis equals |N|² straight, for an arbitrary numerator
        let numerator: [f64; 3] = [0.3, -0.7, 0.2];
        for angle in [0.1, 1.0, 2.5, 3.1] {
            let (basis_0, basis_1, basis_2) = phis(angle);
            let basis = (numerator[0] + numerator[1] + numerator[2]).powi(2) * basis_0 + (numerator[0] - numerator[1] + numerator[2]).powi(2) * basis_1 - 4.0 * numerator[0] * numerator[2] * basis_2;
            let real = numerator[0] + numerator[1] * angle.cos() + numerator[2] * (2.0 * angle).cos();
            let imaginary = numerator[1] * angle.sin() + numerator[2] * (2.0 * angle).sin();
            assert!((basis - (real * real + imaginary * imaginary)).abs() < 1e-12);
        }
    }

    #[test]
    fn a_matched_low_pass_meets_its_prototype_at_the_three_points() {
        let (pole_angle, quality) = (2.0 * PI * 15000.0 / 48000.0, std::f64::consts::FRAC_1_SQRT_2);
        let squared_magnitude = |angle: f64| pole_angle.powi(4) / ((pole_angle * pole_angle - angle * angle).powi(2) + (angle * pole_angle / quality).powi(2));
        let section = second(pole_angle, quality, squared_magnitude, pole_angle).unwrap();
        for angle in [1e-4, pole_angle, PI] {
            let got = section.decibels(angle * 48000.0 / (2.0 * PI), 48000.0);
            assert!((got - 10.0 * squared_magnitude(angle).log10()).abs() < 1e-6, "{angle}: {got}");
        }
    }

    #[test]
    fn a_matched_first_order_meets_its_prototype_at_the_three_points() {
        let pole_angle = 2.0 * PI * 9000.0 / 48000.0;
        for high_pass in [false, true] {
            let squared_magnitude = |angle: f64| if high_pass { angle * angle / (pole_angle * pole_angle + angle * angle) } else { pole_angle * pole_angle / (pole_angle * pole_angle + angle * angle) };
            let section = first(pole_angle, squared_magnitude, pole_angle).unwrap();
            // the high pass's DC point is its zero: −∞ both
            if high_pass {
                assert!(section.numerator.iter().sum::<f64>().abs() < 1e-12);
            }
            for angle in if high_pass { vec![pole_angle, PI] } else { vec![1e-4, pole_angle, PI] } {
                let got = section.decibels(angle * 48000.0 / (2.0 * PI), 48000.0);
                assert!((got - 10.0 * squared_magnitude(angle).log10()).abs() < 1e-6, "hp {high_pass} {angle}: {got}");
            }
        }
    }
}

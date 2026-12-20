// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The analogue prototypes (Butterworth, Bessel, Linkwitz-Riley, orders 1 … 8) and their digital sections.
//!
//! A prototype is a low pass normalised to 1 radian per second: Butterworth and Bessel −3 decibels there, Linkwitz-Riley −6 decibels (a
//! Butterworth of half the order, squared). The high pass is the same poles through s → 1/s, the all-pass the same
//! poles over their mirror. Each pole pair becomes one second-order section, a real pole one first-order section, by
//! the bilinear transform prewarped at the corner: the corner lands on its frequency at any rate (as the M464's
//! `filter.rs`).
//!
//! Two ways to the same response, kept apart on purpose: [`poles`] (roots, for the sections) and [`lowpass_decibels`] (the
//! closed forms and the Bessel polynomial itself, for the tests).

use crate::biquad::Coef;
use crate::matched;
use std::f64::consts::PI;

/// The alignment of a filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// maximally flat; −3 decibels at the corner
    Butterworth,
    /// maximally flat delay (the cleanest step); −3 decibels at the corner
    Bessel,
    /// a Butterworth squared: −6 decibels at the corner, so that a low and a high pass sum flat (crossovers)
    LinkwitzRiley,
}

impl Family {
    /// The short name the API (Application Programming Interface) and the face use. Why: settings are JSON (JavaScript Object Notation) words.
    pub fn word(self) -> &'static str {
        match self {
            Family::Butterworth => "bw",
            Family::Bessel => "bes",
            Family::LinkwitzRiley => "lr",
        }
    }
    /// Reads a short name. Why: the inverse of [`Family::word`].
    pub fn from_word(word: &str) -> Option<Family> {
        match word {
            "bw" => Some(Family::Butterworth),
            "bes" => Some(Family::Bessel),
            "lr" => Some(Family::LinkwitzRiley),
            _ => None,
        }
    }
    /// Gives the order that `slope_decibels` (6 … 48) asks for: one order a 6 decibels per octave, a Linkwitz-Riley rounded up to even.
    /// Why: the faces set the slope, the designs need the order.
    pub fn order(self, slope_decibels: u32) -> usize {
        let order = (slope_decibels.clamp(6, 48) as usize).div_ceil(6);
        if self == Family::LinkwitzRiley {
            order.div_ceil(2) * 2
        } else {
            order
        }
    }
}

/// A complex number. Why: the poles; no dependency for so little.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Complex {
    pub real: f64,
    pub imaginary: f64,
}

impl Complex {
    fn multiply(self, other: Complex) -> Complex {
        Complex { real: self.real * other.real - self.imaginary * other.imaginary, imaginary: self.real * other.imaginary + self.imaginary * other.real }
    }
    fn subtract(self, other: Complex) -> Complex {
        Complex { real: self.real - other.real, imaginary: self.imaginary - other.imaginary }
    }
    fn divide(self, other: Complex) -> Complex {
        let denominator = other.real * other.real + other.imaginary * other.imaginary;
        Complex { real: (self.real * other.real + self.imaginary * other.imaginary) / denominator, imaginary: (self.imaginary * other.real - self.real * other.imaginary) / denominator }
    }
    fn magnitude(self) -> f64 {
        self.real.hypot(self.imaginary)
    }
}

/// Gives the coefficients of the reverse Bessel polynomial θn, lowest power first: a_k = (2n−k)! / (2^(n−k) k! (n−k)!).
/// Why: the Bessel prototype is a0 / θn(s).
pub fn bessel_polynomial(order: usize) -> Vec<f64> {
    let factorial = |value: usize| (1..=value).map(|factor| factor as f64).product::<f64>();
    (0..=order).map(|power| factorial(2 * order - power) / (2f64.powi((order - power) as i32) * factorial(power) * factorial(order - power))).collect()
}

/// Gives |a0 / θn(jw)|². Why: the Bessel magnitude straight from the polynomial.
fn bessel_squared_magnitude(coefficients: &[f64], angular_frequency: f64) -> f64 {
    // θ(jw): even powers real (with sign (−1)^(k/2)), odd powers imaginary
    let (mut real, mut imaginary) = (0.0, 0.0);
    for (power, coefficient) in coefficients.iter().enumerate() {
        let term = coefficient * angular_frequency.powi(power as i32);
        match power % 4 {
            0 => real += term,
            1 => imaginary += term,
            2 => real -= term,
            _ => imaginary -= term,
        }
    }
    coefficients[0] * coefficients[0] / (real * real + imaginary * imaginary)
}

/// Gives the frequency (radians per second) where the unnormalised Bessel polynomial of order `order` is 3 decibels down (bisection).
/// Why: the Bessel family is normalised to −3 decibels at the corner, as the Butterworth.
pub fn bessel_half_power_frequency(order: usize) -> f64 {
    let polynomial = bessel_polynomial(order);
    let (mut low, mut high) = (1e-3, 100.0);
    for _ in 0..200 {
        let mid = (low * high as f64).sqrt();
        if bessel_squared_magnitude(&polynomial, mid) > 0.5 {
            low = mid;
        } else {
            high = mid;
        }
    }
    (low * high).sqrt()
}

/// Gives the roots of a monic-able polynomial (lowest power first) by Durand-Kerner. Why: the Bessel poles.
fn roots(polynomial: &[f64]) -> Vec<Complex> {
    let degree = polynomial.len() - 1;
    let lead = polynomial[degree];
    let evaluate = |point: Complex| polynomial.iter().rev().fold(Complex { real: 0.0, imaginary: 0.0 }, |accumulator, coefficient| accumulator.multiply(point).subtract(Complex { real: -coefficient / lead, imaginary: 0.0 }));
    let radius = (polynomial[0] / lead).abs().powf(1.0 / degree as f64);
    let mut estimates: Vec<Complex> = (0..degree)
        .map(|root_index| {
            let angle = 2.0 * PI * root_index as f64 / degree as f64 + 0.4;
            Complex { real: radius * angle.cos(), imaginary: radius * angle.sin() }
        })
        .collect();
    for _ in 0..500 {
        for root_index in 0..degree {
            let mut product = Complex { real: 1.0, imaginary: 0.0 };
            for other_index in 0..degree {
                if root_index != other_index {
                    product = product.multiply(estimates[root_index].subtract(estimates[other_index]));
                }
            }
            estimates[root_index] = estimates[root_index].subtract(evaluate(estimates[root_index]).divide(product));
        }
    }
    estimates
}

/// Gives the poles of the low-pass prototype of `family`, order `requested_order` (1 … 16, a Bessel 1 … 8; a Linkwitz-Riley's
/// even), normalised as the module says (Butterworth / Bessel −3 decibels at 1 radian per second, Linkwitz-Riley −6 decibels). Why: each pair
/// becomes a section; the M418 Crossover's ways go to 96 decibels per octave (order 16).
pub fn poles(family: Family, requested_order: usize) -> Vec<Complex> {
    let order = requested_order.clamp(1, if family == Family::Bessel { 8 } else { 16 });
    let butterworth = |butterworth_order: usize| -> Vec<Complex> {
        (1..=butterworth_order)
            .map(|pole_index| {
                let angle = PI * (2 * pole_index + butterworth_order - 1) as f64 / (2 * butterworth_order) as f64;
                Complex { real: angle.cos(), imaginary: angle.sin() }
            })
            .collect()
    };
    match family {
        Family::Butterworth => butterworth(order),
        Family::LinkwitzRiley => {
            let half = butterworth((order / 2).max(1));
            half.iter().chain(half.iter()).copied().collect()
        }
        Family::Bessel => {
            let half_power_frequency = bessel_half_power_frequency(order);
            roots(&bessel_polynomial(order)).into_iter().map(|root| Complex { real: root.real / half_power_frequency, imaginary: root.imaginary / half_power_frequency }).collect()
        }
    }
}

/// Gives the magnitude in decibels of the low-pass prototype at `angular_frequency` (radians per second, the corner at 1), from the closed forms
/// (Butterworth 1 / (1 + w^2n), Linkwitz-Riley its half-order square) and the Bessel polynomial.
/// Why: the reference the known-answer tests hold the sections to, worked out without the poles.
pub fn lowpass_decibels(family: Family, order: usize, angular_frequency: f64) -> f64 {
    match family {
        Family::Butterworth => -10.0 * (1.0 + angular_frequency.powi(2 * order as i32)).log10(),
        Family::LinkwitzRiley => -20.0 * (1.0 + angular_frequency.powi(order as i32)).log10(),
        Family::Bessel => 10.0 * bessel_squared_magnitude(&bessel_polynomial(order), angular_frequency * bessel_half_power_frequency(order)).log10(),
    }
}

/// The old name of `lowpass_decibels`, kept as an alias.
/// Why: XTM.WBSps.ca/Variable-Filter.WBSps.ca (another repository) still calls it; it goes when that caller is renamed (COORDINATED.md).
#[inline]
pub fn lowpass_db(family: Family, order: usize, angular_frequency: f64) -> f64 {
    lowpass_decibels(family, order, angular_frequency)
}

/// What a set of prototype poles becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    LowPass,
    HighPass,
    AllPass,
}

/// Gives the pole pairs as (ω0, Q) and the real poles as (ω0, 0), each once. Why: one section each.
pub fn sections_of(poles: &[Complex]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for pole in poles {
        if pole.imaginary > 1e-9 {
            let natural_frequency = pole.magnitude();
            out.push((natural_frequency, natural_frequency / (-2.0 * pole.real)));
        } else if pole.imaginary.abs() <= 1e-9 {
            out.push((-pole.real, 0.0));
        }
    }
    out
}

/// Gives the bilinear constant for corner `corner_hertz` at `rate`: K = tan(π f / rate), the corner kept below 0.49 rate.
/// Why: every section of one design shares it, so the whole design is prewarped at its corner.
pub fn k_of(corner_hertz: f64, rate: f64) -> f64 {
    (PI * corner_hertz.clamp(1.0, rate * 0.49) / rate).tan()
}

/// Gives the digital section of prototype section (ω0, Q) (Q 0: a real pole at −ω0) as `kind`, with bilinear constant
/// `bilinear_constant` (see [`k_of`]). Why: the bilinear transform s → (1/K)(z−1)/(z+1), written out per section.
pub fn section(natural_frequency: f64, quality: f64, kind: Kind, bilinear_constant: f64) -> Coef {
    if quality == 0.0 {
        // a / (s + a); high pass s / (s + 1/a); all-pass (a − s) / (a + s)
        let pole = if kind == Kind::HighPass { 1.0 / natural_frequency } else { natural_frequency };
        let scaled = pole * bilinear_constant;
        return match kind {
            Kind::LowPass => Coef::new(scaled, scaled, 0.0, 1.0 + scaled, scaled - 1.0, 0.0),
            Kind::HighPass => Coef::new(1.0, -1.0, 0.0, 1.0 + scaled, scaled - 1.0, 0.0),
            Kind::AllPass => Coef::new(scaled - 1.0, scaled + 1.0, 0.0, 1.0 + scaled, scaled - 1.0, 0.0),
        };
    }
    let frequency = if kind == Kind::HighPass { 1.0 / natural_frequency } else { natural_frequency };
    let scaled = frequency * bilinear_constant;
    let (a0, a1, a2) = (1.0 + scaled / quality + scaled * scaled, 2.0 * (scaled * scaled - 1.0), 1.0 - scaled / quality + scaled * scaled);
    match kind {
        Kind::LowPass => Coef::new(scaled * scaled, 2.0 * scaled * scaled, scaled * scaled, a0, a1, a2),
        Kind::HighPass => Coef::new(1.0, -2.0, 1.0, a0, a1, a2),
        Kind::AllPass => Coef::new(a2, a1, a0, a0, a1, a2),
    }
}

/// Gives the sections of `family`, order `order`, as `kind` with its corner at `corner_hertz`. Why: the variable filter and the
/// crossover's ways.
pub fn design(family: Family, order: usize, kind: Kind, corner_hertz: f64, rate: f64) -> Vec<Coef> {
    let bilinear_constant = k_of(corner_hertz, rate);
    sections_of(&poles(family, order)).into_iter().map(|(natural_frequency, quality)| section(natural_frequency, quality, kind, bilinear_constant)).collect()
}

/// Gives the sections of `family`, order `order`, as `kind` with its corner at `corner_hertz`, magnitude-matched to the prototype up
/// to Nyquist ([`crate::matched`]); a section too high to match, and the all-pass, are bilinear.
///
/// Why: a high cut at 12.5 kilohertz must read as its prototype at 16 and 20 kilohertz too (the known answer of #124); the bilinear
/// design is several decibels off there at 48 kilohertz.
pub fn design_matched(family: Family, order: usize, kind: Kind, corner_hertz: f64, rate: f64) -> Vec<Coef> {
    if kind == Kind::AllPass {
        return design(family, order, kind, corner_hertz, rate);
    }
    let corner_angle = 2.0 * PI * corner_hertz.clamp(1.0, rate * 0.49) / rate;
    let bilinear_constant = k_of(corner_hertz, rate);
    sections_of(&poles(family, order))
        .into_iter()
        .map(|(natural_frequency, quality)| {
            let high_pass = kind == Kind::HighPass;
            let pole_angle = if high_pass { corner_angle / natural_frequency } else { corner_angle * natural_frequency };
            let matched_section = if quality == 0.0 {
                if high_pass {
                    matched::first(pole_angle, |angle| angle * angle / (pole_angle * pole_angle + angle * angle), pole_angle)
                } else {
                    matched::first(pole_angle, |angle| pole_angle * pole_angle / (pole_angle * pole_angle + angle * angle), pole_angle)
                }
            } else {
                let denominator = move |angle: f64| (pole_angle * pole_angle - angle * angle).powi(2) + (angle * pole_angle / quality).powi(2);
                if high_pass {
                    matched::second_highpass(pole_angle, quality, |angle| angle.powi(4) / denominator(angle), pole_angle)
                } else {
                    matched::second(pole_angle, quality, |angle| pole_angle.powi(4) / denominator(angle), pole_angle)
                }
            };
            matched_section.unwrap_or_else(|| section(natural_frequency, quality, kind, bilinear_constant))
        })
        .collect()
}

/// Gives the frequency at which the analogue prototype has the response that the bilinear design has at `frequency_hertz`:
/// corner · tan(π frequency / rate) / tan(π corner / rate). Why: the exact known answer of a prewarped design at every frequency.
pub fn warped(frequency_hertz: f64, corner_hertz: f64, rate: f64) -> f64 {
    corner_hertz * (PI * frequency_hertz / rate).tan() / k_of(corner_hertz, rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The magnitude of the prototype from its poles. Why: the poles must give the closed forms.
    fn from_poles(poles: &[Complex], angular_frequency: f64) -> f64 {
        let point_on_axis = Complex { real: 0.0, imaginary: angular_frequency };
        let numerator: f64 = poles.iter().map(|pole| pole.magnitude()).product();
        let denominator: f64 = poles.iter().map(|pole| point_on_axis.subtract(*pole).magnitude()).product();
        20.0 * (numerator / denominator).log10()
    }

    #[test]
    fn the_poles_give_the_closed_forms() {
        for family in [Family::Butterworth, Family::Bessel, Family::LinkwitzRiley] {
            for order in 1..=8 {
                if family == Family::LinkwitzRiley && order % 2 == 1 {
                    continue;
                }
                let found_poles = poles(family, order);
                assert_eq!(found_poles.len(), order);
                assert!(found_poles.iter().all(|pole| pole.real < 0.0), "{family:?} {order} stable");
                for angular_frequency in [0.1, 0.5, 1.0, 2.0, 5.0] {
                    let (from_poles_decibels, closed_form_decibels) = (from_poles(&found_poles, angular_frequency), lowpass_decibels(family, order, angular_frequency));
                    assert!((from_poles_decibels - closed_form_decibels).abs() < 1e-6, "{family:?} {order} at {angular_frequency}: {from_poles_decibels} vs {closed_form_decibels}");
                }
            }
        }
    }

    #[test]
    fn corners() {
        for order in 1..=8 {
            assert!((lowpass_decibels(Family::Butterworth, order, 1.0) + 3.0103).abs() < 1e-3);
            assert!((lowpass_decibels(Family::Bessel, order, 1.0) + 3.0103).abs() < 1e-3);
        }
        for order in [2, 4, 6, 8] {
            assert!((lowpass_decibels(Family::LinkwitzRiley, order, 1.0) + 6.0206).abs() < 1e-3);
        }
        // the Bessel polynomial of order 3: s³ + 6s² + 15s + 15
        assert_eq!(bessel_polynomial(3), vec![15.0, 15.0, 6.0, 1.0]);
        // the textbook −3 decibels frequency of the 2nd-order Bessel: 1.3617 radians per second (unnormalised)
        assert!((bessel_half_power_frequency(2) - 1.3617).abs() < 1e-3);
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

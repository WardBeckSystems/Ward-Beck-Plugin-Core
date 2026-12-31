// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The McCurdy Radio filters (user, 2026-12-19: "call them filters"): three McCurdy equalisers as inserts, each under a
//! free Ward-Beck model number, the McCurdy model kept on its face as homage.
//!
//! - M462N and M462D: the McCurdy EQ155 (the EQ155A navy face, the EQ155D woodgrain face): one DSP (Digital Signal
//!   Processing), two faces. Built to the response curves of the EQ155 sheet (2027/McCurdy Radio, p132.jpg):
//!   - HF and LF are stepped switches of 11 positions: cut 15 · 12 · 9 · 6 · 3, 0, boost 2 · 4 · 6 · 8 · 10.
//!   - HF cut: 3 decibels a step at 10 kilohertz, a second-order low pass whose corner falls as the step grows (the
//!     sheet's family of roll-offs that start near 1 kilohertz and steepen).
//!   - HF boost: 2 decibels a step at 15 kilohertz, a shelf rising from about 2 kilohertz (its midpoint 5 kilohertz).
//!   - LF cut: 3 decibels a step at 100 hertz, a second-order high pass whose corner rises as the step grows.
//!   - LF boost: 2 decibels a step at 40 hertz, a shelf below about 300 hertz (its midpoint 100 hertz).
//!   - PRESENCE: a peak (or with the − switch a dip of the same shape) anywhere from 700 hertz to 5 kilohertz,
//!     continuously; its Q (quality: the centre frequency over the bandwidth) from `MIN` 0.5 to `MAX` 5; LEVEL 0 … 10
//!     decibels at the centre.
//!   - `60 Hz REJ`: a notch 40 decibels deep at 60 hertz. Its Q is fixed at 5 (12 hertz wide at −3 decibels): the sheet
//!     calls the rejection's Q variable, but the panel has no control for it, so the fixed Q is this module's choice (a
//!     narrow notch, within 1 decibel by 40 hertz and 90 hertz).
//!   - IN / OUT: a hard bypass (OUT: the audio passes untouched). The ON / OFF light is lit while powered.
//!   Each step's corner or shelf gain is solved on the digital filter at the running rate, so every step reads its
//!   printed decibels at its printed frequency (the tests hold it within ±1 decibel).
//! - M462S: the McCurdy EQ150 (silver face). Built to the EQ150 sheet (McCurdy Radio's broadcast equipment catalog of
//!   the 1970s, "EQ150 EQ151 EQ152 Solid-State Variable Equalizers": the specification table and the response curves):
//!   - HF and LF are the EQ155's 11 positions and frequencies (boost read at 15 kilohertz and 40 hertz, cut at 10
//!     kilohertz and 100 hertz), but every slope is 6 decibels an octave (first order).
//!   - PRES + 8 · 6 · 4 · 2: a resonant peak at 3 or 6 kilohertz (the `3K Hz` / `6K Hz` toggle).
//!   - MLF (mid-low frequency) + 2 · 4 · 6 · 8: a platform (a low shelf) "below 100 hz", read at 100 hertz.
//! - M462T: the McCurdy three-band filter (navy, model not visible in the photo; no sheet): HF, the mid band and LF, each
//!   11 positions, 10 · 8 · 6 · 4 · 2 cut, OFF, 2 · 4 · 6 · 8 · 10 boost. HF a shelf read at 15 kilohertz, the mid a
//!   peak at 6 kilohertz or, with its key latched, 3 kilohertz, LF a shelf read at 40 hertz (as the EQ155's boosts);
//!   the OUT / IN key.
//!
//! The settings are positions (the switches) and values (the knobs); the decibels and hertz a position means are
//! read only (accepted back and ignored, so the SDP (Session Description Protocol) control address can set them all).

use super::{flag_setting, number_setting, InsertProcessor};
use serde_json::{json, Map, Value};
use std::f64::consts::PI;

/// The decibels of the 11 positions of the EQ155's (and EQ150's) HF and LF switches, position 5 flat.
pub const SHELF_STEP_DECIBELS: [f64; 11] = [-15.0, -12.0, -9.0, -6.0, -3.0, 0.0, 2.0, 4.0, 6.0, 8.0, 10.0];
/// The decibels of the three-band filter's 11 positions, position 5 OFF.
pub const THREE_BAND_STEP_DECIBELS: [f64; 11] = [-10.0, -8.0, -6.0, -4.0, -2.0, 0.0, 2.0, 4.0, 6.0, 8.0, 10.0];
/// The EQ150's PRES knob: positions 0 … 3 PRES + 8, 6, 4, 2; 4 flat; 5 … 8 MLF + 2, 4, 6, 8.
pub const PRESENCE_KNOB_DECIBELS: [f64; 9] = [8.0, 6.0, 4.0, 2.0, 0.0, 2.0, 4.0, 6.0, 8.0];

/// Where the EQ155's steps are read (the sheet's printed frequencies), in hertz.
pub const HIGH_CUT_READ_AT: f64 = 10_000.0;
pub const HIGH_BOOST_READ_AT: f64 = 15_000.0;
pub const LOW_CUT_READ_AT: f64 = 100.0;
pub const LOW_BOOST_READ_AT: f64 = 40.0;
/// The midpoints of the boost shelves, in hertz.
const HIGH_SHELF_MIDPOINT: f64 = 5_000.0;
const LOW_SHELF_MIDPOINT: f64 = 100.0;
/// The quality of the cut filters' second-order sections (Butterworth: maximally flat).
const BUTTERWORTH_QUALITY: f64 = std::f64::consts::FRAC_1_SQRT_2;
/// The PRESENCE range: frequency 700 hertz … 5 kilohertz, Q from `MIN` to `MAX`, LEVEL up to 10 decibels.
pub const PRESENCE_LOWEST: f64 = 700.0;
pub const PRESENCE_HIGHEST: f64 = 5_000.0;
pub const QUALITY_MINIMUM: f64 = 0.5;
pub const QUALITY_MAXIMUM: f64 = 5.0;
pub const LEVEL_MOST: f64 = 10.0;
/// The `60 Hz REJ`: its frequency, its depth at the centre and its fixed Q (see the file's notes).
pub const REJECT_FREQUENCY: f64 = 60.0;
pub const REJECT_DECIBELS: f64 = -40.0;
pub const REJECT_QUALITY: f64 = 5.0;
/// The EQ150's PRES frequencies (the toggle) and their Q.
pub const PRESENCE_LOW_TOGGLE: f64 = 3_000.0;
pub const PRESENCE_HIGH_TOGGLE: f64 = 6_000.0;
const EQ150_PEAK_QUALITY: f64 = 1.2;
/// Where the EQ150's MLF platform is read: the sheet's "platform below 100 hz".
pub const MID_LOW_READ_AT: f64 = 100.0;
/// The corners of the EQ150's boost shelves that stay where they are at every step (fitted to the sheet's curves, whose
/// steps all run together away from the platform), in hertz.
const EQ150_HIGH_SHELF_CORNER: f64 = 1_700.0;
const EQ150_LOW_SHELF_CORNER: f64 = 360.0;
const EQ150_MID_LOW_CORNER: f64 = 1_270.0;
/// The three-band filter's mid band: 6 kilohertz, or 3 kilohertz with its key latched, and its Q.
const THREE_BAND_MIDDLE_QUALITY: f64 = 1.0;

/// One second-order section, normalised (the first feedback term is 1): y = b0·x + b1·x[−1] + b2·x[−2] − a1·y[−1] − a2·y[−2].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    feedforward: [f64; 3],
    feedback: [f64; 2],
}

impl Section {
    /// Passes everything untouched.
    pub const FLAT: Section = Section { feedforward: [1.0, 0.0, 0.0], feedback: [0.0, 0.0] };

    /// Normalises raw coefficients b0 b1 b2 / a0 a1 a2 by a0.
    fn normalised(feedforward: [f64; 3], feedback: [f64; 3]) -> Section {
        let scale = 1.0 / feedback[0];
        Section { feedforward: feedforward.map(|term| term * scale), feedback: [feedback[1] * scale, feedback[2] * scale] }
    }

    /// The angle of `frequency` at `rate` and the bandwidth term of quality `quality` (the Audio `EQ` Cookbook, R. Bristow-Johnson).
    fn angle_terms(rate: f64, frequency: f64, quality: f64) -> (f64, f64, f64) {
        let angle = 2.0 * PI * frequency.clamp(1.0, rate * 0.49) / rate;
        (angle.cos(), angle.sin(), angle.sin() / (2.0 * quality))
    }

    /// A peak (gain above 0) or dip (below 0) of `gain_decibels` at `frequency`, quality `quality`.
    pub fn peaking(rate: f64, frequency: f64, quality: f64, gain_decibels: f64) -> Section {
        if gain_decibels == 0.0 {
            return Section::FLAT;
        }
        let amplitude = 10f64.powf(gain_decibels / 40.0);
        let (cosine, _, bandwidth) = Section::angle_terms(rate, frequency, quality);
        Section::normalised(
            [1.0 + bandwidth * amplitude, -2.0 * cosine, 1.0 - bandwidth * amplitude],
            [1.0 + bandwidth / amplitude, -2.0 * cosine, 1.0 - bandwidth / amplitude],
        )
    }

    /// A notch of finite depth: `depth_decibels` (below 0) at `frequency`, its −3 decibels width `frequency` / `quality`
    /// (the poles of a quality-`quality` resonance, the zeros pulled in to the depth).
    pub fn notch(rate: f64, frequency: f64, quality: f64, depth_decibels: f64) -> Section {
        let depth = 10f64.powf(depth_decibels / 20.0);
        let (cosine, _, bandwidth) = Section::angle_terms(rate, frequency, quality);
        Section::normalised([1.0 + bandwidth * depth, -2.0 * cosine, 1.0 - bandwidth * depth], [1.0 + bandwidth, -2.0 * cosine, 1.0 - bandwidth])
    }

    /// A low shelf of `gain_decibels` with its midpoint at `frequency` (shelf slope 1).
    pub fn low_shelf(rate: f64, frequency: f64, gain_decibels: f64) -> Section {
        if gain_decibels == 0.0 {
            return Section::FLAT;
        }
        let amplitude = 10f64.powf(gain_decibels / 40.0);
        let (cosine, _, bandwidth) = Section::angle_terms(rate, frequency, BUTTERWORTH_QUALITY);
        let root = 2.0 * amplitude.sqrt() * bandwidth;
        Section::normalised(
            [
                amplitude * ((amplitude + 1.0) - (amplitude - 1.0) * cosine + root),
                2.0 * amplitude * ((amplitude - 1.0) - (amplitude + 1.0) * cosine),
                amplitude * ((amplitude + 1.0) - (amplitude - 1.0) * cosine - root),
            ],
            [
                (amplitude + 1.0) + (amplitude - 1.0) * cosine + root,
                -2.0 * ((amplitude - 1.0) + (amplitude + 1.0) * cosine),
                (amplitude + 1.0) + (amplitude - 1.0) * cosine - root,
            ],
        )
    }

    /// A high shelf of `gain_decibels` with its midpoint at `frequency` (shelf slope 1).
    pub fn high_shelf(rate: f64, frequency: f64, gain_decibels: f64) -> Section {
        if gain_decibels == 0.0 {
            return Section::FLAT;
        }
        let amplitude = 10f64.powf(gain_decibels / 40.0);
        let (cosine, _, bandwidth) = Section::angle_terms(rate, frequency, BUTTERWORTH_QUALITY);
        let root = 2.0 * amplitude.sqrt() * bandwidth;
        Section::normalised(
            [
                amplitude * ((amplitude + 1.0) + (amplitude - 1.0) * cosine + root),
                -2.0 * amplitude * ((amplitude - 1.0) + (amplitude + 1.0) * cosine),
                amplitude * ((amplitude + 1.0) + (amplitude - 1.0) * cosine - root),
            ],
            [
                (amplitude + 1.0) - (amplitude - 1.0) * cosine + root,
                2.0 * ((amplitude - 1.0) - (amplitude + 1.0) * cosine),
                (amplitude + 1.0) - (amplitude - 1.0) * cosine - root,
            ],
        )
    }

    /// A second-order low pass with its corner at `frequency`.
    pub fn low_pass(rate: f64, frequency: f64) -> Section {
        let (cosine, _, bandwidth) = Section::angle_terms(rate, frequency, BUTTERWORTH_QUALITY);
        Section::normalised([(1.0 - cosine) / 2.0, 1.0 - cosine, (1.0 - cosine) / 2.0], [1.0 + bandwidth, -2.0 * cosine, 1.0 - bandwidth])
    }

    /// A second-order high pass with its corner at `frequency`.
    pub fn high_pass(rate: f64, frequency: f64) -> Section {
        let (cosine, _, bandwidth) = Section::angle_terms(rate, frequency, BUTTERWORTH_QUALITY);
        Section::normalised([(1.0 + cosine) / 2.0, -(1.0 + cosine), (1.0 + cosine) / 2.0], [1.0 + bandwidth, -2.0 * cosine, 1.0 - bandwidth])
    }

    /// The bilinear transform's warped term of `frequency` at `rate`.
    fn warped(rate: f64, frequency: f64) -> f64 {
        (PI * frequency.clamp(1.0, rate * 0.49) / rate).tan()
    }

    /// A first-order (6 decibels an octave) low pass with its corner at `frequency`.
    pub fn low_pass_first_order(rate: f64, frequency: f64) -> Section {
        let corner = Section::warped(rate, frequency);
        Section::normalised([corner, corner, 0.0], [1.0 + corner, corner - 1.0, 0.0])
    }

    /// A first-order high pass with its corner at `frequency`.
    pub fn high_pass_first_order(rate: f64, frequency: f64) -> Section {
        let corner = Section::warped(rate, frequency);
        Section::normalised([1.0, -1.0, 0.0], [1.0 + corner, corner - 1.0, 0.0])
    }

    /// A first-order low shelf: `gain_decibels` at 0 hertz, flat at the top, its upper corner at `corner_frequency`.
    pub fn low_shelf_first_order(rate: f64, corner_frequency: f64, gain_decibels: f64) -> Section {
        let zero = Section::warped(rate, corner_frequency);
        let pole = zero / 10f64.powf(gain_decibels / 20.0);
        Section::normalised([1.0 + zero, zero - 1.0, 0.0], [1.0 + pole, pole - 1.0, 0.0])
    }

    /// A first-order high shelf: flat at 0 hertz, `gain_decibels` at the top, its lower corner at `corner_frequency`.
    pub fn high_shelf_first_order(rate: f64, corner_frequency: f64, gain_decibels: f64) -> Section {
        let gain = 10f64.powf(gain_decibels / 20.0);
        let zero = Section::warped(rate, corner_frequency);
        let pole = zero * gain;
        Section::normalised([gain * (1.0 + zero), gain * (zero - 1.0), 0.0], [1.0 + pole, pole - 1.0, 0.0])
    }

    /// The section's gain at `frequency`, in decibels (its transfer function on the unit circle).
    pub fn decibels_at(&self, rate: f64, frequency: f64) -> f64 {
        let angle = 2.0 * PI * frequency / rate;
        let (real_once, imaginary_once) = (angle.cos(), -angle.sin());
        let (real_twice, imaginary_twice) = ((2.0 * angle).cos(), -(2.0 * angle).sin());
        let [b0, b1, b2] = self.feedforward;
        let [a1, a2] = self.feedback;
        let numerator = (b0 + b1 * real_once + b2 * real_twice).hypot(b1 * imaginary_once + b2 * imaginary_twice);
        let denominator = (1.0 + a1 * real_once + a2 * real_twice).hypot(a1 * imaginary_once + a2 * imaginary_twice);
        20.0 * (numerator / denominator).log10()
    }

    /// Runs one sample through the section with its two memories (transposed direct form II).
    #[inline]
    fn run(&self, memory: &mut [f64; 2], input: f64) -> f64 {
        let output = self.feedforward[0] * input + memory[0];
        memory[0] = self.feedforward[1] * input - self.feedback[0] * output + memory[1];
        memory[1] = self.feedforward[2] * input - self.feedback[1] * output;
        output
    }
}

/// Finds the value in `lowest` … `highest` (searched on a log scale) at which `decibels_of` reads `target`; `decibels_of`
/// must rise with the value. Why: each step's corner or shelf gain is solved on the digital filter at the running rate.
fn solve(target: f64, lowest: f64, highest: f64, decibels_of: impl Fn(f64) -> f64) -> f64 {
    let (mut low, mut high) = (lowest.ln(), highest.ln());
    for _ in 0..60 {
        let middle = 0.5 * (low + high);
        if decibels_of(middle.exp()) < target {
            low = middle;
        } else {
            high = middle;
        }
    }
    (0.5 * (low + high)).exp()
}

/// The section of an EQ155-style HF switch at `decibels` (cut read at 10 kilohertz, boost at 15 kilohertz).
pub fn high_step(rate: f64, decibels: f64) -> Section {
    if decibels < 0.0 {
        let corner = solve(decibels, 200.0, rate * 0.49, |corner| Section::low_pass(rate, corner).decibels_at(rate, HIGH_CUT_READ_AT));
        Section::low_pass(rate, corner)
    } else if decibels > 0.0 {
        let gain = solve(decibels, 0.01, 4.0 * decibels + 12.0, |gain| Section::high_shelf(rate, HIGH_SHELF_MIDPOINT, gain).decibels_at(rate, HIGH_BOOST_READ_AT));
        Section::high_shelf(rate, HIGH_SHELF_MIDPOINT, gain)
    } else {
        Section::FLAT
    }
}

/// The section of an EQ155-style LF switch at `decibels` (cut read at 100 hertz, boost at 40 hertz).
pub fn low_step(rate: f64, decibels: f64) -> Section {
    if decibels < 0.0 {
        // a higher corner cuts more: solve on the corner's reciprocal so the reading rises with the value
        let reciprocal = solve(decibels, 1.0 / 5_000.0, 1.0 / 5.0, |reciprocal| Section::high_pass(rate, 1.0 / reciprocal).decibels_at(rate, LOW_CUT_READ_AT));
        Section::high_pass(rate, 1.0 / reciprocal)
    } else if decibels > 0.0 {
        let gain = solve(decibels, 0.01, 4.0 * decibels + 12.0, |gain| Section::low_shelf(rate, LOW_SHELF_MIDPOINT, gain).decibels_at(rate, LOW_BOOST_READ_AT));
        Section::low_shelf(rate, LOW_SHELF_MIDPOINT, gain)
    } else {
        Section::FLAT
    }
}

/// The section of the EQ150's HF switch at `decibels`, 6 decibels an octave (cut read at 10 kilohertz, boost at 15 kilohertz).
pub fn high_step_150(rate: f64, decibels: f64) -> Section {
    if decibels < 0.0 {
        let corner = solve(decibels, 100.0, rate * 0.49, |corner| Section::low_pass_first_order(rate, corner).decibels_at(rate, HIGH_CUT_READ_AT));
        Section::low_pass_first_order(rate, corner)
    } else if decibels > 0.0 {
        let shelf = |gain: f64| Section::high_shelf_first_order(rate, EQ150_HIGH_SHELF_CORNER, gain);
        shelf(solve(decibels, 0.01, 4.0 * decibels + 12.0, |gain| shelf(gain).decibels_at(rate, HIGH_BOOST_READ_AT)))
    } else {
        Section::FLAT
    }
}

/// The section of the EQ150's LF switch at `decibels`, 6 decibels an octave (cut read at 100 hertz, boost at 40 hertz).
pub fn low_step_150(rate: f64, decibels: f64) -> Section {
    if decibels < 0.0 {
        let reciprocal = solve(decibels, 1.0 / 5_000.0, 1.0 / 5.0, |reciprocal| Section::high_pass_first_order(rate, 1.0 / reciprocal).decibels_at(rate, LOW_CUT_READ_AT));
        Section::high_pass_first_order(rate, 1.0 / reciprocal)
    } else if decibels > 0.0 {
        let shelf = |gain: f64| Section::low_shelf_first_order(rate, EQ150_LOW_SHELF_CORNER, gain);
        shelf(solve(decibels, 0.01, 4.0 * decibels + 12.0, |gain| shelf(gain).decibels_at(rate, LOW_BOOST_READ_AT)))
    } else {
        Section::FLAT
    }
}

/// The section of the EQ150's MLF platform: `decibels` (above 0) below 100 hertz.
pub fn mid_low_platform(rate: f64, decibels: f64) -> Section {
    let shelf = |gain: f64| Section::low_shelf_first_order(rate, EQ150_MID_LOW_CORNER, gain);
    shelf(solve(decibels, 0.01, 4.0 * decibels + 12.0, |gain| shelf(gain).decibels_at(rate, MID_LOW_READ_AT)))
}

/// A shelf whose reading at `read_at` is `decibels`, boost or cut (the three-band filter's HF and LF).
fn shelf_read_at(rate: f64, high: bool, read_at: f64, decibels: f64) -> Section {
    if decibels == 0.0 {
        return Section::FLAT;
    }
    let make = |gain: f64| if high { Section::high_shelf(rate, HIGH_SHELF_MIDPOINT, gain) } else { Section::low_shelf(rate, LOW_SHELF_MIDPOINT, gain) };
    let magnitude = solve(decibels.abs(), 0.01, 4.0 * decibels.abs() + 12.0, |gain| make(gain).decibels_at(rate, read_at));
    // a shelf's cut mirrors its boost in decibels
    make(magnitude.copysign(decibels))
}

/// A bank of sections run in series on every channel, each channel with its own memories.
#[derive(Default)]
struct Bank {
    sections: Vec<Section>,
    memories: Vec<Vec<[f64; 2]>>,
}

impl Bank {
    fn process(&mut self, channels: &mut [&mut [f32]]) {
        if self.memories.len() != channels.len() || self.memories.first().is_some_and(|memory| memory.len() != self.sections.len()) {
            self.memories = vec![vec![[0.0; 2]; self.sections.len()]; channels.len()];
        }
        let active: Vec<usize> = (0..self.sections.len()).filter(|position| self.sections[*position] != Section::FLAT).collect();
        if active.is_empty() {
            return;
        }
        for (channel, memories) in channels.iter_mut().zip(self.memories.iter_mut()) {
            for sample in channel.iter_mut() {
                let mut value = *sample as f64;
                for &position in &active {
                    value = self.sections[position].run(&mut memories[position], value);
                }
                *sample = value as f32;
            }
        }
    }

    fn decibels_at(&self, rate: f64, frequency: f64) -> f64 {
        self.sections.iter().map(|section| section.decibels_at(rate, frequency)).sum()
    }
}

/// Reads a switch position 0 … `last`.
fn position_setting(key: &str, value: &Value, last: usize) -> Result<usize, String> {
    Ok(number_setting(key, value, 0.0, last as f32)?.round() as usize)
}

/// The McCurdy EQ155 (faces EQ155A and EQ155D).
pub struct Equaliser155 {
    rate: u32,
    insert: bool,
    high_step: usize,
    low_step: usize,
    presence_frequency: f64,
    /// The Q knob's travel, 0 (`MIN`) … 1 (`MAX`).
    presence_quality: f64,
    presence_level: f64,
    presence_boost: bool,
    hum_reject: bool,
    bank: Bank,
}

impl Equaliser155 {
    /// Makes the EQ155 flat: HF and LF at 0, LEVEL 0, f at 2 kilohertz, Q halfway, +, `60 Hz REJ` out, IN.
    pub fn new() -> Equaliser155 {
        let mut equaliser = Equaliser155 {
            rate: 48_000,
            insert: true,
            high_step: 5,
            low_step: 5,
            presence_frequency: 2_000.0,
            presence_quality: 0.5,
            presence_level: 0.0,
            presence_boost: true,
            hum_reject: false,
            bank: Bank::default(),
        };
        equaliser.design();
        equaliser
    }

    /// The Q at the knob's travel: `MIN` 0.5 to `MAX` 5, on a log scale.
    pub fn quality(&self) -> f64 {
        QUALITY_MINIMUM * (QUALITY_MAXIMUM / QUALITY_MINIMUM).powf(self.presence_quality)
    }

    fn design(&mut self) {
        let rate = self.rate as f64;
        let level = if self.presence_boost { self.presence_level } else { -self.presence_level };
        self.bank.sections = vec![
            high_step(rate, SHELF_STEP_DECIBELS[self.high_step]),
            low_step(rate, SHELF_STEP_DECIBELS[self.low_step]),
            Section::peaking(rate, self.presence_frequency, self.quality(), level),
            if self.hum_reject { Section::notch(rate, REJECT_FREQUENCY, REJECT_QUALITY, REJECT_DECIBELS) } else { Section::FLAT },
        ];
    }

    /// The response at `frequency` in decibels as set (0 when OUT). Why: the tests, and a face that draws the curve.
    pub fn decibels_at(&self, frequency: f64) -> f64 {
        if self.insert { self.bank.decibels_at(self.rate as f64, frequency) } else { 0.0 }
    }
}

impl Default for Equaliser155 {
    fn default() -> Self {
        Equaliser155::new()
    }
}

impl InsertProcessor for Equaliser155 {
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        if sample_rate > 0 && sample_rate != self.rate {
            self.rate = sample_rate;
            self.design();
        }
        if self.insert {
            self.bank.process(channels);
        }
    }

    fn settings(&self) -> Value {
        json!({
            "insert": self.insert, "high_step": self.high_step, "low_step": self.low_step,
            "presence_frequency": self.presence_frequency, "presence_quality": self.presence_quality,
            "presence_level": self.presence_level, "presence_boost": self.presence_boost, "hum_reject": self.hum_reject,
            "high_decibels": SHELF_STEP_DECIBELS[self.high_step], "low_decibels": SHELF_STEP_DECIBELS[self.low_step], "quality": self.quality(),
        })
    }

    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        for (key, value) in changes {
            match key.as_str() {
                "insert" => self.insert = flag_setting(key, value)?,
                "presence_boost" => self.presence_boost = flag_setting(key, value)?,
                "hum_reject" => self.hum_reject = flag_setting(key, value)?,
                "high_step" => self.high_step = position_setting(key, value, 10)?,
                "low_step" => self.low_step = position_setting(key, value, 10)?,
                "presence_frequency" => self.presence_frequency = number_setting(key, value, PRESENCE_LOWEST as f32, PRESENCE_HIGHEST as f32)? as f64,
                "presence_quality" => self.presence_quality = number_setting(key, value, 0.0, 1.0)? as f64,
                "presence_level" => self.presence_level = number_setting(key, value, 0.0, LEVEL_MOST as f32)? as f64,
                "high_decibels" | "low_decibels" | "quality" => {} // read only: what the positions mean
                _ => return Err(format!("the EQ155 has no control '{key}'")),
            }
        }
        self.design();
        Ok(())
    }

    fn meters(&self) -> Value {
        // the ON / OFF light: lit while powered
        json!({"lamp": true})
    }
}

/// The McCurdy EQ150.
pub struct Equaliser150 {
    rate: u32,
    insert: bool,
    high_step: usize,
    low_step: usize,
    /// The PRES knob: 0 … 3 PRES + 8 … 2, 4 flat, 5 … 8 MLF + 2 … 8.
    presence_step: usize,
    /// The `3K Hz` / `6K Hz` toggle: true at `6K Hz`.
    presence_high: bool,
    bank: Bank,
}

impl Equaliser150 {
    pub fn new() -> Equaliser150 {
        let mut equaliser = Equaliser150 { rate: 48_000, insert: true, high_step: 5, low_step: 5, presence_step: 4, presence_high: false, bank: Bank::default() };
        equaliser.design();
        equaliser
    }

    /// The frequency the PRES knob acts at: the toggle's peak on the PRES side, the platform's reading on the MLF side.
    pub fn presence_centre(&self) -> f64 {
        if self.presence_step > 4 {
            MID_LOW_READ_AT
        } else if self.presence_high {
            PRESENCE_HIGH_TOGGLE
        } else {
            PRESENCE_LOW_TOGGLE
        }
    }

    fn design(&mut self) {
        let rate = self.rate as f64;
        let amount = PRESENCE_KNOB_DECIBELS[self.presence_step];
        self.bank.sections = vec![
            high_step_150(rate, SHELF_STEP_DECIBELS[self.high_step]),
            low_step_150(rate, SHELF_STEP_DECIBELS[self.low_step]),
            if self.presence_step > 4 { mid_low_platform(rate, amount) } else { Section::peaking(rate, self.presence_centre(), EQ150_PEAK_QUALITY, amount) },
        ];
    }

    pub fn decibels_at(&self, frequency: f64) -> f64 {
        if self.insert { self.bank.decibels_at(self.rate as f64, frequency) } else { 0.0 }
    }
}

impl Default for Equaliser150 {
    fn default() -> Self {
        Equaliser150::new()
    }
}

impl InsertProcessor for Equaliser150 {
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        if sample_rate > 0 && sample_rate != self.rate {
            self.rate = sample_rate;
            self.design();
        }
        if self.insert {
            self.bank.process(channels);
        }
    }

    fn settings(&self) -> Value {
        json!({
            "insert": self.insert, "high_step": self.high_step, "low_step": self.low_step, "presence_step": self.presence_step,
            "presence_high": self.presence_high, "high_decibels": SHELF_STEP_DECIBELS[self.high_step], "low_decibels": SHELF_STEP_DECIBELS[self.low_step],
            "presence_decibels": PRESENCE_KNOB_DECIBELS[self.presence_step], "presence_centre": self.presence_centre(),
        })
    }

    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        for (key, value) in changes {
            match key.as_str() {
                "insert" => self.insert = flag_setting(key, value)?,
                "presence_high" => self.presence_high = flag_setting(key, value)?,
                "high_step" => self.high_step = position_setting(key, value, 10)?,
                "low_step" => self.low_step = position_setting(key, value, 10)?,
                "presence_step" => self.presence_step = position_setting(key, value, 8)?,
                "high_decibels" | "low_decibels" | "presence_decibels" | "presence_centre" => {} // read only
                _ => return Err(format!("the EQ150 has no control '{key}'")),
            }
        }
        self.design();
        Ok(())
    }

    fn meters(&self) -> Value {
        json!({"lamp": self.insert})
    }
}

/// The McCurdy three-band filter.
pub struct ThreeBand {
    rate: u32,
    insert: bool,
    high_step: usize,
    middle_step: usize,
    low_step: usize,
    /// The green key: latched, the mid band at 3 kilohertz; out, 6 kilohertz.
    middle_low: bool,
    bank: Bank,
}

impl ThreeBand {
    pub fn new() -> ThreeBand {
        let mut filter = ThreeBand { rate: 48_000, insert: true, high_step: 5, middle_step: 5, low_step: 5, middle_low: false, bank: Bank::default() };
        filter.design();
        filter
    }

    /// The mid band's centre: 3 kilohertz with the key latched, else 6 kilohertz.
    pub fn middle_centre(&self) -> f64 {
        if self.middle_low { PRESENCE_LOW_TOGGLE } else { PRESENCE_HIGH_TOGGLE }
    }

    fn design(&mut self) {
        let rate = self.rate as f64;
        self.bank.sections = vec![
            shelf_read_at(rate, true, HIGH_BOOST_READ_AT, THREE_BAND_STEP_DECIBELS[self.high_step]),
            Section::peaking(rate, self.middle_centre(), THREE_BAND_MIDDLE_QUALITY, THREE_BAND_STEP_DECIBELS[self.middle_step]),
            shelf_read_at(rate, false, LOW_BOOST_READ_AT, THREE_BAND_STEP_DECIBELS[self.low_step]),
        ];
    }

    pub fn decibels_at(&self, frequency: f64) -> f64 {
        if self.insert { self.bank.decibels_at(self.rate as f64, frequency) } else { 0.0 }
    }
}

impl Default for ThreeBand {
    fn default() -> Self {
        ThreeBand::new()
    }
}

impl InsertProcessor for ThreeBand {
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        if sample_rate > 0 && sample_rate != self.rate {
            self.rate = sample_rate;
            self.design();
        }
        if self.insert {
            self.bank.process(channels);
        }
    }

    fn settings(&self) -> Value {
        json!({
            "insert": self.insert, "high_step": self.high_step, "middle_step": self.middle_step, "low_step": self.low_step, "middle_low": self.middle_low,
            "high_decibels": THREE_BAND_STEP_DECIBELS[self.high_step], "middle_decibels": THREE_BAND_STEP_DECIBELS[self.middle_step],
            "low_decibels": THREE_BAND_STEP_DECIBELS[self.low_step], "middle_centre": self.middle_centre(),
        })
    }

    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        for (key, value) in changes {
            match key.as_str() {
                "insert" => self.insert = flag_setting(key, value)?,
                "middle_low" => self.middle_low = flag_setting(key, value)?,
                "high_step" => self.high_step = position_setting(key, value, 10)?,
                "middle_step" => self.middle_step = position_setting(key, value, 10)?,
                "low_step" => self.low_step = position_setting(key, value, 10)?,
                "high_decibels" | "middle_decibels" | "low_decibels" | "middle_centre" => {} // read only
                _ => return Err(format!("the three-band filter has no control '{key}'")),
            }
        }
        self.design();
        Ok(())
    }

    fn meters(&self) -> Value {
        json!({"lamp": self.insert})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    fn settings(pairs: Value) -> Map<String, Value> {
        pairs.as_object().unwrap().clone()
    }

    /// Measures the gain of `dsp` at `frequency` with a sine: one second to settle, then the root mean square of the next half second.
    fn measured_decibels(dsp: &mut dyn InsertProcessor, frequency: f64) -> f64 {
        let frames = (RATE * 1.5) as usize;
        let input: Vec<f32> = (0..frames).map(|frame| (2.0 * PI * frequency * frame as f64 / RATE).sin() as f32 * 0.25).collect();
        let mut output = input.clone();
        for block in output.chunks_mut(256) {
            dsp.process(RATE as u32, &mut [block]);
        }
        let settled = RATE as usize;
        let power = |samples: &[f32]| samples.iter().map(|sample| (*sample as f64).powi(2)).sum::<f64>();
        10.0 * (power(&output[settled..]) / power(&input[settled..])).log10()
    }

    fn within(label: &str, got: f64, want: f64) {
        assert!((got - want).abs() <= 1.0, "{label}: {got:.2} dB, the sheet {want:.2} dB");
    }

    /// Every HF step at its printed frequency: cut at 10 kilohertz, boost at 15 kilohertz; every LF step: cut at 100 hertz, boost at 40 hertz.
    #[test]
    fn the_equaliser_155_steps_read_the_sheet() {
        for rate in [44_100u32, 48_000, 96_000] {
            for position in 0..11 {
                let want = SHELF_STEP_DECIBELS[position];
                let mut equaliser = Equaliser155::new();
                equaliser.process(rate, &mut [&mut [0.0f32; 1][..]]);
                equaliser.set(&settings(json!({"high_step": position}))).unwrap();
                let read_at = if want < 0.0 { HIGH_CUT_READ_AT } else { HIGH_BOOST_READ_AT };
                within(&format!("HF position {position} at {rate}"), equaliser.decibels_at(read_at), want);
                equaliser.set(&settings(json!({"high_step": 5, "low_step": position}))).unwrap();
                let read_at = if want < 0.0 { LOW_CUT_READ_AT } else { LOW_BOOST_READ_AT };
                within(&format!("LF position {position} at {rate}"), equaliser.decibels_at(read_at), want);
            }
        }
    }

    /// The cuts are the sheet's family: the deeper the step, the lower its roll-off starts (HF) or the higher (LF),
    /// and a cut keeps falling past its printed frequency.
    #[test]
    fn the_cuts_roll_off_and_steepen() {
        let mut equaliser = Equaliser155::new();
        let mut previous_reading = 0.0;
        for position in (0..5).rev() {
            equaliser.set(&settings(json!({"high_step": position}))).unwrap();
            let at_two_kilohertz = equaliser.decibels_at(2_000.0);
            assert!(at_two_kilohertz <= previous_reading + 1e-9, "HF position {position} at 2 kHz: {at_two_kilohertz}");
            assert!(equaliser.decibels_at(15_000.0) < equaliser.decibels_at(HIGH_CUT_READ_AT), "keeps falling");
            assert!(equaliser.decibels_at(500.0) > -1.0, "flat below the roll-off");
            previous_reading = at_two_kilohertz;
        }
        equaliser.set(&settings(json!({"high_step": 5, "low_step": 0}))).unwrap();
        assert!(equaliser.decibels_at(50.0) < equaliser.decibels_at(LOW_CUT_READ_AT) - 6.0);
        assert!(equaliser.decibels_at(3_000.0) > -1.0);
    }

    /// The boosts are shelves: flat in the middle, the full step by the end of the band.
    #[test]
    fn the_boosts_are_shelves() {
        let mut equaliser = Equaliser155::new();
        equaliser.set(&settings(json!({"high_step": 10, "low_step": 10}))).unwrap();
        assert!(equaliser.decibels_at(1_000.0).abs() < 1.5, "the middle stays near flat: {}", equaliser.decibels_at(1_000.0));
        assert!(equaliser.decibels_at(20.0) > 9.0 && equaliser.decibels_at(20_000.0) > 9.0);
    }

    /// PRESENCE: LEVEL at the centre, boost or cut of the same shape, anywhere from 700 hertz to 5 kilohertz, at any Q.
    #[test]
    fn the_presence_peaks_where_it_is_set() {
        for frequency in [700.0, 1_000.0, 2_000.0, 3_500.0, 5_000.0] {
            for quality in [0.0, 0.5, 1.0] {
                for level in [2.0, 6.0, 10.0] {
                    for boost in [true, false] {
                        let mut equaliser = Equaliser155::new();
                        equaliser
                            .set(&settings(json!({"presence_frequency": frequency, "presence_quality": quality, "presence_level": level, "presence_boost": boost})))
                            .unwrap();
                        let want = if boost { level } else { -level };
                        within(&format!("PRESENCE {frequency} Hz, Q travel {quality}, {want} dB"), equaliser.decibels_at(frequency), want);
                    }
                }
            }
        }
        let mut broad = Equaliser155::new();
        broad.set(&settings(json!({"presence_frequency": 2_000.0, "presence_quality": 0.0, "presence_level": 10.0}))).unwrap();
        let mut narrow = Equaliser155::new();
        narrow.set(&settings(json!({"presence_frequency": 2_000.0, "presence_quality": 1.0, "presence_level": 10.0}))).unwrap();
        assert!(broad.decibels_at(1_000.0) > narrow.decibels_at(1_000.0) + 3.0, "MIN is broad, MAX narrow");
    }

    /// `60 Hz REJ`: about −40 decibels at 60 hertz, little by 40 and 90 hertz.
    #[test]
    fn the_hum_rejection_notches_sixty_hertz() {
        let mut equaliser = Equaliser155::new();
        equaliser.set(&settings(json!({"hum_reject": true}))).unwrap();
        within("60 Hz REJ at 60 Hz", equaliser.decibels_at(REJECT_FREQUENCY), REJECT_DECIBELS);
        assert!(equaliser.decibels_at(40.0) > -1.0 && equaliser.decibels_at(90.0) > -1.0, "{} {}", equaliser.decibels_at(40.0), equaliser.decibels_at(90.0));
    }

    /// OUT is a hard bypass: the samples pass untouched whatever is set.
    #[test]
    fn out_passes_untouched() {
        let mut equaliser = Equaliser155::new();
        equaliser.set(&settings(json!({"insert": false, "high_step": 0, "low_step": 10, "presence_level": 10.0, "hum_reject": true}))).unwrap();
        let input: Vec<f32> = (0..512).map(|frame| ((frame * 7919) % 200) as f32 / 100.0 - 1.0).collect();
        let mut output = input.clone();
        equaliser.process(48_000, &mut [&mut output[..]]);
        assert_eq!(input, output);
    }

    /// The audio itself, not only the design: sines through the running filter read what the design says.
    #[test]
    fn the_running_filter_matches_the_design() {
        let cases = [
            (json!({"high_step": 0}), HIGH_CUT_READ_AT, -15.0),
            (json!({"high_step": 10}), HIGH_BOOST_READ_AT, 10.0),
            (json!({"low_step": 2}), LOW_CUT_READ_AT, -9.0),
            (json!({"low_step": 8}), LOW_BOOST_READ_AT, 6.0),
            (json!({"presence_frequency": 1_500.0, "presence_level": 8.0, "presence_boost": false}), 1_500.0, -8.0),
            (json!({"hum_reject": true}), REJECT_FREQUENCY, REJECT_DECIBELS),
        ];
        for (changes, frequency, want) in cases {
            let mut equaliser = Equaliser155::new();
            equaliser.set(&settings(changes.clone())).unwrap();
            within(&format!("{changes} at {frequency} Hz, measured"), measured_decibels(&mut equaliser, frequency), want);
        }
    }

    /// The EQ150: HF and LF at the EQ155's frequencies; PRES peaks at 3 or 6 kilohertz by the toggle, MLF is a platform read at 100 hertz.
    #[test]
    fn the_equaliser_150_reads_its_legends() {
        let mut equaliser = Equaliser150::new();
        for position in 0..11 {
            let want = SHELF_STEP_DECIBELS[position];
            equaliser.set(&settings(json!({"high_step": position, "low_step": 5}))).unwrap();
            within(&format!("EQ150 HF {position}"), equaliser.decibels_at(if want < 0.0 { HIGH_CUT_READ_AT } else { HIGH_BOOST_READ_AT }), want);
            equaliser.set(&settings(json!({"high_step": 5, "low_step": position}))).unwrap();
            within(&format!("EQ150 LF {position}"), equaliser.decibels_at(if want < 0.0 { LOW_CUT_READ_AT } else { LOW_BOOST_READ_AT }), want);
        }
        equaliser.set(&settings(json!({"low_step": 5}))).unwrap();
        for position in 0..9 {
            for high in [false, true] {
                equaliser.set(&settings(json!({"presence_step": position, "presence_high": high}))).unwrap();
                let centre = if position > 4 { MID_LOW_READ_AT } else if high { PRESENCE_HIGH_TOGGLE } else { PRESENCE_LOW_TOGGLE };
                within(&format!("EQ150 PRES {position}, 6K {high}"), equaliser.decibels_at(centre), PRESENCE_KNOB_DECIBELS[position]);
            }
        }
        let mut measured = Equaliser150::new();
        measured.set(&settings(json!({"presence_step": 0, "presence_high": true}))).unwrap();
        within("EQ150 PRES +8 at 6K, measured", measured_decibels(&mut measured, PRESENCE_HIGH_TOGGLE), 8.0);
    }

    /// The EQ150 sheet's response curves, read off the plots: the platform, the 6 decibels an octave slopes, the peaks' width.
    #[test]
    fn the_equaliser_150_follows_the_sheet_curves() {
        let curves: [(Value, &[(f64, f64)]); 6] = [
            (json!({"presence_step": 8}), &[(40.0, 8.0), (200.0, 7.4), (400.0, 6.0), (800.0, 4.0), (2_000.0, 1.5), (7_000.0, 0.0)]),
            (json!({"low_step": 10}), &[(20.0, 10.0), (100.0, 7.8), (200.0, 4.6), (2_000.0, 0.0)]),
            (json!({"high_step": 10}), &[(500.0, 0.0), (2_000.0, 2.9), (5_000.0, 7.2), (10_000.0, 9.2), (20_000.0, 10.0)]),
            (json!({"presence_step": 0}), &[(1_000.0, 0.7), (2_000.0, 4.2), (5_000.0, 3.8), (10_000.0, 0.6)]),
            (json!({"high_step": 0}), &[(1_800.0, -3.0), (10_000.0, -15.0)]),
            (json!({"low_step": 0}), &[(100.0, -15.0), (50.0, -21.0)]),
        ];
        for (changes, points) in curves {
            let mut equaliser = Equaliser150::new();
            equaliser.set(&settings(changes.clone())).unwrap();
            for &(frequency, want) in points {
                within(&format!("EQ150 {changes} at {frequency} Hz"), equaliser.decibels_at(frequency), want);
            }
        }
    }

    /// The three-band filter: each band ±10 in steps of 2, OFF flat; the mid at 6 or (key latched) 3 kilohertz.
    #[test]
    fn the_three_band_filter_reads_its_legends() {
        for position in 0..11 {
            let want = THREE_BAND_STEP_DECIBELS[position];
            for middle_low in [false, true] {
                let mut filter = ThreeBand::new();
                filter.set(&settings(json!({"high_step": position, "middle_step": position, "low_step": position, "middle_low": middle_low}))).unwrap();
                let alone = |band: &str| {
                    let mut single = ThreeBand::new();
                    let mut changes = settings(json!({"middle_low": middle_low}));
                    changes.insert(band.to_string(), json!(position));
                    single.set(&changes).unwrap();
                    single
                };
                within(&format!("three-band HF {position}"), alone("high_step").decibels_at(HIGH_BOOST_READ_AT), want);
                within(&format!("three-band LF {position}"), alone("low_step").decibels_at(LOW_BOOST_READ_AT), want);
                within(&format!("three-band mid {position}"), alone("middle_step").decibels_at(filter.middle_centre()), want);
            }
        }
        let mut off = ThreeBand::new();
        off.set(&settings(json!({"high_step": 5, "middle_step": 5, "low_step": 5}))).unwrap();
        assert!(off.decibels_at(1_000.0).abs() < 1e-9 && off.decibels_at(15_000.0).abs() < 1e-9, "OFF is flat");
    }

    /// A wrong control or a position out of range is refused and changes nothing.
    #[test]
    fn controls_are_checked() {
        let mut equaliser = Equaliser155::new();
        assert!(equaliser.set(&settings(json!({"high_step": 11}))).is_err());
        assert!(equaliser.set(&settings(json!({"presence_frequency": 600.0}))).is_err());
        assert!(equaliser.set(&settings(json!({"bass": 1}))).is_err());
        // what GET gives, set back whole (the SDP control address), is accepted
        let whole = equaliser.settings();
        equaliser.set(whole.as_object().unwrap()).unwrap();
        let mut filter = ThreeBand::new();
        filter.set(filter.settings().as_object().unwrap()).unwrap();
        let mut older = Equaliser150::new();
        older.set(older.settings().as_object().unwrap()).unwrap();
    }
}

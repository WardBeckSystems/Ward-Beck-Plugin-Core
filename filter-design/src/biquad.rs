// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Second-order sections: coefficients, their response, and a cascade of them run over planar audio.
//!
//! The same transposed direct form II as the M464's `filter.rs` and the M462 family's `eq.rs`, with the coefficients
//! and the state in f64: a 48 decibels per octave high pass at 10 hertz puts its poles within 0.002 of the unit circle at 48 kilohertz, too
//! close for f32 state.

/// The most channels a cascade runs (the Tap's flows: 1 … 64).
pub const MAXIMUM_CHANNELS: usize = 64;

/// One section, a0 normalised to 1: y = b0 x + b1 x[-1] + b2 x[-2] − a1 y[-1] − a2 y[-2].
/// A first-order section has b2 = a2 = 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefficients {
    pub numerator: [f64; 3],
    pub denominator: [f64; 2],
}

impl Coefficients {
    /// Straight through.
    pub const UNITY: Coefficients = Coefficients { numerator: [1.0, 0.0, 0.0], denominator: [0.0, 0.0] };

    /// Gives a section from its six coefficients, a0 included. Why: the designs write them as the bilinear transform
    /// gives them.
    pub fn new(numerator_0: f64, numerator_1: f64, numerator_2: f64, denominator_0: f64, denominator_1: f64, denominator_2: f64) -> Coefficients {
        Coefficients { numerator: [numerator_0 / denominator_0, numerator_1 / denominator_0, numerator_2 / denominator_0], denominator: [denominator_1 / denominator_0, denominator_2 / denominator_0] }
    }

    /// Gives the complex response at `frequency_hertz` (real, imaginary). Why: magnitude for the tests and curves, phase for the crossover.
    pub fn response(&self, frequency_hertz: f64, rate: f64) -> (f64, f64) {
        let angle = std::f64::consts::TAU * frequency_hertz / rate;
        let (cosine_1, sine_1, cosine_2, sine_2) = (angle.cos(), angle.sin(), (2.0 * angle).cos(), (2.0 * angle).sin());
        let (numerator_real, numerator_imaginary) = (self.numerator[0] + self.numerator[1] * cosine_1 + self.numerator[2] * cosine_2, -(self.numerator[1] * sine_1 + self.numerator[2] * sine_2));
        let (denominator_real, denominator_imaginary) = (1.0 + self.denominator[0] * cosine_1 + self.denominator[1] * cosine_2, -(self.denominator[0] * sine_1 + self.denominator[1] * sine_2));
        let denominator_power = denominator_real * denominator_real + denominator_imaginary * denominator_imaginary;
        ((numerator_real * denominator_real + numerator_imaginary * denominator_imaginary) / denominator_power, (numerator_imaginary * denominator_real - numerator_real * denominator_imaginary) / denominator_power)
    }

    /// Gives the magnitude at `frequency_hertz` in decibels. Why: the known-answer tests compare it with the analogue prototype.
    pub fn decibels(&self, frequency_hertz: f64, rate: f64) -> f64 {
        let (real, imaginary) = self.response(frequency_hertz, rate);
        10.0 * (real * real + imaginary * imaginary).max(1e-300).log10()
    }
}

/// Gives the product of the responses of `sections` at `frequency_hertz` (real, imaginary). Why: a cascade's, or a crossover way's, response.
pub fn response(sections: &[Coefficients], frequency_hertz: f64, rate: f64) -> (f64, f64) {
    sections.iter().fold((1.0, 0.0), |(product_real, product_imaginary), section| {
        let (section_real, section_imaginary) = section.response(frequency_hertz, rate);
        (product_real * section_real - product_imaginary * section_imaginary, product_real * section_imaginary + product_imaginary * section_real)
    })
}

/// Gives the magnitude of `sections` in series at `frequency_hertz`, decibels. Why: the tests and the faces' curves.
pub fn decibels(sections: &[Coefficients], frequency_hertz: f64, rate: f64) -> f64 {
    sections.iter().map(|section| section.decibels(frequency_hertz, rate)).sum()
}

/// Sections in series over up to [`MAXIMUM_CHANNELS`] channels, the room for `cap` sections taken once.
///
/// Why: [`Cascade::process`] never allocates (it runs on the Tap's audio thread); a new design only copies
/// coefficients in.
pub struct Cascade {
    sections: Vec<Coefficients>,
    running_count: usize,
    /// state per channel and section: state[channel * capacity + section_index]
    state: Vec<[f64; 2]>,
}

impl Cascade {
    /// Makes an empty cascade with room for `cap` sections. Why: each module knows its largest design.
    pub fn new(cap: usize) -> Cascade {
        Cascade { sections: vec![Coefficients::UNITY; cap], running_count: 0, state: vec![[0.0; 2]; cap * MAXIMUM_CHANNELS] }
    }

    /// Takes a new design (at most `cap` sections; more are dropped). The state of the sections that stay is kept, so a
    /// knob turned while audio runs does not click; a section that was not running starts from rest.
    ///
    /// Why: the faces move the frequency continuously.
    pub fn set(&mut self, sections: &[Coefficients]) {
        let cap = self.sections.len();
        let section_count = sections.len().min(cap);
        if section_count > self.running_count {
            for channel in 0..MAXIMUM_CHANNELS {
                for section_index in self.running_count..section_count {
                    self.state[channel * cap + section_index] = [0.0; 2];
                }
            }
        }
        self.sections[..section_count].copy_from_slice(&sections[..section_count]);
        self.running_count = section_count;
    }

    /// The sections running. Why: tests and curves.
    pub fn sections(&self) -> &[Coefficients] {
        &self.sections[..self.running_count]
    }

    /// Clears the state. Why: a filter switched in starts from rest.
    pub fn reset(&mut self) {
        self.state.iter_mut().for_each(|section_state| *section_state = [0.0; 2]);
    }

    /// Runs one sample of channel `channel` through every section. Why: the crossover splits sample by sample.
    #[inline]
    pub fn run(&mut self, channel: usize, input_sample: f64) -> f64 {
        let cap = self.sections.len();
        let mut sample = input_sample;
        for (section, section_state) in self.sections[..self.running_count].iter().zip(self.state[channel * cap..].iter_mut()) {
            let out = section.numerator[0] * sample + section_state[0];
            section_state[0] = section.numerator[1] * sample - section.denominator[0] * out + section_state[1];
            section_state[1] = section.numerator[2] * sample - section.denominator[1] * out;
            sample = out;
        }
        sample
    }

    /// Runs planar audio in place, section by section over each channel's block (channels past [`MAXIMUM_CHANNELS`] pass).
    /// A blown-up state (a NaN in) is cleared at the end of the block.
    ///
    /// Why: the inserts hand over the Tap's own buffers.
    pub fn process(&mut self, channels: &mut [&mut [f32]]) {
        let cap = self.sections.len();
        for (channel, block) in channels.iter_mut().enumerate().take(MAXIMUM_CHANNELS) {
            for section_index in 0..self.running_count {
                let section = self.sections[section_index];
                let mut section_state = self.state[channel * cap + section_index];
                for sample in block.iter_mut() {
                    let input = *sample as f64;
                    let out = section.numerator[0] * input + section_state[0];
                    section_state[0] = section.numerator[1] * input - section.denominator[0] * out + section_state[1];
                    section_state[1] = section.numerator[2] * input - section.denominator[1] * out;
                    *sample = out as f32;
                }
                if !(section_state[0].is_finite() && section_state[1].is_finite()) {
                    section_state = [0.0; 2];
                }
                self.state[channel * cap + section_index] = section_state;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_cascade_matches_its_response() {
        // a 2nd-order low pass at 1 kilohertz (Q 0.7071), measured with a 3 kilohertz sine after it settles
        let rate = 48000.0;
        let bilinear_constant = (std::f64::consts::PI * 1000.0 / rate).tan();
        let quality = std::f64::consts::FRAC_1_SQRT_2;
        let section = Coefficients::new(bilinear_constant * bilinear_constant, 2.0 * bilinear_constant * bilinear_constant, bilinear_constant * bilinear_constant, 1.0 + bilinear_constant / quality + bilinear_constant * bilinear_constant, 2.0 * (bilinear_constant * bilinear_constant - 1.0), 1.0 - bilinear_constant / quality + bilinear_constant * bilinear_constant);
        let mut cascade = Cascade::new(4);
        cascade.set(&[section, section]);
        let frequency_hertz = 3000.0;
        let mut sine_block: Vec<f32> = (0..48000).map(|sample_index| (std::f64::consts::TAU * frequency_hertz * sample_index as f64 / rate).sin() as f32).collect();
        cascade.process(&mut [&mut sine_block]);
        // the level by RMS (Root Mean Square) over whole cycles (16 samples a cycle): a sample peak misses the crest
        let rms = (sine_block[24000..].iter().map(|sample| (*sample as f64).powi(2)).sum::<f64>() / 24000.0).sqrt();
        let got = 20.0 * (rms * 2f64.sqrt()).log10();
        let want = decibels(cascade.sections(), frequency_hertz, rate);
        assert!((got - want).abs() < 0.01, "{got} vs {want} dB");
    }

    #[test]
    fn a_nan_does_not_stick() {
        let mut cascade = Cascade::new(1);
        cascade.set(&[Coefficients::new(0.5, 0.0, 0.0, 1.0, -0.5, 0.0)]);
        let mut poisoned_block = vec![f32::NAN; 4];
        cascade.process(&mut [&mut poisoned_block]);
        let mut clean_block = vec![1.0f32; 64];
        cascade.process(&mut [&mut clean_block]);
        assert!(clean_block.iter().all(|sample| sample.is_finite()));
    }
}

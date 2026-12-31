// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M466S Noise Reduction (user, 2026-12-07: "in the filters I would like a M466S that is a Noise reduction plugin. It
//! should be styled on the M466 but be a noise reduction set up with controls").
//!
//! Spectral, the Wiener kind: each channel framed 1024 samples, a √Hann window, hop 256 (75 % overlap), FFT (Fast Fourier Transform); a noise
//! profile per bin; a gain per bin from the bin's signal-to-noise; inverse FFT and overlap-add. 1024 samples of delay
//! (21 milliseconds at 48 kilohertz).
//!
//! The noise profile N(k): LEARN held in captures it (the mean of the frames while it is in: play only the noise);
//! ADAPT follows it all the time (each bin's minimum, smoothed, rising 3 decibels a second, so a steady fan or hiss is
//! found again whatever is playing). Both off: the profile stays as it is.
//!
//! The gain: the a-priori SNR (Signal-to-Noise Ratio), decision-directed (SMOOTH 0 … 100 % = α 0.5 … 0.99: the higher, the less the
//! "birdies" of musical noise, the more the tails are smeared),
//!     ξ = α·G²prev·P/N + (1 − α)·maximum(P / (THRESHOLD·N) − 1, 0),   G = ξ / (1 + ξ)
//! THRESHOLD (−10 … +20 decibels) how far over the profile a bin must be to be kept; then smoothed across three bins, held no
//! lower than the floor REDUCTION sets (0 … 40 decibels: the most it ever takes away, never a hard gate), and RELEASE (10 …
//! 1000 milliseconds) how slowly a bin's gain falls (it rises at once, so the start of a word is never lost).
//!
//! HUM: notches on the mains and its next four harmonics (50 hertz, or 60 with 60 in), before the spectral part.
//! INSERT: the whole module in or out; NOISE REDUCTION: the spectral part in or out (HUM still works with NOISE REDUCTION out).
//!
//! Meters: `red_db` (how much it is taking away, the energy-weighted mean), `nr_led` (more than 3 decibels), `led6`,
//! `led12`, `noise_dbfs` (the profile's level), `learning`.

use super::{flag_setting, number_setting, InsertProcessor};
use rustfft::{num_complex::Complex, FftPlanner};
use serde_json::{json, Map, Value};
use std::sync::Arc;

const FRAME_LENGTH: usize = 1024;
const HOP: usize = FRAME_LENGTH / 4;
const BINS: usize = FRAME_LENGTH / 2 + 1;
const HARMONICS: usize = 5;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub insert: bool,
    pub noise_reduction: bool,
    pub learn: bool,
    pub adapt: bool,
    pub hum: bool,
    pub hum60: bool,
    pub reduction_decibels: f32,
    pub threshold_decibels: f32,
    pub smooth: f32,
    pub release_milliseconds: f32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { insert: true, noise_reduction: true, learn: false, adapt: true, hum: false, hum60: false, reduction_decibels: 12.0, threshold_decibels: 6.0, smooth: 60.0, release_milliseconds: 100.0 }
    }
}

/// An FFT of one size, planned once (rustfft; GPU (Graphics Processing Unit) audit 3.4): forward and inverse on split real / imaginary buffers, in place,
/// through a buffer and scratch of its own, so running it allocates nothing. The inverse is unscaled, as the radix-2
/// FFT it replaced (same sign convention: forward e^-i).
pub(crate) struct Fft {
    forward: Arc<dyn rustfft::Fft<f32>>,
    inverse: Arc<dyn rustfft::Fft<f32>>,
    buffer: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
}

impl Fft {
    pub(crate) fn new(size: usize) -> Fft {
        let mut planner = FftPlanner::new();
        let (forward, inverse) = (planner.plan_fft_forward(size), planner.plan_fft_inverse(size));
        let scratch = vec![Complex::default(); forward.get_inplace_scratch_len().max(inverse.get_inplace_scratch_len())];
        Fft { forward, inverse, buffer: vec![Complex::default(); size], scratch }
    }

    /// In place on `real` / `imaginary` (each the planned size); `inverse`: the inverse, unscaled.
    pub(crate) fn run(&mut self, real: &mut [f32], imaginary: &mut [f32], inverse: bool) {
        for ((bin, &real_value), &imaginary_value) in self.buffer.iter_mut().zip(real.iter()).zip(imaginary.iter()) {
            *bin = Complex::new(real_value, imaginary_value);
        }
        let plan = if inverse { &self.inverse } else { &self.forward };
        plan.process_with_scratch(&mut self.buffer, &mut self.scratch);
        for ((bin, real_value), imaginary_value) in self.buffer.iter().zip(real.iter_mut()).zip(imaginary.iter_mut()) {
            *real_value = bin.re;
            *imaginary_value = bin.im;
        }
    }
}

/// A notch (RBJ (Robert Bristow-Johnson (audio equaliser cookbook))), direct form I.
#[derive(Clone, Copy, Default)]
struct Notch {
    numerator: [f32; 3],
    denominator: [f32; 2],
    inputs: [f32; 2],
    outputs: [f32; 2],
}

impl Notch {
    fn new(frequency_hertz: f32, quality: f32, rate: f32) -> Notch {
        if frequency_hertz >= rate * 0.45 {
            return Notch { numerator: [1.0, 0.0, 0.0], ..Default::default() };
        }
        let angle = 2.0 * std::f32::consts::PI * frequency_hertz / rate;
        let alpha = angle.sin() / (2.0 * quality);
        let normaliser = 1.0 + alpha;
        Notch { numerator: [1.0 / normaliser, -2.0 * angle.cos() / normaliser, 1.0 / normaliser], denominator: [-2.0 * angle.cos() / normaliser, (1.0 - alpha) / normaliser], ..Default::default() }
    }
    fn run(&mut self, sample: f32) -> f32 {
        let output = self.numerator[0] * sample + self.numerator[1] * self.inputs[0] + self.numerator[2] * self.inputs[1] - self.denominator[0] * self.outputs[0] - self.denominator[1] * self.outputs[1];
        self.inputs = [sample, self.inputs[0]];
        self.outputs = [output, self.outputs[0]];
        output
    }
}

/// One channel's STFT (Short-Time Fourier Transform) state.
struct ChannelState {
    input: Vec<f32>,
    output: Vec<f32>,
    accumulator: Vec<f32>,
    rover: usize,
    /// the noise profile (power per bin), the smoothed power, the gains and the last frame's clean estimate
    noise: Vec<f32>,
    smoothed_power: Vec<f32>,
    gain: Vec<f32>,
    learn_sum: Vec<f32>,
    learn_count: u32,
    /// frames seen (the first few seed the smoothed power)
    frames: u32,
    notch: [Notch; HARMONICS],
    work_real: Vec<f32>,
    work_imaginary: Vec<f32>,
}

impl ChannelState {
    fn new() -> ChannelState {
        ChannelState {
            input: vec![0.0; FRAME_LENGTH],
            output: vec![0.0; FRAME_LENGTH],
            accumulator: vec![0.0; FRAME_LENGTH],
            rover: FRAME_LENGTH - HOP,
            noise: vec![1e10; BINS],
            smoothed_power: vec![0.0; BINS],
            gain: vec![1.0; BINS],
            learn_sum: vec![0.0; BINS],
            learn_count: 0,
            frames: 0,
            notch: [Notch::default(); HARMONICS],
            work_real: vec![0.0; FRAME_LENGTH],
            work_imaginary: vec![0.0; FRAME_LENGTH],
        }
    }
}

pub struct M466S {
    rate: f32,
    settings: Settings,
    window: Vec<f32>,
    channel_states: Vec<ChannelState>,
    fft: Fft,
    /// scratch: each bin's gain before smoothing across bins
    raw_gains: Vec<f32>,
    hum_for: Option<(bool, f32)>,
    /// meters
    reduction_decibels: f32,
    noise_decibels: f32,
    was_learning: bool,
}

impl M466S {
    pub fn new(rate: f32) -> M466S {
        // √Hann (periodic): analysis × synthesis = Hann, which at 75 % overlap adds up to 2
        let window = (0..FRAME_LENGTH).map(|sample_index| (0.5 - 0.5 * (2.0 * std::f32::consts::PI * sample_index as f32 / FRAME_LENGTH as f32).cos()).sqrt()).collect();
        M466S { rate, settings: Settings::default(), window, channel_states: Vec::new(), fft: Fft::new(FRAME_LENGTH), raw_gains: vec![0.0; BINS], hum_for: None, reduction_decibels: 0.0, noise_decibels: -120.0, was_learning: false }
    }
    pub fn set_sample_rate(&mut self, rate: f32) {
        self.rate = rate;
        self.hum_for = None;
    }
    pub fn settings(&self) -> Settings {
        self.settings
    }
    pub fn set(&mut self, settings: Settings) {
        self.settings = settings;
    }

    #[allow(clippy::needless_range_loop)] // bins indexed side by side across several arrays
    fn frame(&mut self, channel_index: usize) {
        let settings = self.settings;
        let channel = &mut self.channel_states[channel_index];
        for sample_index in 0..FRAME_LENGTH {
            channel.work_real[sample_index] = channel.input[sample_index] * self.window[sample_index];
            channel.work_imaginary[sample_index] = 0.0;
        }
        self.fft.run(&mut channel.work_real, &mut channel.work_imaginary, false);
        let alpha = 0.5 + 0.49 * (settings.smooth / 100.0).clamp(0.0, 1.0);
        let threshold_power = 10f32.powf(settings.threshold_decibels / 10.0);
        let floor = 10f32.powf(-settings.reduction_decibels.max(0.0) / 20.0);
        let hop_seconds = HOP as f32 / self.rate;
        let fall = (-hop_seconds / (settings.release_milliseconds.max(1.0) / 1000.0)).exp();
        let rise = 10f32.powf(3.0 / 10.0 * hop_seconds);
        let raw_gains = &mut self.raw_gains;
        let (mut power_in, mut power_out) = (0.0f32, 0.0f32);
        for bin in 0..BINS {
            let power = channel.work_real[bin] * channel.work_real[bin] + channel.work_imaginary[bin] * channel.work_imaginary[bin];
            // the profile
            if settings.learn {
                channel.learn_sum[bin] += power;
            } else if settings.adapt {
                channel.smoothed_power[bin] = if channel.frames < 8 { power.max(channel.smoothed_power[bin] * 0.5 + power * 0.5) } else { 0.9 * channel.smoothed_power[bin] + 0.1 * power };
                // a minimum, rising slowly (×2: the minimum of a noisy power sits under its mean)
                let minimum = channel.smoothed_power[bin] * 2.0;
                channel.noise[bin] = if minimum < channel.noise[bin] { minimum.max(1e-12) } else { channel.noise[bin] * rise };
            }
            let noise_power = channel.noise[bin].max(1e-12);
            let posterior = power / (threshold_power * noise_power);
            let previous_estimate = channel.gain[bin] * channel.gain[bin] * power / noise_power;
            let prior = alpha * previous_estimate + (1.0 - alpha) * (posterior - 1.0).max(0.0);
            raw_gains[bin] = prior / (1.0 + prior);
        }
        if settings.learn {
            channel.learn_count += 1;
        }
        channel.frames = channel.frames.saturating_add(1);
        // across three bins (fewer lone birdies), the floor, then the release
        for bin in 0..BINS {
            let below = raw_gains[bin.saturating_sub(1)];
            let above = raw_gains[(bin + 1).min(BINS - 1)];
            let smoothed = (0.25 * below + 0.5 * raw_gains[bin] + 0.25 * above).max(floor).min(1.0);
            let previous_gain = channel.gain[bin];
            channel.gain[bin] = if smoothed >= previous_gain { smoothed } else { smoothed + (previous_gain - smoothed) * fall };
        }
        for bin in 0..BINS {
            let bin_gain = if settings.noise_reduction && !settings.learn { channel.gain[bin] } else { 1.0 };
            let power = channel.work_real[bin] * channel.work_real[bin] + channel.work_imaginary[bin] * channel.work_imaginary[bin];
            power_in += power;
            power_out += power * bin_gain * bin_gain;
            channel.work_real[bin] *= bin_gain;
            channel.work_imaginary[bin] *= bin_gain;
            if bin > 0 && bin < FRAME_LENGTH / 2 {
                channel.work_real[FRAME_LENGTH - bin] = channel.work_real[bin];
                channel.work_imaginary[FRAME_LENGTH - bin] = -channel.work_imaginary[bin];
            }
        }
        self.fft.run(&mut channel.work_real, &mut channel.work_imaginary, true);
        let scale = 0.5 / FRAME_LENGTH as f32;
        for sample_index in 0..FRAME_LENGTH {
            channel.accumulator[sample_index] += channel.work_real[sample_index] * self.window[sample_index] * scale;
        }
        channel.output[..HOP].copy_from_slice(&channel.accumulator[..HOP]);
        channel.accumulator.copy_within(HOP.., 0);
        for sample in &mut channel.accumulator[FRAME_LENGTH - HOP..] {
            *sample = 0.0;
        }
        channel.input.copy_within(HOP.., 0);
        // the meters (channel 0 speaks for the module)
        if channel_index == 0 {
            let reduction = if power_in > 1e-12 && settings.noise_reduction && !settings.learn { -10.0 * (power_out / power_in).max(1e-6).log10() } else { 0.0 };
            self.reduction_decibels = 0.7 * self.reduction_decibels + 0.3 * reduction;
            let noise_power_mean: f32 = channel.noise.iter().sum::<f32>() / (FRAME_LENGTH as f32 * FRAME_LENGTH as f32 * 0.375);
            self.noise_decibels = if noise_power_mean > 1e-14 { 10.0 * noise_power_mean.log10() } else { -120.0 };
        }
    }

    pub fn process(&mut self, channels: &mut [&mut [f32]]) {
        if !self.settings.insert {
            self.reduction_decibels = 0.0;
            return;
        }
        while self.channel_states.len() < channels.len() {
            self.channel_states.push(ChannelState::new());
        }
        // the hum notches follow the mains
        let want = (self.settings.hum60, self.rate);
        if self.hum_for != Some(want) {
            let mains_hertz = if self.settings.hum60 { 60.0 } else { 50.0 };
            for channel in &mut self.channel_states {
                channel.notch = std::array::from_fn(|harmonic| Notch::new(mains_hertz * (harmonic + 1) as f32, 12.0, self.rate));
            }
            self.hum_for = Some(want);
        }
        // LEARN let go: the mean of what it heard is the profile
        if self.was_learning && !self.settings.learn {
            for channel in &mut self.channel_states {
                if channel.learn_count > 0 {
                    for bin in 0..BINS {
                        channel.noise[bin] = (channel.learn_sum[bin] / channel.learn_count as f32).max(1e-12);
                    }
                }
            }
        }
        if self.settings.learn && !self.was_learning {
            for channel in &mut self.channel_states {
                channel.learn_sum.iter_mut().for_each(|sum| *sum = 0.0);
                channel.learn_count = 0;
            }
        }
        self.was_learning = self.settings.learn;
        for (channel_index, block) in channels.iter_mut().enumerate() {
            for sample in block.iter_mut() {
                let mut filtered = *sample;
                if self.settings.hum {
                    for notch in &mut self.channel_states[channel_index].notch {
                        filtered = notch.run(filtered);
                    }
                }
                let channel = &mut self.channel_states[channel_index];
                let read_position = channel.rover;
                channel.input[read_position] = filtered;
                *sample = channel.output[read_position - (FRAME_LENGTH - HOP)];
                channel.rover += 1;
                if channel.rover >= FRAME_LENGTH {
                    channel.rover = FRAME_LENGTH - HOP;
                    self.frame(channel_index);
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

impl InsertProcessor for Insert {
    rate_and_process!();

    fn settings(&self) -> Value {
        let settings = self.dsp.settings();
        json!({"insert": settings.insert, "nr": settings.noise_reduction, "learn": settings.learn, "adapt": settings.adapt, "hum": settings.hum, "hum60": settings.hum60,
               "reduction_db": settings.reduction_decibels, "thld_db": settings.threshold_decibels, "smooth": settings.smooth, "rls_ms": settings.release_milliseconds})
    }

    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        let mut settings = self.dsp.settings();
        for (key, value) in changes {
            match key.as_str() {
                "insert" => settings.insert = flag_setting(key, value)?,
                "nr" => settings.noise_reduction = flag_setting(key, value)?,
                "learn" => settings.learn = flag_setting(key, value)?,
                "adapt" => settings.adapt = flag_setting(key, value)?,
                "hum" => settings.hum = flag_setting(key, value)?,
                "hum60" => settings.hum60 = flag_setting(key, value)?,
                "reduction_db" => settings.reduction_decibels = number_setting(key, value, 0.0, 40.0)?,
                "thld_db" => settings.threshold_decibels = number_setting(key, value, -10.0, 20.0)?,
                "smooth" => settings.smooth = number_setting(key, value, 0.0, 100.0)?,
                "rls_ms" => settings.release_milliseconds = number_setting(key, value, 10.0, 1000.0)?,
                _ => return Err(format!("M466S has no control '{key}'")),
            }
        }
        self.dsp.set(settings);
        Ok(())
    }

    fn meters(&self) -> Value {
        let module = &self.dsp;
        let on = module.settings.insert && module.settings.noise_reduction;
        json!({"red_db": (module.reduction_decibels * 10.0).round() / 10.0, "nr_led": on && module.reduction_decibels > 3.0, "led6": on && module.reduction_decibels > 6.0, "led12": on && module.reduction_decibels > 12.0,
               "noise_dbfs": (module.noise_decibels * 10.0).round() / 10.0, "learning": module.settings.learn})
    }
    fn read_meters(&self, visit: &mut dyn FnMut(&'static str, f32)) {
        let module = &self.dsp;
        let on = module.settings.insert && module.settings.noise_reduction;
        visit("red_db", (module.reduction_decibels * 10.0).round() / 10.0);
        visit("nr_led", super::flag_meter(on && module.reduction_decibels > 3.0));
        visit("led6", super::flag_meter(on && module.reduction_decibels > 6.0));
        visit("led12", super::flag_meter(on && module.reduction_decibels > 12.0));
        visit("noise_dbfs", (module.noise_decibels * 10.0).round() / 10.0);
        visit("learning", super::flag_meter(module.settings.learn));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(sample_count: usize, amplitude: f32, seed: &mut u32) -> Vec<f32> {
        (0..sample_count)
            .map(|_| {
                *seed ^= *seed << 13;
                *seed ^= *seed >> 17;
                *seed ^= *seed << 5;
                amplitude * ((*seed as f32 / u32::MAX as f32) * 2.0 - 1.0)
            })
            .collect()
    }
    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn unity_with_noise_reduction_out() {
        let mut reducer = M466S::new(48000.0);
        reducer.set(Settings { noise_reduction: false, ..Settings::default() });
        let dry: Vec<f32> = (0..9600).map(|sample_index| (sample_index as f32 * 0.05).sin() * 0.5).collect();
        let mut processed = dry.clone();
        reducer.process(&mut [&mut processed[..]]);
        // FRAME_LENGTH samples late, otherwise the same
        let lag = FRAME_LENGTH;
        let error = (lag..9600).map(|sample_index| (processed[sample_index] - dry[sample_index - lag]).abs()).fold(0.0, f32::max);
        assert!(error < 1e-3, "perfect reconstruction: {error}");
    }

    #[test]
    fn hiss_comes_down_a_tone_stays() {
        let mut seed = 1u32;
        let mut reducer = M466S::new(48000.0);
        reducer.set(Settings { reduction_decibels: 20.0, ..Settings::default() });
        // five seconds of hiss: ADAPT finds it
        let mut hiss = noise(240000, 0.05, &mut seed);
        reducer.process(&mut [&mut hiss[..]]);
        let tail = &hiss[200000..];
        let down = 20.0 * (rms(tail) / (0.05 / 3f32.sqrt())).log10();
        assert!(down < -10.0, "the hiss comes down: {down} dB");
        assert!(reducer.reduction_decibels > 6.0, "REDUCTION shows it: {}", reducer.reduction_decibels);
        // a tone over the hiss keeps its level
        let mut signal: Vec<f32> = noise(48000, 0.05, &mut seed).iter().enumerate().map(|(sample_index, hiss_sample)| hiss_sample + 0.3 * (2.0 * std::f32::consts::PI * 1000.0 * sample_index as f32 / 48000.0).sin()).collect();
        reducer.process(&mut [&mut signal[..]]);
        let kept = 20.0 * (rms(&signal[24000..]) / (0.3 / 2f32.sqrt())).log10();
        assert!(kept.abs() < 1.5, "the tone stays: {kept} dB");
    }

    #[test]
    fn learn_then_reduce() {
        let mut seed = 7u32;
        let mut reducer = M466S::new(48000.0);
        reducer.set(Settings { learn: true, adapt: false, ..Settings::default() });
        let mut hiss = noise(48000, 0.05, &mut seed);
        reducer.process(&mut [&mut hiss[..]]);
        assert!(rms(&hiss[9600..]) > 0.02, "while learning, nothing is taken away");
        reducer.set(Settings { learn: false, adapt: false, reduction_decibels: 12.0, ..Settings::default() });
        let mut hiss = noise(96000, 0.05, &mut seed);
        reducer.process(&mut [&mut hiss[..]]);
        let down = 20.0 * (rms(&hiss[48000..]) / (0.05 / 3f32.sqrt())).log10();
        assert!(down < -8.0 && down > -13.0, "down by about REDUCTION, no more: {down} dB");
    }

    #[test]
    fn hum_notches() {
        let mut reducer = M466S::new(48000.0);
        reducer.set(Settings { noise_reduction: false, hum: true, hum60: true, ..Settings::default() });
        let mut signal: Vec<f32> = (0..96000).map(|sample_index| 0.3 * (2.0 * std::f32::consts::PI * 60.0 * sample_index as f32 / 48000.0).sin()).collect();
        reducer.process(&mut [&mut signal[..]]);
        assert!(rms(&signal[48000..]) < 0.01, "60 Hz gone: {}", rms(&signal[48000..]));
    }
}

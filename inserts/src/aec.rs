// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! M705E (its id: AEC-1), an acoustic echo canceller (user, 2026-12-12: "i would like an echo cancelation … these should be in the
//! process rack"): a microphone (the program, every channel) hears the far end coming back out of a loudspeaker (the
//! KEY input, the far end's feed to that speaker, its channels summed). The AEC (Acoustic Echo Cancellation) learns the room's path from the KEY to
//! each microphone, its echo, and takes the echo it predicts away, leaving the talker in the room.
//!
//! The kind: the multi-delay block frequency-domain adaptive filter (partitioned, overlap-save; the one in most
//! conference phones): blocks of 256 samples, a 512-point FFT (Fast Fourier Transform), the TAIL (20 … 500 milliseconds of room) in partitions of 256;
//! NLMS (Normalised Least Mean Squares), each bin's step over the KEY's power in that bin across the whole tail; the gradient constrained (taps past a
//! block zeroed) two partitions a block, in turn. One filter per channel, one KEY for all.
//!
//!   ADAPT     how fast it learns, 0 … 100 % (0: frozen, the path it has)
//!   TAIL      how long a room it can cancel, 20 … 500 milliseconds
//!   SUPPRESS  the residual echo, taken down that much more while only the far end talks, 0 … 40 decibels
//!   KEY DELAY   the KEY held back 0 … 1000 milliseconds, when the KEY arrives earlier than its echo (a far speaker, a slow path)
//!   RESET     forget the room
//!
//! Double talk (both ends talking): once it has learned the room (6 decibels of echo gone), a block whose error jumps over
//! four times what is left of the echo is the room talking: it stops learning (and suppressing) until it falls back.
//! Two seconds of it on end is more likely the room changed (a microphone moved): it learns again, slowly. Nor does it
//! learn while the far
//! end is silent. Diverging (its echo far louder than the microphone for a while): it forgets and starts again.
//! 256 samples late (5.3 milliseconds at 48 kilohertz). Without a KEY, or IN out: straight through, not late.

use super::m466s::Fft;
use super::{flag_setting, number_setting, InsertProcessor};
use serde_json::{json, Map, Value};

const BLOCK_LENGTH: usize = 256;
const TRANSFORM_LENGTH: usize = 2 * BLOCK_LENGTH;
const BIN_COUNT: usize = BLOCK_LENGTH + 1;
const MAXIMUM_TAIL_MILLISECONDS: f32 = 500.0;
const MAXIMUM_KEY_MILLISECONDS: f32 = 1000.0;
/// far end under this (block RMS (Root Mean Square), about −80 decibels relative to full scale): nothing to learn from
const QUIET: f32 = 1e-4;

#[derive(Clone)]
struct ChannelState {
    /// the microphone's block coming in, the output going out (BLOCK_LENGTH late)
    input_queue: Vec<f32>,
    output_queue: Vec<f32>,
    /// the filter: partition_count partitions of BIN_COUNT bins
    filter_real: Vec<Vec<f32>>,
    filter_imaginary: Vec<Vec<f32>>,
    /// smoothed powers: microphone, error, echo estimate
    microphone_power: f32,
    error_power: f32,
    echo_power: f32,
    gain: f32,
    diverging: u32,
    /// the error left once learned (the double-talk reference), blocks of double talk on end
    error_reference: f32,
    microphone_reference: f32,
    double_talk_blocks: u32,
}

impl ChannelState {
    fn new(partition_count: usize) -> ChannelState {
        ChannelState { input_queue: vec![0.0; BLOCK_LENGTH], output_queue: vec![0.0; BLOCK_LENGTH], filter_real: vec![vec![0.0; BIN_COUNT]; partition_count], filter_imaginary: vec![vec![0.0; BIN_COUNT]; partition_count], microphone_power: 0.0, error_power: 0.0, echo_power: 0.0, gain: 1.0, diverging: 0, error_reference: 0.0, microphone_reference: 0.0, double_talk_blocks: 0 }
    }
    fn forget(&mut self) {
        self.filter_real.iter_mut().chain(self.filter_imaginary.iter_mut()).for_each(|filter| filter.fill(0.0));
        self.microphone_power = 0.0;
        self.error_power = 0.0;
        self.echo_power = 0.0;
        self.diverging = 0;
        self.error_reference = 0.0;
        self.microphone_reference = 0.0;
        self.double_talk_blocks = 0;
    }
}

/// The M705E Echo Canceller: one filter for each microphone channel, one KEY (the far end) for all.
pub struct EchoCanceller {
    insert: bool,
    adapt: f32,
    tail_milliseconds: f32,
    suppress_decibels: f32,
    key_delay_milliseconds: f32,
    rate: u32,
    partition_count: usize,
    position: usize,
    channel_states: Vec<ChannelState>,
    /// the KEY: its delay line, the block coming in, the last two blocks (the FFT's frame)
    key_line: Vec<f32>,
    key_write: usize,
    key_queue: Vec<f32>,
    key_frame: Vec<f32>,
    /// the KEY's spectra, newest first (a ring: key_spectrum_real[(head + partition) % partition_count] is `partition` blocks old), and each one's power per bin
    key_spectrum_real: Vec<Vec<f32>>,
    key_spectrum_imaginary: Vec<Vec<f32>>,
    key_spectrum_power: Vec<Vec<f32>>,
    head: usize,
    /// Σ over the tail of the KEY's power, per bin
    key_power_sum: Vec<f32>,
    /// the KEY's power per bin smoothed over blocks, and each bin's step from it
    key_power_smoothed: Vec<f32>,
    step_size: Vec<f32>,
    turn: usize,
    double_talk_hold: u32,
    far: bool,
    double_talk: bool,
    erle_decibels: f32,
    key_decibels_full_scale: f32,
    keyed_now: bool,
    // scratch
    fft: Fft,
    work_real: Vec<f32>,
    work_imaginary: Vec<f32>,
}

impl EchoCanceller {
    /// Makes an echo canceller, IN lit, with the defaults: ADAPT 70 %, TAIL 200 milliseconds, SUPPRESS 12 decibels, KEY DELAY 0 milliseconds.
    pub fn new() -> EchoCanceller {
        let mut canceller = EchoCanceller {
            insert: true, adapt: 70.0, tail_milliseconds: 200.0, suppress_decibels: 12.0, key_delay_milliseconds: 0.0,
            rate: 0, partition_count: 1, position: 0, channel_states: Vec::new(),
            key_line: Vec::new(), key_write: 0, key_queue: vec![0.0; BLOCK_LENGTH], key_frame: vec![0.0; TRANSFORM_LENGTH],
            key_spectrum_real: Vec::new(), key_spectrum_imaginary: Vec::new(), key_spectrum_power: Vec::new(), head: 0, key_power_sum: vec![0.0; BIN_COUNT], key_power_smoothed: vec![0.0; BIN_COUNT], step_size: vec![0.0; BIN_COUNT],
            turn: 0, double_talk_hold: 0, far: false, double_talk: false, erle_decibels: 0.0, key_decibels_full_scale: -120.0, keyed_now: false,
            fft: Fft::new(TRANSFORM_LENGTH), work_real: vec![0.0; TRANSFORM_LENGTH], work_imaginary: vec![0.0; TRANSFORM_LENGTH],
        };
        canceller.size(48000, 0);
        canceller
    }

    /// (Re)size for a rate, a channel count and the TAIL: everything learned goes.
    fn size(&mut self, rate: u32, channel_count: usize) {
        self.rate = rate;
        self.partition_count = ((self.tail_milliseconds * rate as f32 / 1000.0 / BLOCK_LENGTH as f32).ceil() as usize).max(1);
        self.channel_states = vec![ChannelState::new(self.partition_count); channel_count];
        self.key_line = vec![0.0; (MAXIMUM_KEY_MILLISECONDS * rate as f32 / 1000.0) as usize + 1];
        self.key_write = 0;
        self.key_queue.fill(0.0);
        self.key_frame.fill(0.0);
        self.key_spectrum_real = vec![vec![0.0; BIN_COUNT]; self.partition_count];
        self.key_spectrum_imaginary = vec![vec![0.0; BIN_COUNT]; self.partition_count];
        self.key_spectrum_power = vec![vec![0.0; BIN_COUNT]; self.partition_count];
        self.key_power_sum.fill(0.0);
        self.key_power_smoothed.fill(0.0);
        self.head = 0;
        self.position = 0;
        self.turn = 0;
        self.erle_decibels = 0.0;
    }

    /// One block: the KEY's new spectrum, then each channel's echo taken away and its filter learned.
    fn block(&mut self) {
        let partition_count = self.partition_count;
        // the KEY's frame: the last block and this one
        self.key_frame.copy_within(BLOCK_LENGTH.., 0);
        self.key_frame[BLOCK_LENGTH..].copy_from_slice(&self.key_queue);
        let key_rms = (self.key_queue.iter().map(|key_sample| key_sample * key_sample).sum::<f32>() / BLOCK_LENGTH as f32).sqrt();
        self.head = (self.head + partition_count - 1) % partition_count;
        let newest = self.head;
        self.work_real.copy_from_slice(&self.key_frame);
        self.work_imaginary.fill(0.0);
        self.fft.run(&mut self.work_real, &mut self.work_imaginary, false);
        for bin in 0..BIN_COUNT {
            self.key_power_sum[bin] -= self.key_spectrum_power[newest][bin];
            let power = self.work_real[bin] * self.work_real[bin] + self.work_imaginary[bin] * self.work_imaginary[bin];
            self.key_spectrum_real[newest][bin] = self.work_real[bin];
            self.key_spectrum_imaginary[newest][bin] = self.work_imaginary[bin];
            self.key_spectrum_power[newest][bin] = power;
            self.key_power_sum[bin] += power;
            self.key_power_smoothed[bin] = if self.key_power_smoothed[bin] == 0.0 { power } else { 0.9 * self.key_power_smoothed[bin] + 0.1 * power };
        }
        self.far = key_rms > QUIET;
        // the step: NLMS over the tail's power per bin (δ keeps a silent bin from blowing up)
        let step = self.adapt / 100.0 * 0.35;
        let delta = 1e-9 * (partition_count * TRANSFORM_LENGTH * BLOCK_LENGTH) as f32;
        // each bin's step: μ over the tail's power in it (its smoothed power × the partitions; never under a hundredth
        // of the average bin's, so a bin the KEY barely reaches cannot take a giant step)
        let mean = self.key_power_smoothed.iter().sum::<f32>() / BIN_COUNT as f32;
        for bin in 0..BIN_COUNT {
            let bin_power = (partition_count as f32 * self.key_power_smoothed[bin]).max(self.key_power_sum[bin]).max(0.01 * partition_count as f32 * mean);
            // |X_k|² ≈ 2N·σ² a frame, so 2μ / (P·|X|²) = μ / (L·σ²), the NLMS step over a tail of L = P·N taps
            self.step_size[bin] = 2.0 * step / (bin_power + delta);
        }
        let suppression = 10f32.powf(-self.suppress_decibels / 20.0);
        let (work_real, work_imaginary, fft) = (&mut self.work_real, &mut self.work_imaginary, &mut self.fft);
        let mut any_double_talk = false;
        let (mut erle_sum, mut erle_count) = (0f32, 0usize);
        let constrain = [self.turn % partition_count, (self.turn + 1) % partition_count];
        self.turn = (self.turn + 2) % partition_count;
        for channel in self.channel_states.iter_mut() {
            // the echo it predicts: Σ W_p · X_p, back to time, its last BLOCK_LENGTH samples
            work_real.fill(0.0);
            work_imaginary.fill(0.0);
            for partition in 0..partition_count {
                let ring_slot = (newest + partition) % partition_count;
                // every slice cut to BIN_COUNT, so the loop runs without bounds checks (and vectorizes)
                let (key_spectrum_real, key_spectrum_imaginary, filter_real, filter_imaginary) = (&self.key_spectrum_real[ring_slot][..BIN_COUNT], &self.key_spectrum_imaginary[ring_slot][..BIN_COUNT], &channel.filter_real[partition][..BIN_COUNT], &channel.filter_imaginary[partition][..BIN_COUNT]);
                let (estimate_real, estimate_imaginary) = (&mut work_real[..BIN_COUNT], &mut work_imaginary[..BIN_COUNT]);
                for bin in 0..BIN_COUNT {
                    estimate_real[bin] += filter_real[bin] * key_spectrum_real[bin] - filter_imaginary[bin] * key_spectrum_imaginary[bin];
                    estimate_imaginary[bin] += filter_real[bin] * key_spectrum_imaginary[bin] + filter_imaginary[bin] * key_spectrum_real[bin];
                }
            }
            for bin in 1..BLOCK_LENGTH {
                work_real[TRANSFORM_LENGTH - bin] = work_real[bin];
                work_imaginary[TRANSFORM_LENGTH - bin] = -work_imaginary[bin];
            }
            fft.run(work_real, work_imaginary, true);
            let (mut block_microphone_power, mut block_error_power, mut block_echo_power) = (0f32, 0f32, 0f32);
            let mut error_block = [0f32; BLOCK_LENGTH];
            for sample_index in 0..BLOCK_LENGTH {
                let echo_sample = work_real[BLOCK_LENGTH + sample_index] / TRANSFORM_LENGTH as f32;
                let microphone_sample = channel.input_queue[sample_index];
                error_block[sample_index] = microphone_sample - echo_sample;
                block_microphone_power += microphone_sample * microphone_sample;
                block_error_power += error_block[sample_index] * error_block[sample_index];
                block_echo_power += echo_sample * echo_sample;
            }
            channel.microphone_power = 0.9 * channel.microphone_power + 0.1 * block_microphone_power;
            channel.error_power = 0.9 * channel.error_power + 0.1 * block_error_power;
            channel.echo_power = 0.9 * channel.echo_power + 0.1 * block_echo_power;
            let channel_erle = 10.0 * ((channel.microphone_power + 1e-12) / (channel.error_power + 1e-12)).log10();
            // double talk: learned, and the error four times over what is usually left (2 s on end: the room changed)
            let learned = channel.microphone_reference > 4.0 * channel.error_reference;
            let jump = self.far && learned && block_error_power > 4.0 * channel.error_reference + 1e-10;
            channel.double_talk_blocks = if jump { channel.double_talk_blocks + 1 } else { 0 };
            let moved = channel.double_talk_blocks as f32 * BLOCK_LENGTH as f32 > 2.0 * self.rate as f32;
            let double_talk = jump && !moved;
            if self.far && !jump {
                channel.error_reference = if channel.error_reference == 0.0 { block_error_power } else { 0.95 * channel.error_reference + 0.05 * block_error_power };
                channel.microphone_reference = if channel.microphone_reference == 0.0 { block_microphone_power } else { 0.95 * channel.microphone_reference + 0.05 * block_microphone_power };
            }
            let channel_step = if moved { 0.25 } else { 1.0 };
            any_double_talk |= double_talk;
            if self.far {
                erle_sum += channel_erle;
                erle_count += 1;
            }
            // diverging: its echo far louder than the microphone, block after block
            channel.diverging = if channel.echo_power > 10.0 * channel.microphone_power + 1e-9 { channel.diverging + 1 } else { 0 };
            if channel.diverging > 20 {
                channel.forget();
            }
            // learn: E = FFT([0, e]); W_p += μ · conj(X_p) · E / Σ|X|²
            if step > 0.0 && self.far && !double_talk && self.double_talk_hold == 0 {
                work_real[..BLOCK_LENGTH].fill(0.0);
                work_real[BLOCK_LENGTH..].copy_from_slice(&error_block);
                work_imaginary.fill(0.0);
                fft.run(work_real, work_imaginary, false);
                let (error_real, error_imaginary, step_size) = (&work_real[..BIN_COUNT], &work_imaginary[..BIN_COUNT], &self.step_size[..BIN_COUNT]);
                for partition in 0..partition_count {
                    let ring_slot = (newest + partition) % partition_count;
                    let (key_spectrum_real, key_spectrum_imaginary) = (&self.key_spectrum_real[ring_slot][..BIN_COUNT], &self.key_spectrum_imaginary[ring_slot][..BIN_COUNT]);
                    let (filter_real, filter_imaginary) = (&mut channel.filter_real[partition][..BIN_COUNT], &mut channel.filter_imaginary[partition][..BIN_COUNT]);
                    for bin in 0..BIN_COUNT {
                        let bin_step = step_size[bin] * channel_step;
                        filter_real[bin] += bin_step * (key_spectrum_real[bin] * error_real[bin] + key_spectrum_imaginary[bin] * error_imaginary[bin]);
                        filter_imaginary[bin] += bin_step * (key_spectrum_real[bin] * error_imaginary[bin] - key_spectrum_imaginary[bin] * error_real[bin]);
                    }
                }
                // the gradient constraint, two partitions in turn: back to time, the second half zeroed, forward
                for &partition in &constrain {
                    work_real[..BIN_COUNT].copy_from_slice(&channel.filter_real[partition]);
                    work_imaginary[..BIN_COUNT].copy_from_slice(&channel.filter_imaginary[partition]);
                    for bin in 1..BLOCK_LENGTH {
                        work_real[TRANSFORM_LENGTH - bin] = work_real[bin];
                        work_imaginary[TRANSFORM_LENGTH - bin] = -work_imaginary[bin];
                    }
                    fft.run(work_real, work_imaginary, true);
                    for value in work_real[BLOCK_LENGTH..].iter_mut() {
                        *value = 0.0;
                    }
                    for value in work_real[..BLOCK_LENGTH].iter_mut() {
                        *value /= TRANSFORM_LENGTH as f32;
                    }
                    work_imaginary.fill(0.0);
                    fft.run(work_real, work_imaginary, false);
                    channel.filter_real[partition].copy_from_slice(&work_real[..BIN_COUNT]);
                    channel.filter_imaginary[partition].copy_from_slice(&work_imaginary[..BIN_COUNT]);
                }
            }
            // the residual: down by SUPPRESS while only the far end talks, back up at once when the room talks
            let target = if self.far && !double_talk && self.double_talk_hold == 0 { suppression } else { 1.0 };
            for sample_index in 0..BLOCK_LENGTH {
                let glide = if target < channel.gain { 0.002 } else { 0.05 };
                channel.gain += (target - channel.gain) * glide;
                channel.output_queue[sample_index] = error_block[sample_index] * channel.gain;
            }
        }
        self.double_talk_hold = if any_double_talk { 8 } else { self.double_talk_hold.saturating_sub(1) };
        self.double_talk = self.double_talk_hold > 0 && self.far;
        if erle_count > 0 {
            let mean = erle_sum / erle_count as f32;
            self.erle_decibels = 0.8 * self.erle_decibels + 0.2 * mean.clamp(-20.0, 60.0);
        }
        self.key_decibels_full_scale = 20.0 * key_rms.max(1e-6).log10();
    }

    fn run(&mut self, channels: &mut [&mut [f32]], key: &[&[f32]]) {
        let frames = channels.first().map_or(0, |channel| channel.len());
        let key_line_length = self.key_line.len();
        let key_delay_samples = ((self.key_delay_milliseconds * self.rate as f32 / 1000.0).round() as usize).min(key_line_length - 1);
        let key_channel_count = key.len().max(1) as f32;
        for frame_index in 0..frames {
            // the KEY, its channels summed, held back KEY DELAY
            let key_sample: f32 = key.iter().map(|channel| channel.get(frame_index).copied().unwrap_or(0.0)).sum::<f32>() / key_channel_count;
            self.key_line[self.key_write] = key_sample;
            self.key_queue[self.position] = self.key_line[(self.key_write + key_line_length - key_delay_samples) % key_line_length];
            self.key_write = (self.key_write + 1) % key_line_length;
            for (channel, channel_state) in channels.iter_mut().zip(self.channel_states.iter_mut()) {
                channel_state.input_queue[self.position] = channel[frame_index];
                channel[frame_index] = channel_state.output_queue[self.position];
            }
            self.position += 1;
            if self.position == BLOCK_LENGTH {
                self.position = 0;
                self.block();
            }
        }
    }
}

impl InsertProcessor for EchoCanceller {
    fn process(&mut self, _sample_rate: u32, _channels: &mut [&mut [f32]]) {
        // no KEY: nothing to cancel, straight through
        self.keyed_now = false;
        self.far = false;
        self.double_talk = false;
    }
    fn process_keyed(&mut self, sample_rate: u32, channels: &mut [&mut [f32]], key: &[&[f32]]) {
        if sample_rate == 0 || key.is_empty() {
            return self.process(sample_rate, channels);
        }
        if sample_rate != self.rate || self.channel_states.len() != channels.len() {
            self.size(sample_rate, channels.len());
        }
        self.keyed_now = true;
        if !self.insert {
            return;
        }
        self.run(channels, key);
    }
    fn keyed(&self) -> bool {
        true
    }
    fn settings(&self) -> Value {
        json!({"insert": self.insert, "adapt": self.adapt, "tail_ms": self.tail_milliseconds, "suppress_db": self.suppress_decibels, "key_ms": self.key_delay_milliseconds, "reset": false})
    }
    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        let mut tail = self.tail_milliseconds;
        let mut reset = false;
        let mut staged = (self.insert, self.adapt, self.suppress_decibels, self.key_delay_milliseconds);
        for (key, value) in changes {
            match key.as_str() {
                "insert" => staged.0 = flag_setting(key, value)?,
                "adapt" => staged.1 = number_setting(key, value, 0.0, 100.0)?,
                "suppress_db" => staged.2 = number_setting(key, value, 0.0, 40.0)?,
                "key_ms" => staged.3 = number_setting(key, value, 0.0, MAXIMUM_KEY_MILLISECONDS)?.round(),
                "tail_ms" => tail = number_setting(key, value, 20.0, MAXIMUM_TAIL_MILLISECONDS)?.round(),
                // a key, not a state: pressed, the room is forgotten
                "reset" => reset = flag_setting(key, value)?,
                _ => return Err(format!("M705E has no control '{key}'")),
            }
        }
        (self.insert, self.adapt, self.suppress_decibels, self.key_delay_milliseconds) = staged;
        if tail != self.tail_milliseconds {
            self.tail_milliseconds = tail;
            let channel_count = self.channel_states.len();
            self.size(self.rate, channel_count);
        } else if reset {
            self.channel_states.iter_mut().for_each(ChannelState::forget);
            self.erle_decibels = 0.0;
        }
        Ok(())
    }
    fn meters(&self) -> Value {
        let on = self.insert && self.keyed_now;
        json!({"lamp": self.insert, "far": on && self.far, "dt": on && self.double_talk, "keyed": self.keyed_now,
               "erle_db": if on { self.erle_decibels } else { 0.0 }, "key_dbfs": self.key_decibels_full_scale,
               "cancel6": on && self.erle_decibels > 6.0, "cancel20": on && self.erle_decibels > 20.0,
               "latency_ms": BLOCK_LENGTH as f32 * 1000.0 / self.rate.max(1) as f32})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a noise source (xorshift), white, about −10 decibels relative to full scale
    fn noise(sample_count: usize, seed: u32) -> Vec<f32> {
        let mut state = seed;
        (0..sample_count).map(|_| { state ^= state << 13; state ^= state >> 17; state ^= state << 5; (state as f32 / u32::MAX as f32 - 0.5) * 0.6 }).collect()
    }

    /// the room: a few reflections, the first 3 milliseconds late
    fn room(dry: &[f32]) -> Vec<f32> {
        let taps = [(144usize, 0.5f32), (400, -0.3), (1100, 0.2), (3000, -0.1), (6000, 0.05)];
        (0..dry.len()).map(|sample_index| taps.iter().filter(|(delay, _)| sample_index >= *delay).map(|(delay, gain)| gain * dry[sample_index - delay]).sum()).collect()
    }

    fn run(canceller: &mut EchoCanceller, microphone: &[f32], key: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        for (microphone_block, key_block) in microphone.chunks(480).zip(key.chunks(480)) {
            let mut block = microphone_block.to_vec();
            canceller.process_keyed(48000, &mut [&mut block], &[key_block]);
            out.extend(block);
        }
        out
    }

    fn power(samples: &[f32]) -> f32 {
        samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32
    }

    #[test]
    fn learns_the_room_and_cancels_its_echo() {
        let mut canceller = EchoCanceller::new();
        canceller.set(json!({"suppress_db": 0.0, "adapt": 100.0}).as_object().unwrap()).unwrap();
        let far = noise(48000 * 4, 7);
        let microphone = room(&far);
        let out = run(&mut canceller, &microphone, &far);
        // the last second, against the microphone (the output is BLOCK_LENGTH late)
        let length = out.len();
        let erle = 10.0 * (power(&microphone[length - 48000 - BLOCK_LENGTH..length - BLOCK_LENGTH]) / power(&out[length - 48000..])).log10();
        assert!(erle > 25.0, "ERLE {erle:.1} dB");
        assert!(canceller.meters()["cancel20"].as_bool().unwrap(), "{}", canceller.meters());
    }

    #[test]
    fn keeps_the_talker_in_the_room() {
        // the room learned, then the near end talks over the far end: the talker comes through (not cancelled)
        let mut canceller = EchoCanceller::new();
        canceller.set(json!({"suppress_db": 0.0}).as_object().unwrap()).unwrap();
        let far = noise(48000 * 5, 7);
        let near = noise(48000 * 5, 99);
        let echo = room(&far);
        let microphone: Vec<f32> = (0..far.len()).map(|sample_index| echo[sample_index] + if sample_index >= 48000 * 3 { near[sample_index] } else { 0.0 }).collect();
        let out = run(&mut canceller, &microphone, &far);
        let length = out.len();
        // the last second: the output ≈ the talker (within 1 decibel), the echo gone
        let talker = &near[length - 48000 - BLOCK_LENGTH..length - BLOCK_LENGTH];
        let residual: Vec<f32> = out[length - 48000..].iter().zip(talker).map(|(output_sample, talker_sample)| output_sample - talker_sample).collect();
        let signal_to_noise_decibels = 10.0 * (power(talker) / power(&residual)).log10();
        assert!(signal_to_noise_decibels > 15.0, "talker over residual {signal_to_noise_decibels:.1} dB");
    }

    #[test]
    fn no_key_is_straight_through() {
        let mut canceller = EchoCanceller::new();
        let mut block = vec![0.25f32; 64];
        canceller.process(48000, &mut [&mut block]);
        assert!(block.iter().all(|&sample| sample == 0.25));
        canceller.process_keyed(48000, &mut [&mut block], &[]);
        assert!(block.iter().all(|&sample| sample == 0.25));
        assert!(canceller.set(json!({"tail_ms": 600.0}).as_object().unwrap()).is_err());
        canceller.set(json!({"tail_ms": 100.0, "reset": true}).as_object().unwrap()).unwrap();
        assert_eq!(canceller.settings()["tail_ms"], json!(100.0));
    }
}


// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The REVERB rack's two reverbs and their remotes (user, 2026-12-09: "a new rack of Processors. inside there will be
//! RBX30 this is a stereo remote control for a LEFT and right … a reverb remote for BX20 and then another for REMT
//! that is a plate reverb that has a long and short button").
//!
//! M465S (its id: RBX30): a stereo spring. Each side its own tank: the dry signal through a chain of eight steep allpasses (the
//! spring's dispersion, its chirp), then four damped feedback combs and two allpasses (Schroeder–Moorer), rolled off
//! above 4.5 kilohertz as a spring is. DECAY LEFT and RIGHT (2 … 4.5 s, the remote's two knobs) each tank's T60: a comb of
//! delay d samples feeds back g = 10^(−3·d / (T60·rate)), so every comb falls 60 decibels in T60.
//!
//! M465P (its id: REMT): a plate. Eight damped combs and four allpasses a side, denser and brighter (damping above 9 kilohertz), the right
//! side's delays spread 23 samples from the left's for width. LONG / SHORT (the remote's two keys) move the damper:
//! it travels as a motor drives it, about 3 s end to end, the T60 following it (4.5 s open … 1.8 s against the plate);
//! the VU (Volume Unit) on the remote shows where it is (user, 2026-12-09: "the remt needs a vertical vu meter showing the amount
//! of dampening"): `vu` −20 (open, LONG) … +3 (fully damped, SHORT).
//!
//! M465M: the mono plate (user, 2026-12-17: "a new PLATE module that is 2 module wide. it is a mono plate", the handwheel
//! over the steel plate "Nachhallzeit / Reverberation time / f = 500 hertz" its only control, "each turn of the crank
//! removes an amount of baffle", then their mock-up: one full turn of the wheel from the 4 s stop to the 1 s stop).
//! One plate tank for every channel (their sum in, the same return out to each). REVERBERATION TIME 1 … 4 s, the T60 the wheel sets
//! and the pointer shows (`rt`). MIX stays 30 %, IN lit (no keys on the plate).
//!
//! M465T: the stereo plate (user, 2026-12-17: "the last 2 are stereo plates"): the M465M's handwheel and scale over a
//! plate tank a side (the M465P's tanks, the right 23 samples spread from the left). REVERBERATION TIME 1 … 4 s on both sides (`rt`).
//!
//! All: the return mixed in at MIX (a send of 0 … 100 % wet, default 30 %) over the dry; IN the remote's lamp (out:
//! straight through). Meters: `lamp` (in), `tail_dbfs` (the return's level), `ret_l` / `ret_r` (each side's, in VU).

use super::{flag_setting, number_setting, InsertProcessor};
use serde_json::{json, Map, Value};

struct Comb { buffer: Vec<f32>, position: usize, low_pass: f32, feedback: f32, damper: f32 }
impl Comb {
    fn new(length: usize, damper: f32) -> Comb { Comb { buffer: vec![0.0; length.max(1)], position: 0, low_pass: 0.0, feedback: 0.0, damper } }
    fn tune(&mut self, decay_seconds: f32, rate: f32) { self.feedback = 10f32.powf(-3.0 * self.buffer.len() as f32 / (decay_seconds * rate)); }
    #[inline]
    fn run(&mut self, input: f32) -> f32 {
        let output = self.buffer[self.position];
        self.low_pass = output + self.damper * (self.low_pass - output);
        self.buffer[self.position] = input + self.low_pass * self.feedback;
        self.position = (self.position + 1) % self.buffer.len();
        output
    }
}
struct Allpass { buffer: Vec<f32>, position: usize, feedback: f32 }
impl Allpass {
    fn new(length: usize, gain: f32) -> Allpass { Allpass { buffer: vec![0.0; length.max(1)], position: 0, feedback: gain } }
    #[inline]
    fn run(&mut self, input: f32) -> f32 {
        let delayed = self.buffer[self.position];
        let stored = input + self.feedback * delayed;
        self.buffer[self.position] = stored;
        self.position = (self.position + 1) % self.buffer.len();
        delayed - self.feedback * stored
    }
}

/// One side's tank: dispersion (spring only), combs, allpasses, a tone roll-off.
struct Tank { dispersion: Vec<Allpass>, combs: Vec<Comb>, allpasses: Vec<Allpass>, tone: f32, low_pass: f32 }
impl Tank {
    fn new(rate: f32, plate: bool, spread: usize) -> Tank {
        let scale = rate / 44100.0;
        let scaled_length = |base: usize| ((base + spread) as f32 * scale) as usize;
        let (combs, allpass_lengths): (&[usize], &[usize]) =
            if plate { (&[1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617], &[556, 441, 341, 225]) } else { (&[1309, 1451, 1613, 1777], &[389, 167]) };
        let damper = if plate { (-2.0 * std::f32::consts::PI * 9000.0 / rate).exp() * 0.35 } else { (-2.0 * std::f32::consts::PI * 4500.0 / rate).exp() * 0.6 };
        Tank {
            dispersion: if plate { Vec::new() } else { (0..8).map(|stage| Allpass::new(((3 + stage) as f32 * scale) as usize, 0.62)).collect() },
            combs: combs.iter().map(|&length| Comb::new(scaled_length(length), damper)).collect(),
            allpasses: allpass_lengths.iter().map(|&length| Allpass::new(scaled_length(length), 0.5)).collect(),
            tone: (-2.0 * std::f32::consts::PI * if plate { 12000.0 } else { 4500.0 } / rate).exp(),
            low_pass: 0.0,
        }
    }
    fn tune(&mut self, decay_seconds: f32, rate: f32) { self.combs.iter_mut().for_each(|comb| comb.tune(decay_seconds, rate)); }
    #[inline]
    fn run(&mut self, sample: f32) -> f32 {
        let mut sample = sample * 0.25;
        for allpass in &mut self.dispersion { sample = allpass.run(sample); }
        let mut output = 0.0;
        for comb in &mut self.combs { output += comb.run(sample); }
        output /= self.combs.len() as f32 / 4.0;
        for allpass in &mut self.allpasses { output = allpass.run(output); }
        self.low_pass = output + self.tone * (self.low_pass - output);
        self.low_pass
    }
}

/// The M465S Stereo Spring Reverb or the M465P Plate Reverb, with its remote's settings: each channel has its own tank.
pub struct Reverb {
    plate: bool,
    rate: u32,
    tanks: Vec<Tank>,
    insert: bool,
    mix: f32,
    /// M465S: [left, right] T60; M465P: long or short
    decay: [f32; 2],
    long: bool,
    /// M465M: one tank for all channels
    mono: bool,
    /// M465M / M465T: the T60 set by the handwheel (1 … 4 s), no damper
    wheel: bool,
    reverberation_time: f32,
    /// M465P: the damper, 0 open (LONG) … 1 against the plate (SHORT), moving toward where the keys want it
    damper: f32,
    tail: f32,
    /// the return's level a side (left: the even channels, right: the odd), for the remote's two square meters
    returns: [f32; 2],
}

impl Reverb {
    fn new(plate: bool) -> Reverb {
        Reverb { plate, rate: 0, tanks: Vec::new(), insert: true, mix: 30.0, decay: [3.0, 3.0], long: true, mono: false, wheel: false, reverberation_time: 2.5, damper: 0.0, tail: 0.0, returns: [0.0; 2] }
    }
    /// Makes the M465S: a spring a side, DECAY LEFT and RIGHT 3 s, MIX 30 %, IN lit.
    pub fn spring() -> Reverb { Reverb::new(false) }
    /// Makes the M465P: a plate a side, LONG, MIX 30 %, IN lit.
    pub fn plate() -> Reverb { Reverb::new(true) }
    /// Makes the M465M: one plate for all channels, the wheel at 2.5 s, MIX 30 %, IN lit.
    pub fn mono_plate() -> Reverb { Reverb { mono: true, wheel: true, ..Reverb::new(true) } }
    /// Makes the M465T: a plate a side, the wheel at 2.5 s, MIX 30 %, IN lit.
    pub fn stereo_plate() -> Reverb { Reverb { wheel: true, ..Reverb::new(true) } }
    fn decay_time(&self, side: usize) -> f32 { if self.wheel { self.reverberation_time } else if self.plate { 4.5 - self.damper * (4.5 - 1.8) } else { self.decay[side.min(1)] } }
    fn build(&mut self, channel_count: usize) {
        let rate = self.rate as f32;
        self.tanks = (0..if self.mono { channel_count.min(1) } else { channel_count }).map(|channel_index| Tank::new(rate, self.plate, if channel_index % 2 == 1 { 23 } else { 0 })).collect();
        self.retune();
    }
    fn retune(&mut self) {
        let rate = self.rate as f32;
        let decay_times: Vec<f32> = (0..self.tanks.len()).map(|tank_index| self.decay_time(tank_index % 2)).collect();
        self.tanks.iter_mut().zip(decay_times).for_each(|(tank, decay_seconds)| tank.tune(decay_seconds, rate));
    }
}

impl InsertProcessor for Reverb {
    fn process(&mut self, sample_rate: u32, channels: &mut [&mut [f32]]) {
        if sample_rate == 0 { return; }
        if sample_rate != self.rate || self.tanks.len() != if self.mono { channels.len().min(1) } else { channels.len() } { self.rate = sample_rate; self.build(channels.len()); }
        // the damper moves a third of its travel a second (a motor), the tanks retuned as it goes
        if self.plate && !self.wheel {
            let want = if self.long { 0.0 } else { 1.0 };
            if self.damper != want {
                let step = channels.first().map_or(0, |channel| channel.len()) as f32 / sample_rate as f32 / 3.0;
                self.damper = if want > self.damper { (self.damper + step).min(want) } else { (self.damper - step).max(want) };
                self.retune();
            }
        }
        if !self.insert { self.tail *= 0.5; self.returns.iter_mut().for_each(|level| *level *= 0.5); return; }
        let (wet, dry) = (self.mix / 100.0, 1.0 - 0.5 * self.mix / 100.0);
        let mut peak = 0f32;
        let mut side = [0f32; 2];
        // the mono plate: the channels' sum into its one tank, the same return to each
        if self.mono {
            if let Some(tank) = self.tanks.first_mut() {
                let frame_count = channels.iter().map(|channel| channel.len()).min().unwrap_or(0);
                let share = 1.0 / channels.len().max(1) as f32;
                for frame_index in 0..frame_count {
                    let reverb_return = tank.run(channels.iter().map(|channel| channel[frame_index]).sum::<f32>() * share);
                    peak = peak.max(reverb_return.abs());
                    for channel in channels.iter_mut() { channel[frame_index] = channel[frame_index] * dry + reverb_return * wet; }
                }
            }
            side = [peak; 2];
        } else {
        for (channel_index, (channel, tank)) in channels.iter_mut().zip(self.tanks.iter_mut()).enumerate() {
            for sample in channel.iter_mut() {
                let reverb_return = tank.run(*sample);
                peak = peak.max(reverb_return.abs());
                side[channel_index % 2] = side[channel_index % 2].max(reverb_return.abs());
                *sample = *sample * dry + reverb_return * wet;
            }
        }
        }
        self.tail = self.tail.max(peak) * 0.9 + peak * 0.1;
        // a mono source: its one tank shows on both meters
        if channels.len() == 1 { side[1] = side[0]; }
        for (level, side_peak) in self.returns.iter_mut().zip(side) { *level = level.max(side_peak) * 0.9 + side_peak * 0.1; }
    }
    fn settings(&self) -> Value {
        if self.wheel { json!({"insert": self.insert, "mix": self.mix, "rt": self.reverberation_time}) }
        else if self.plate { json!({"insert": self.insert, "mix": self.mix, "length": if self.long { 1 } else { 0 }}) }
        else { json!({"insert": self.insert, "mix": self.mix, "decay_l": self.decay[0], "decay_r": self.decay[1]}) }
    }
    fn set(&mut self, changes: &Map<String, Value>) -> Result<(), String> {
        let id = if self.mono { "M465M" } else if self.wheel { "M465T" } else if self.plate { "M465P" } else { "M465S" };
        for (key, value) in changes {
            match (key.as_str(), self.plate) {
                // the handwheel: one turn from the 4 s stop to the 1 s stop
                ("rt", true) if self.wheel => self.reverberation_time = number_setting(key, value, 1.0, 4.0)?,
                ("insert", _) => self.insert = flag_setting(key, value)?,
                ("mix", _) => self.mix = number_setting(key, value, 0.0, 100.0)?,
                ("decay_l", false) => self.decay[0] = number_setting(key, value, 2.0, 4.5)?,
                ("decay_r", false) => self.decay[1] = number_setting(key, value, 2.0, 4.5)?,
                // LONG (1) or SHORT (0): the remote's two keys, one in at a time
                ("length", true) if !self.wheel => self.long = number_setting(key, value, 0.0, 1.0)? >= 0.5,
                _ => return Err(format!("{id} has no control '{key}'")),
            }
        }
        if self.rate > 0 { self.retune(); }
        Ok(())
    }
    fn meters(&self) -> Value {
        let tail_decibels = if self.tail > 1e-6 { 20.0 * self.tail.log10() } else { -120.0 };
        // ret_l / ret_r: each side's return in VU (0 VU = −18 decibels relative to full scale), the M465S's two square meters
        let vu = |level: f32| if level > 1e-6 { ((20.0 * level.log10() + 18.0) * 10.0).round() / 10.0 } else { -40.0 };
        json!({"ret_l": vu(self.returns[0]), "ret_r": vu(self.returns[1]), "lamp": self.insert, "tail_dbfs": (tail_decibels * 10.0).round() / 10.0, "long": self.plate && self.long, "short": self.plate && !self.long,
               "vu": if self.plate { ((-20.0 + 23.0 * self.damper) * 10.0).round() / 10.0 } else { -20.0 }, "damp": (self.damper * 100.0).round() / 100.0, "rt": (self.decay_time(0) * 100.0).round() / 100.0})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_sets_the_mono_plates_tail() {
        let mut short_plate = Reverb::mono_plate();
        short_plate.set(json!({"rt": 1}).as_object().unwrap()).unwrap();
        let mut long_plate = Reverb::mono_plate();
        long_plate.set(json!({"rt": 4}).as_object().unwrap()).unwrap();
        assert!((short_plate.decay_time(0) - 1.0).abs() < 1e-6 && (long_plate.decay_time(0) - 4.0).abs() < 1e-6);
        assert!(long_plate.set(json!({"rt": 5}).as_object().unwrap()).is_err(), "the wheel stops at 4 s");
        // one tank for a stereo pair: both channels carry the same return
        let (mut left, mut right) = (vec![0f32; 4800], vec![0f32; 4800]);
        left[0] = 1.0;
        long_plate.process(48000, &mut [&mut left[..], &mut right[..]]);
        assert_eq!(long_plate.tanks.len(), 1);
        assert!((left[4000] - right[4000]).abs() < 1e-6 && left[4000].abs() > 0.0);
        assert!(long_plate.set(json!({"length": 1}).as_object().unwrap()).is_err(), "the mono plate has only the crank");
        assert!(long_plate.meters()["rt"].as_f64().unwrap() > 3.9);
    }

    /// T60 seconds of a tank's tail: an impulse in, the time the envelope takes to fall 60 decibels from its peak.
    fn decay_time_of(reverb: &mut Reverb, rate: u32) -> f32 {
        let sample_count = rate as usize * 7;
        let mut left = vec![0f32; sample_count];
        let mut right = vec![0f32; sample_count];
        left[0] = 1.0;
        right[0] = 1.0;
        reverb.set(json!({"mix": 100.0}).as_object().unwrap()).unwrap();
        reverb.process(rate, &mut [&mut left, &mut right]);
        let block_length = rate as usize / 20;
        let energies: Vec<f32> = left.chunks(block_length).map(|block| block.iter().map(|sample| sample * sample).sum::<f32>()).collect();
        let (peak_index, peak) = energies.iter().enumerate().fold((0, 0f32), |best, (block_index, &energy)| if energy > best.1 { (block_index, energy) } else { best });
        let end = energies.iter().enumerate().skip(peak_index).find(|(_, &energy)| energy < peak * 1e-6).map(|(block_index, _)| block_index).unwrap_or(energies.len());
        (end - peak_index) as f32 * block_length as f32 / rate as f32
    }

    #[test]
    fn decay_knobs_set_the_tail() {
        let mut short = Reverb::spring();
        short.set(json!({"decay_l": 2.0, "decay_r": 2.0}).as_object().unwrap()).unwrap();
        let mut long = Reverb::spring();
        long.set(json!({"decay_l": 4.5, "decay_r": 4.5}).as_object().unwrap()).unwrap();
        let (short_seconds, long_seconds) = (decay_time_of(&mut short, 48000), decay_time_of(&mut long, 48000));
        assert!(long_seconds > short_seconds * 1.6, "4.5 s rings longer than 2 s: {short_seconds} vs {long_seconds}");
        assert!((1.2..3.2).contains(&short_seconds), "about 2 s: {short_seconds}");
    }

    #[test]
    fn plate_long_and_short() {
        let mut plate = Reverb::plate();
        let long_seconds = decay_time_of(&mut plate, 48000);
        let mut plate = Reverb::plate();
        plate.set(json!({"length": 0}).as_object().unwrap()).unwrap();
        // the damper travels to the plate first (3 s), then the tail is measured
        let mut silence = vec![0f32; 48000 * 4];
        plate.process(48000, &mut [&mut silence]);
        assert_eq!(plate.meters()["damp"], 1.0);
        assert_eq!(plate.meters()["vu"], 3.0);
        let short_seconds = decay_time_of(&mut plate, 48000);
        assert!(long_seconds > short_seconds * 1.8, "LONG over SHORT: {long_seconds} vs {short_seconds}");
        assert!(plate.set(json!({"decay_l": 3.0}).as_object().unwrap()).is_err(), "the plate has no knobs");
    }

    #[test]
    fn out_is_straight_through() {
        let mut reverb = Reverb::spring();
        reverb.set(json!({"insert": false}).as_object().unwrap()).unwrap();
        let mut block = vec![0.5f32; 64];
        reverb.process(48000, &mut [&mut block]);
        assert!(block.iter().all(|&sample| sample == 0.5));
    }
}

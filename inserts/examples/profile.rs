// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! profile: what each insert costs on the audio thread (WardBeckSystems/WBSps.ca-Site-building-tools#79).
//!
//! Each module, with its default settings, processes ten seconds of stereo noise at 48 kilohertz in blocks of 256
//! frames. Printed, dearest first: the share of one processor core that this takes in real time, and the longest block
//! as a share of the time the block lasts.
//!
//! Usage: cargo run --release -p wbs-inserts --example profile

use std::time::{Duration, Instant};
use wbs_inserts::{InsertSlot, MODULES};

const SAMPLE_RATE: u32 = 48_000;
const FRAMES: usize = 256;
const BLOCKS: usize = 10 * SAMPLE_RATE as usize / FRAMES;

fn main() {
    // white noise at about -12 dBFS (decibels below full scale), from a linear congruential generator
    let mut state = 1u32;
    let noise: Vec<f32> = (0..FRAMES * 64)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1 << 24) as f32 * 0.5 - 0.25
        })
        .collect();
    let mut results: Vec<(f64, f64, &str)> = MODULES
        .iter()
        .map(|definition| {
            let mut insert = InsertSlot::new(definition.id).expect("a module of MODULES");
            let (mut left, mut right) = (vec![0.0f32; FRAMES], vec![0.0f32; FRAMES]);
            let (mut total, mut longest) = (Duration::ZERO, Duration::ZERO);
            for block in 0..BLOCKS {
                let start = block % 63 * FRAMES;
                left.copy_from_slice(&noise[start..start + FRAMES]);
                right.copy_from_slice(&noise[start + FRAMES / 2..start + FRAMES / 2 + FRAMES]);
                let began = Instant::now();
                insert.dsp.process(SAMPLE_RATE, &mut [&mut left, &mut right]);
                let took = began.elapsed();
                total += took;
                // the first blocks make the module's state for this rate
                if block > 8 {
                    longest = longest.max(took);
                }
            }
            let block_time = FRAMES as f64 / SAMPLE_RATE as f64;
            (total.as_secs_f64() / (BLOCKS as f64 * block_time) * 100.0, longest.as_secs_f64() / block_time * 100.0, definition.id)
        })
        .collect();
    results.sort_by(|first, second| second.0.total_cmp(&first.0));
    println!("{:<8} {:>16} {:>16}", "module", "% of one core", "longest block %");
    for (share, longest, id) in results {
        println!("{id:<8} {share:>16.3} {longest:>16.2}");
    }
}

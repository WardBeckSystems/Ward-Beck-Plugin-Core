// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! A plugin's SEND without a DAW (Digital Audio Workstation): writes a 997 hertz tone at -12 decibels relative to full scale into a "Ward-Beck Plugins" flow in real
//! time, so the Audio Tap / XTM (Ward-Beck XTM console) can be checked against it.
//!     cargo run -p wbs-mxl --example tone -- [seconds] [label]
use std::time::{Duration, Instant};
use wbs_mxl::{FlowSpecification, Writer};

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let seconds: f64 = arguments.get(1).and_then(|text| text.parse().ok()).unwrap_or(10.0);
    let label = arguments.get(2).cloned().unwrap_or_else(|| "WBS MXL Bridge tone".into());
    let id = wbs_mxl::new_uuid();
    let flow_specification = FlowSpecification { id: id.clone(), label, description: "wbs-mxl example: 997 Hz at -12 dBFS".into(), channels: 2, rate: 48000, ring_length: 0, quantum: 480 };
    let mut writer = Writer::create(&wbs_mxl::shared_memory_base(), &flow_specification).expect("make the flow");
    println!("{id}\n{}", writer.directory().display());
    let amplitude = 10f32.powf(-12.0 / 20.0);
    let (mut left, mut right) = (vec![0f32; 480], vec![0f32; 480]);
    let start = Instant::now();
    let mut sample_position = 0u64;
    while start.elapsed().as_secs_f64() < seconds {
        for offset in 0..480 {
            let sample = amplitude * (2.0 * std::f32::consts::PI * 997.0 * ((sample_position + offset as u64) as f32 / 48000.0)).sin();
            left[offset] = sample;
            right[offset] = sample;
        }
        sample_position += 480;
        writer.write(&[&left, &right]);
        let due = Duration::from_secs_f64(sample_position as f64 / 48000.0);
        if let Some(wait) = due.checked_sub(start.elapsed()) {
            std::thread::sleep(wait);
        }
    }
}

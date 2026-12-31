// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! A plugin's RETURN without a DAW (Digital Audio Workstation): follows an MXL (Media eXchange Layer) flow for a few seconds in 10-millisecond blocks at 48 kilohertz and prints
//! the peak it plays.   cargo run -p wbs-mxl --example listen -- "<flow uuid, folder or label>" [seconds]
//! With no flow named, lists the flows.
use std::time::{Duration, Instant};

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let base = wbs_mxl::shared_memory_base();
    let Some(key) = arguments.get(1) else {
        for flow in wbs_mxl::list_flows(&base) {
            println!("{:?}  {}  {} ch {} Hz  {}", flow.layout, flow.name(), flow.channels, flow.rate, flow.id);
        }
        return;
    };
    let seconds: f64 = arguments.get(2).and_then(|text| text.parse().ok()).unwrap_or(2.0);
    let flow = wbs_mxl::find_flow(&base, key).expect("no such flow");
    let mut reader = wbs_mxl::Reader::open(&flow).expect("open the flow");
    println!("{:?} {} ({} ch, {} Hz)", flow.layout, flow.name(), flow.channels, flow.rate);
    let (mut left, mut right) = (vec![0f32; 480], vec![0f32; 480]);
    let start = Instant::now();
    let (mut block_count, mut peak) = (0u32, 0f32);
    while start.elapsed().as_secs_f64() < seconds {
        reader.read(&mut [&mut left[..], &mut right[..]], 48000.0);
        peak = left.iter().chain(right.iter()).fold(peak, |running_peak, sample| running_peak.max(sample.abs()));
        block_count += 1;
        if let Some(wait) = Duration::from_millis(10 * block_count as u64).checked_sub(start.elapsed()) {
            std::thread::sleep(wait);
        }
    }
    println!("{:?}, peak {:.1} dBFS", reader.state(), 20.0 * peak.max(1e-6).log10());
}

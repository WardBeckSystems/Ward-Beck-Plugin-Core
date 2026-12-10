// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! A plugin's RETURN without a DAW: follows an MXL flow for a few seconds in 10 ms blocks at 48 kHz and prints
//! the peak it plays.   cargo run -p wbs-mxl --example listen -- "<flow uuid, folder or label>" [seconds]
//! With no flow named, lists the flows.
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let base = wbs_mxl::shm_base();
    let Some(key) = args.get(1) else {
        for f in wbs_mxl::list_flows(&base) {
            println!("{:?}  {}  {} ch {} Hz  {}", f.layout, f.name(), f.channels, f.rate, f.id);
        }
        return;
    };
    let secs: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2.0);
    let info = wbs_mxl::find_flow(&base, key).expect("no such flow");
    let mut r = wbs_mxl::Reader::open(&info).expect("open the flow");
    println!("{:?} {} ({} ch, {} Hz)", info.layout, info.name(), info.channels, info.rate);
    let (mut l, mut rr) = (vec![0f32; 480], vec![0f32; 480]);
    let start = Instant::now();
    let (mut k, mut peak) = (0u32, 0f32);
    while start.elapsed().as_secs_f64() < secs {
        r.read(&mut [&mut l[..], &mut rr[..]], 48000.0);
        peak = l.iter().chain(rr.iter()).fold(peak, |m, s| m.max(s.abs()));
        k += 1;
        if let Some(w) = Duration::from_millis(10 * k as u64).checked_sub(start.elapsed()) {
            std::thread::sleep(w);
        }
    }
    println!("{:?}, peak {:.1} dBFS", r.state(), 20.0 * peak.max(1e-6).log10());
}

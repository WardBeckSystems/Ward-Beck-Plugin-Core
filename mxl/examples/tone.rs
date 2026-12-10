// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (1@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! A plugin's SEND without a DAW: writes a 997 Hz tone at -12 dBFS into a "Ward-Beck Plugins" flow in real
//! time, so the Audio Tap / XTM can be checked against it.
//!     cargo run -p wbs-mxl --example tone -- [seconds] [label]
use std::time::{Duration, Instant};
use wbs_mxl::{FlowSpec, Writer};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let secs: f64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10.0);
    let label = args.get(2).cloned().unwrap_or_else(|| "WBS MXL Bridge tone".into());
    let id = wbs_mxl::new_uuid();
    let spec = FlowSpec { id: id.clone(), label, description: "wbs-mxl example: 997 Hz at -12 dBFS".into(), channels: 2, rate: 48000, ring_len: 0, quantum: 480 };
    let mut w = Writer::create(&wbs_mxl::shm_base(), &spec).expect("make the flow");
    println!("{id}\n{}", w.dir().display());
    let amp = 10f32.powf(-12.0 / 20.0);
    let (mut l, mut r) = (vec![0f32; 480], vec![0f32; 480]);
    let start = Instant::now();
    let mut t = 0u64;
    while start.elapsed().as_secs_f64() < secs {
        for i in 0..480 {
            let s = amp * (2.0 * std::f32::consts::PI * 997.0 * ((t + i as u64) as f32 / 48000.0)).sin();
            l[i] = s;
            r[i] = s;
        }
        t += 480;
        w.write(&[&l, &r]);
        let due = Duration::from_secs_f64(t as f64 / 48000.0);
        if let Some(wait) = due.checked_sub(start.elapsed()) {
            std::thread::sleep(wait);
        }
    }
}

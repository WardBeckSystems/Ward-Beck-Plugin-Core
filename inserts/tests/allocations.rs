// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! `split` runs on the racks' audio threads on every block, so once its buffers are made it must not allocate
//! (WBSps.ca-Site-building-tools#44).

use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use wbs_inserts::InsertSlot;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

/// The system's allocator, counting what this thread asks for.
struct Counting;

// SAFETY: every call is handed on to the system's allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The crossover (its own ways), and two modules of one way, with and without the preamp in front and the trim after.
#[test]
fn a_settled_split_allocates_nothing() {
    let left: Vec<f32> = (0..256).map(|sample_index| (sample_index as f32 * 0.13).sin() * 0.5).collect();
    let right = left.clone();
    let input: [&[f32]; 2] = [&left, &right];
    let mut offenders = Vec::new();
    for id in ["M418", "M466C", "M466X"] {
        for preamp in [false, true] {
            let mut insert = InsertSlot::new(id).expect("listed");
            if preamp {
                insert.dsp.set(json!({"pre_gain_db": 6.0, "pre_drive": 20.0, "out_db": -3.0}).as_object().unwrap()).unwrap();
            }
            let mut outputs = Vec::new();
            for _ in 0..50 {
                insert.dsp.split(48_000, &input, &mut outputs);
            }
            let before = ALLOCATIONS.with(Cell::get);
            for _ in 0..200 {
                insert.dsp.split(48_000, &input, &mut outputs);
            }
            let made = ALLOCATIONS.with(Cell::get) - before;
            if made > 0 {
                offenders.push((id, preamp, made));
            }
            assert!(outputs.iter().flatten().any(|channel| channel.iter().any(|sample| *sample != 0.0)), "{id}: silent");
        }
    }
    assert!(offenders.is_empty(), "allocations in 200 settled blocks (module, preamp, count): {offenders:?}");
}

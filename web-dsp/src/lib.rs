// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The module DSPs for the browser: a plain C ABI (Application Binary Interface) over [`wbs_inserts::InsertChains`], no bindings generator.
//!
//! ```text
//! wbs_alloc(length) -> pointer                 room for a command (UTF-8 JSON (JavaScript Object Notation)) in the module's memory
//! wbs_command(pointer, length) -> reply_length one command; the reply (JSON) is at wbs_reply()
//!     {slot, add | index …}                    the wbs-inserts grammar → {"ok": "…"} or {"error": "…"}
//!     {"status": true}  {"meters": true}  {"save": true}  {"load": {…}}  {"defaults": "M466"}
//! wbs_io() -> pointer                          2 × 128 Float32: the block, planar (left then right)
//! wbs_process(slot, frames, rate) -> 1|0       runs slot's chain over the block in place (0: nothing in)
//! wbs_nrc(start_seconds, frames, rate, every_minute) the NRC (National Research Council Canada time service) time signal from start_seconds (seconds of the local day) into the
//!                                              first channel of the block (wbs-generators nrc.rs, as the Tap's flow)
//! ```
//!
//! Slots are the router's input rows, "0" … "8". Single-threaded (an AudioWorklet), so the state is a
//! plain static behind a RefCell.

use serde_json::{json, Value};
use std::cell::RefCell;
use wbs_inserts::InsertChains;

pub const BLOCK: usize = 128;

struct State {
    chains: InsertChains,
    io: [f32; BLOCK * 2],
    reply: Vec<u8>,
    inbox: Vec<u8>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        chains: InsertChains::new(&["0", "1", "2", "3", "4", "5", "6", "7", "8"]),
        io: [0.0; BLOCK * 2],
        reply: Vec::new(),
        inbox: Vec::new(),
    });
}

/// One command as a JSON string → the reply.
pub fn command(text: &str) -> Value {
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        let Ok(Value::Object(request)) = serde_json::from_str::<Value>(text) else { return json!({"error": "not a JSON object"}) };
        if request.contains_key("status") {
            return state.chains.status();
        }
        if request.contains_key("meters") {
            return state.chains.meters();
        }
        if let Some(id) = request.get("defaults").and_then(Value::as_str) {
            return wbs_inserts::InsertSlot::new(id).map(|insert| insert.dsp.settings()).unwrap_or_else(|| json!({"error": format!("no module '{id}'")}));
        }
        if request.contains_key("save") {
            return state.chains.save();
        }
        if let Some(saved) = request.get("load") {
            state.chains.chains.clear();
            state.chains.load(saved);
            return state.chains.save();
        }
        match state.chains.post(&request) {
            Ok(what) => json!({"ok": what}),
            Err(error) => json!({"error": error}),
        }
    })
}

#[no_mangle]
pub extern "C" fn wbs_alloc(length: u32) -> *mut u8 {
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        state.inbox = vec![0; length as usize];
        state.inbox.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn wbs_command(_pointer: *const u8, length: u32) -> u32 {
    let text = STATE.with(|cell| {
        let state = cell.borrow();
        String::from_utf8_lossy(&state.inbox[..(length as usize).min(state.inbox.len())]).into_owned()
    });
    let reply = serde_json::to_vec(&command(&text)).unwrap_or_default();
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        state.reply = reply;
        state.reply.len() as u32
    })
}

#[no_mangle]
pub extern "C" fn wbs_reply() -> *const u8 {
    STATE.with(|cell| cell.borrow().reply.as_ptr())
}

#[no_mangle]
pub extern "C" fn wbs_io() -> *mut f32 {
    STATE.with(|cell| cell.borrow_mut().io.as_mut_ptr())
}

#[no_mangle]
pub extern "C" fn wbs_process(slot: u32, frames: u32, rate: u32) -> u32 {
    const NAMES: [&str; 9] = ["0", "1", "2", "3", "4", "5", "6", "7", "8"];
    let Some(name) = NAMES.get(slot as usize) else { return 0 };
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        let fields = &mut *state;
        if !fields.chains.active(name) {
            return 0;
        }
        let frame_count = (frames as usize).min(BLOCK);
        let (left, right) = fields.io.split_at_mut(BLOCK);
        fields.chains.process(name, rate, &mut [&mut left[..frame_count], &mut right[..frame_count]]);
        1
    })
}

/// The NRC time signal into the first `frames` of the block: the browser's speakers make it from the same code as the
/// Tap's MXL (Media eXchange Layer) flow (user, 2026-12-17: "this can be wasm", "then there can be an MXL flow of it").
#[no_mangle]
pub extern "C" fn wbs_nrc(start_seconds: f64, frames: u32, rate: u32, every_minute: u32) {
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        let frame_count = (frames as usize).min(BLOCK);
        wbs_generators::nrc::fill(start_seconds, rate, every_minute != 0, &mut state.io[..frame_count]);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_and_a_block() {
        assert!(command(r#"{"slot":"1","add":"M466"}"#)["ok"].is_string());
        assert!(command(r#"{"slot":"9","add":"M466"}"#)["error"].is_string());
        command(r#"{"slot":"1","index":0,"settings":{"lim_thld_db":0.0,"comp":false}}"#);
        let io = wbs_io();
        for _ in 0..40 {
            unsafe { std::slice::from_raw_parts_mut(io, BLOCK * 2).fill(0.8) };
            assert_eq!(wbs_process(1, 128, 48000), 1);
        }
        let out = unsafe { *io.add(127) };
        assert!(out < 0.3, "limited: {out}");
        assert_eq!(wbs_process(2, 128, 48000), 0);
        assert_eq!(command(r#"{"defaults":"M464"}"#)["lf"], 3);
        let saved = command(r#"{"save":true}"#);
        assert_eq!(saved["1"][0]["module"], "M466");
        // the NRC tone on the hour: loud from its first block
        wbs_nrc(3600.0, 128, 48000, 0);
        assert!(unsafe { std::slice::from_raw_parts(io, 128) }.iter().any(|sample| sample.abs() > 0.05));
    }
}

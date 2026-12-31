// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The check-in of a plug-in instance with the Audio Tap on this computer: POST http://127.0.0.1:8467/api/daw every
//! 30 seconds while the instance lives.
//!
//! Why: user, 2026-12-19: Ward-Beck VST3 (Virtual Studio Technology 3) / CLAP (CLever Audio Plug-in) / AAX (Avid Audio
//! eXtension) plug-ins running in a DAW (Digital Audio Workstation) on this computer "check in" with the local Audio
//! Tap, so the XTM (Ward-Beck XTM console)'s M5212 DOWNLOADS module can list them in place of the plug-in installers.
//!
//! - A background thread posts, never the audio thread: a socket can block, the audio must not.
//! - Short timeouts, every failure ignored: no Tap running means nothing to tell, and the DAW never waits for it.
//! - A plain HTTP (HyperText Transfer Protocol) 1.1 POST over the standard library's sockets: the plug-ins have no
//!   HTTP client in their dependencies, and one small request does not need one.
//! - The thread stops (and is joined) when the [`CheckIn`] drops, so no thread outlives the plug-in's library.
//!
//! Use: keep an `Option<CheckIn>` in the plug-in; in `initialize`, when it is `None`, set it to
//! `Some(CheckIn::start(model, name, format_of(context.plugin_api()), Self::VERSION))`.

use nih_plug::prelude::PluginApi;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The Tap's port on this computer. Why: the Tap serves its API (Application Programming Interface) on :8467 (Ward-Beck-Audio-Tap host/src/http.rs).
pub const TAP_PORT: u16 = 8467;
/// The time between two check-ins. Why: the Tap lists an instance for 90 seconds after its last check-in, so one
/// missed check-in does not take it off the list.
pub const EVERY: Duration = Duration::from_secs(30);
/// The longest wait for each step of a check-in (connect, send, answer). Why: the Tap is on this computer and answers
/// at once; a stop waits for at most one check-in in flight.
pub const TIMEOUT: Duration = Duration::from_millis(300);

/// Gives the plug-in format the host loaded: VST3, CLAP or STANDALONE. Why: the Tap lists it beside the module.
pub fn format_of(api: PluginApi) -> &'static str {
    match api {
        PluginApi::Vst3 => "VST3",
        PluginApi::Clap => "CLAP",
        PluginApi::Standalone => "STANDALONE",
    }
}

/// Gives the name of the program that loaded the plug-in, upper case ("reaper" → "REAPER"). Why: nih-plug does not
/// give the host's name, and the program's own file name is the closest thing to it (the MXL (Media eXchange Layer) bridge names its SEND
/// flows the same way).
pub fn host_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.file_stem().map(|stem| stem.to_string_lossy().trim().to_uppercase()))
        .unwrap_or_default()
}

/// Gives an id for one instance: this process, a counter of this library and the start time.
/// Why: the Tap keeps one entry for each id, so two instances of one module in one DAW must differ.
fn instance_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let number = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanoseconds = SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_nanos()).unwrap_or(0);
    format!("{}-{number}-{nanoseconds:x}", std::process::id())
}

/// The stop of the check-in thread: a flag and the bell that wakes the thread from its 30-second wait.
type StopSignal = Arc<(Mutex<bool>, Condvar)>;

/// One plug-in instance checking in. Dropping it stops the thread. Why: the check-in lives exactly as long as the
/// plug-in instance that holds it.
pub struct CheckIn {
    stop: StopSignal,
    thread: Option<JoinHandle<()>>,
}

impl CheckIn {
    /// Starts checking in now and every 30 seconds: `model` (M466C …), `name` (COMPRESSOR …), `format` (see
    /// [`format_of`]) and `version` (the plug-in's version). Why: call it once from the plug-in's `initialize`, which
    /// never runs on the audio thread; the posts run on this crate's own thread.
    pub fn start(model: &str, name: &str, format: &str, version: &str) -> CheckIn {
        CheckIn::start_to(TAP_PORT, model, name, format, version)
    }

    /// The entry for tests: starts checking in with 127.0.0.1:`port` in place of the running Tap. Why: a test, here or in
    /// a plug-in's own repository, listens on a port of its own and never reaches the Tap a person is using. The address
    /// stays this computer's, whoever calls it.
    pub fn start_to(port: u16, model: &str, name: &str, format: &str, version: &str) -> CheckIn {
        let body = serde_json::json!({
            "id": instance_id(),
            "model": model,
            "name": name.to_uppercase(),
            "host": host_name(),
            "format": format,
            "version": version,
        })
        .to_string();
        let stop: StopSignal = Arc::new((Mutex::new(false), Condvar::new()));
        let thread_stop = stop.clone();
        let thread = std::thread::Builder::new()
            .name("wbs-daw-check-in".into())
            .spawn(move || run(port, &body, &thread_stop))
            .ok();
        CheckIn { stop, thread }
    }
}

impl Drop for CheckIn {
    /// Rings the stop and waits for the thread. Why: a thread left running after the host unloads the plug-in's
    /// library would run code that is gone.
    fn drop(&mut self) {
        let (stopped, bell) = &*self.stop;
        *stopped.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
        bell.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Posts `body` to the Tap on `port` now and every EVERY until the stop rings. Why: the check-in thread's whole life.
fn run(port: u16, body: &str, stop: &StopSignal) {
    let (stopped, bell) = &**stop;
    let mut guard = stopped.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    while !*guard {
        drop(guard);
        let _ = post(port, "/api/daw", body);
        guard = stopped.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if *guard {
            break;
        }
        guard = bell.wait_timeout(guard, EVERY).map(|(next, _)| next).unwrap_or_else(|poisoned| poisoned.into_inner().0);
    }
}

/// Sends one JSON (JavaScript Object Notation) POST to 127.0.0.1:`port` and reads the status line of the answer.
/// Gives the status code. Why: one small request without an HTTP client crate; every step has the short TIMEOUT.
pub fn post(port: u16, path: &str, body: &str) -> std::io::Result<u16> {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&address, TIMEOUT)?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         User-Agent: Ward-Beck-Plugin\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes())?;
    let mut answer = [0u8; 64];
    let length = stream.read(&mut answer)?;
    let status_line = String::from_utf8_lossy(&answer[..length]);
    status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "no HTTP status line"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn post_reaches_listener_with_its_body() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut received = Vec::new();
            let mut chunk = [0u8; 1024];
            while !String::from_utf8_lossy(&received).contains("\"model\":\"M466C\"") {
                let length = stream.read(&mut chunk).unwrap();
                if length == 0 {
                    break;
                }
                received.extend_from_slice(&chunk[..length]);
            }
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").unwrap();
            String::from_utf8_lossy(&received).into_owned()
        });
        let status = post(port, "/api/daw", r#"{"id":"one","model":"M466C"}"#).unwrap();
        let request = server.join().unwrap();
        assert_eq!(status, 200);
        assert!(request.starts_with("POST /api/daw HTTP/1.1\r\n"));
        assert!(request.contains("Content-Length: 28\r\n"));
    }

    #[test]
    fn no_tap_is_error_not_wait() {
        // a port with no listener: the connect is refused at once
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let started = std::time::Instant::now();
        assert!(post(port, "/api/daw", "{}").is_err());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn dropped_check_in_stops_its_thread_at_once() {
        // a port with no listener, never the running Tap's
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let started = std::time::Instant::now();
        drop(CheckIn::start_to(port, "M466C", "Compressor", "CLAP", "0.0.0"));
        // the drop rings the stop and joins: well under the 30-second wait
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// Reads one request from `stream` up to the end of its JSON (JavaScript Object Notation) body.
    fn read_request(stream: &mut TcpStream) -> String {
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut received = Vec::new();
        let mut chunk = [0u8; 1024];
        while received.last() != Some(&b'}') {
            let length = stream.read(&mut chunk).unwrap();
            assert!(length > 0, "the check-in closed before its body ended");
            received.extend_from_slice(&chunk[..length]);
        }
        String::from_utf8(received).unwrap()
    }

    #[test]
    fn started_check_in_tells_what_it_is() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let check_in = CheckIn::start_to(listener.local_addr().unwrap().port(), "M466C", "Compressor", "CLAP", "1.2.3");
        let (mut stream, _) = listener.accept().unwrap();
        let request = read_request(&mut stream);
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").unwrap();
        drop(check_in);
        assert!(request.starts_with("POST /api/daw HTTP/1.1\r\n"));
        let body: serde_json::Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        for (field, expected) in [("model", "M466C"), ("name", "COMPRESSOR"), ("format", "CLAP"), ("version", "1.2.3")] {
            assert_eq!(body[field], expected, "{field}");
        }
        // the drop joined the thread: nothing else is on its way
        listener.set_nonblocking(true).unwrap();
        assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    }

    #[test]
    fn removal_waits_at_most_one_timeout_for_silent_tap() {
        // a Tap that accepts, takes the whole request and never answers: the plug-in is removed in the middle of the wait
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let check_in = CheckIn::start_to(listener.local_addr().unwrap().port(), "M464", "Filter", "VST3", "0.0.0");
        let (mut stream, _) = listener.accept().unwrap();
        read_request(&mut stream);
        let started = std::time::Instant::now();
        drop(check_in);
        let waited = started.elapsed();
        println!("removal with a silent Tap took {waited:?}");
        // one second of margin for a busy computer; without the TIMEOUT the drop would never end
        assert!(waited < TIMEOUT + Duration::from_secs(1), "{waited:?}");
        // the connection was still open on this side all that time: it was the check-in that gave up
        drop(stream);
    }

    #[test]
    fn instance_ids_differ() {
        assert_ne!(instance_id(), instance_id());
    }
}

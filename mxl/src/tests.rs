// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Tests of the whole crate: a writer's flow found and read back.

use super::*;
use std::fs::File;

fn unsigned_64_at(bytes: &[u8], offset: usize) -> u64 {
    let mut word = [0u8; 8];
    word.copy_from_slice(&bytes[offset..offset + 8]);
    u64::from_le_bytes(word)
}

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("wbs-mxl-test-{}-{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn test_flow(id: &str, channel_count: usize, ring_length: usize) -> FlowSpecification {
    FlowSpecification {
        id: id.into(),
        label: "Test".into(),
        description: String::new(),
        channels: channel_count,
        rate: 48000,
        ring_length,
        quantum: 64,
    }
}

/// The Audio Tap's external flow rules, written out again here: head = unsigned 64-bit at 0xC8 of `data`
/// modulo the ring length at 0x8C; planar 32-bit float `channels`, channel number at number × ring length.
fn tap_external_read(directory: &Path, start: usize, count: usize) -> (usize, Vec<Vec<f32>>) {
    let data = fs::read(directory.join("data")).unwrap();
    let ring_length = unsigned_32_at(&data, 0x8C) as usize;
    let channel_count = unsigned_32_at(&data, 0x88) as usize;
    let head = (unsigned_64_at(&data, 0xC8) % ring_length as u64) as usize;
    let raw = fs::read(directory.join("channels")).unwrap();
    let out = (0..channel_count)
        .map(|channel| {
            (0..count)
                .map(|frame| {
                    let offset = (channel * ring_length + (start + frame) % ring_length) * 4;
                    f32::from_le_bytes(raw[offset..offset + 4].try_into().unwrap())
                })
                .collect()
        })
        .collect();
    (head, out)
}

#[test]
fn track_relabels_the_flow() {
    let base = scratch("track");
    let id = new_uuid();
    let writer = Writer::create(&base, &test_flow(&id, 2, 1000)).unwrap();
    assert_eq!(Track::read(writer.directory()), None, "no script yet");
    fs::write(writer.directory().join(TRACK_FILE), r#"{"number":3,"name":"KICK","project":"beat it","app":"REAPER"}"#).unwrap();
    let track = Track::read(writer.directory()).unwrap();
    assert_eq!(track.label("X"), "REAPER 3 KICK");
    assert_eq!(Track { name: String::new(), ..track.clone() }.label("X"), "REAPER 3");
    relabel(writer.directory(), &track.label("X"), "d", Some(&track)).unwrap();
    let flow_definition: Value = serde_json::from_slice(&fs::read(writer.directory().join("flow_def.json")).unwrap()).unwrap();
    assert_eq!(flow_definition["label"], "REAPER 3 KICK");
    assert_eq!(flow_definition["track"]["name"], "KICK");
    assert_eq!(flow_definition["tags"]["urn:x-wbs:track-number"][0], "3");
    assert_eq!(flow_definition["tags"]["urn:x-nmos:tag:grouphint/v1.0"][0], "Ward-Beck Plugins", "other tags kept");
    assert_eq!(flow_definition["channel_count"], 2, "the rest kept");
    relabel(writer.directory(), "REAPER 0B34", "d", None).unwrap();
    let flow_definition: Value = serde_json::from_slice(&fs::read(writer.directory().join("flow_def.json")).unwrap()).unwrap();
    assert!(flow_definition.get("track").is_none() && flow_definition["tags"].get("urn:x-wbs:track-name").is_none());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn writer_layout_is_what_the_tap_reads() {
    let base = scratch("layout");
    let id = new_uuid();
    let mut writer = Writer::create(&base, &test_flow(&id, 2, 1000)).unwrap();
    writer.set_clock_locked(false);
    let left: Vec<f32> = (0..300).map(|frame| frame as f32).collect();
    let right: Vec<f32> = (0..300).map(|frame| 10000.0 + frame as f32).collect();
    for _ in 0..4 {
        writer.write(&[&left, &right]); // 1,200 frames into a 1,000-frame ring: wraps
    }
    let (head, got) = tap_external_read(writer.directory(), 900, 300);
    assert_eq!(head, 200, "head index 1200 modulo the ring");
    // frames 900..1000 are the 4th block's 0..100 shifted: block 4 starts at ring 900
    assert_eq!(got[0][0], 0.0);
    assert_eq!(got[0][150], 150.0); // wrapped to ring 50
    assert_eq!(got[1][299], 10299.0);
    let flow_definition: Value = serde_json::from_slice(&fs::read(writer.directory().join("flow_def.json")).unwrap()).unwrap();
    assert_eq!(flow_definition["id"], id.as_str());
    assert_eq!(flow_definition["sample_rate"]["numerator"], 48000);
    assert_eq!(fs::read(writer.directory().join("data")).unwrap().len(), DATA_HEADER_LENGTH);
    assert!(base.join(PLUGINS_DOMAIN).join("domain_def.json").is_file());
}

#[test]
fn held_flow_is_active_and_removed_after() {
    let base = scratch("lock");
    let id = new_uuid();
    let writer = Writer::create(&base, &test_flow(&id, 1, 100)).unwrap();
    let data_file = File::open(writer.directory().join("data")).unwrap();
    assert!(data_file.try_lock().is_err(), "the writer holds the lock on data (MXL: Active)");
    assert!(Writer::create(&base, &test_flow(&id, 1, 100)).is_err(), "a second writer for the same flow is refused");
    let directory = writer.directory().to_path_buf();
    drop(writer);
    assert!(!directory.exists());
}

#[test]
fn listed_and_found_by_id_label_and_folder() {
    let base = scratch("list");
    let id = new_uuid();
    let _writer = Writer::create(&base, &test_flow(&id, 2, 480)).unwrap();
    let all = list_flows(&base);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].layout, Layout::Continuous);
    assert_eq!((all[0].channels, all[0].rate, all[0].ring_length), (2, 48000, 480));
    assert_eq!(all[0].domain, PLUGINS_DOMAIN_LABEL);
    assert!(find_flow(&base, &id).is_some());
    assert!(find_flow(&base, "Test").is_some());
    assert!(find_flow(&base, &format!("{}.mxl-flow", id)).is_some());
}

#[test]
fn reader_plays_the_writer_back_behind_its_head() {
    let base = scratch("loop");
    let id = new_uuid();
    let mut writer = Writer::create(&base, &test_flow(&id, 1, 48000)).unwrap();
    writer.set_clock_locked(false);
    let flow = find_flow(&base, &id).unwrap();
    let mut reader = Reader::open(&flow).unwrap();
    reader.set_latency(256);
    let mut frames_written = 0u32;
    let mut out = vec![0f32; 64];
    let mut got = Vec::new();
    for _ in 0..200 {
        let block: Vec<f32> = (0..64)
            .map(|_| {
                frames_written += 1;
                frames_written as f32
            })
            .collect();
        writer.write(&[&block]);
        reader.read(&mut [&mut out[..]], 48000.0);
        got.extend_from_slice(&out);
    }
    assert_eq!(reader.state(), ReadState::Locked);
    // same rate, same clock: each block starts 256 frames behind the writer's head, sample for sample
    // (the frame at ring index number holds number + 1; the head is the count of frames written)
    let tail = &got[got.len() - 64..];
    assert_eq!(tail[0], (frames_written - 256 + 1) as f32);
    assert!(tail.windows(2).all(|pair| pair[1] - pair[0] == 1.0));
}

#[test]
fn reader_resamples_and_goes_quiet_when_the_writer_stops() {
    let base = scratch("rate");
    let id = new_uuid();
    let mut writer = Writer::create(&base, &test_flow(&id, 1, 48000)).unwrap();
    writer.set_clock_locked(false);
    let mut reader = Reader::open(&find_flow(&base, &id).unwrap()).unwrap();
    let mut out = vec![0f32; 441];
    for _ in 0..50 {
        let block = vec![0.5f32; 480]; // 10 milliseconds at 48 kilohertz in
        writer.write(&[&block]);
        reader.read(&mut [&mut out[..]], 44100.0); // 10 milliseconds at 44.1 kilohertz out
    }
    assert!(out.iter().all(|sample| (sample - 0.5).abs() < 1e-6));
    for _ in 0..40 {
        reader.read(&mut [&mut out[..]], 44100.0); // the writer stopped
    }
    assert_eq!(reader.state(), ReadState::Waiting);
    assert!(out.iter().all(|sample| *sample == 0.0));
}

#[cfg(unix)]
#[test]
fn a_folder_others_could_fill_is_not_used() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let root = scratch("private");
    let elsewhere = root.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();

    // a symbolic link where the shared folder should be: this user takes its own folder beside it
    let shared = root.join("mxl");
    symlink(&elsewhere, &shared).unwrap();
    let own = private_base(&shared);
    assert_eq!(own, root.join(format!("mxl-{}", unsafe { libc::geteuid() })));
    assert!(Writer::create(&shared, &test_flow(&new_uuid(), 1, 100)).is_err());
    assert!(list_flows(&shared).is_empty());
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0, "nothing was written through the link");

    // this user's own folder that others may write is closed to them
    fs::set_permissions(&own, fs::Permissions::from_mode(0o777)).unwrap();
    assert!(is_private_folder(&own));
    assert_eq!(fs::metadata(&own).unwrap().permissions().mode() & 0o777, 0o755);

    // links in the place of the domain, a flow or a flow's file are refused
    let victim = root.join("victim");
    let kept = vec![7u8; 400]; // the size of the test flow's ring, so it would be opened as it is
    fs::write(&victim, &kept).unwrap();
    let domain = own.join(PLUGINS_DOMAIN);
    symlink(&elsewhere, &domain).unwrap();
    assert!(Writer::create(&own, &test_flow(&new_uuid(), 1, 100)).is_err());
    fs::remove_file(&domain).unwrap();
    let id = new_uuid();
    let flow_folder = domain.join(format!("{id}.mxl-flow"));
    fs::create_dir_all(&flow_folder).unwrap();
    for name in ["data", "flow_def.json", "channels"] {
        symlink(&victim, flow_folder.join(name)).unwrap();
        assert!(Writer::create(&own, &test_flow(&id, 1, 100)).is_err(), "{name}");
        fs::remove_file(flow_folder.join(name)).unwrap();
    }
    assert_eq!(fs::read(&victim).unwrap(), kept);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_ring_size_that_would_wrap_is_refused() {
    let base = scratch("wrap");
    let flow_folder = base.join("domain-wbs-dmf-01").join("huge");
    fs::create_dir_all(&flow_folder).unwrap();
    // channel count × 4 frames × 4 bytes wraps to 0, which any ring file is long enough for
    let channel_count = 1usize << (usize::BITS - 4);
    fs::write(flow_folder.join("flow_def.json"), format!(r#"{{"id":"huge","channel_count":{channel_count}}}"#)).unwrap();
    let mut header = vec![0u8; 0x90];
    header[0x8C..0x90].copy_from_slice(&4u32.to_le_bytes());
    fs::write(flow_folder.join("data"), &header).unwrap();
    fs::write(flow_folder.join("channels"), [0u8; 16]).unwrap();
    assert_eq!(flow_at(&flow_folder, "domain"), None);

    let flow = FlowInformation {
        id: "huge".into(),
        label: "huge".into(),
        domain: String::new(),
        directory: flow_folder,
        layout: Layout::Continuous,
        channels: channel_count,
        rate: 48000,
        ring_length: 4,
    };
    assert_eq!(Reader::open(&flow).err().map(|error| error.kind()), Some(io::ErrorKind::InvalidData));

    let id = new_uuid();
    let refused = Writer::create(&base, &test_flow(&id, channel_count, 4));
    assert_eq!(refused.err().map(|error| error.kind()), Some(io::ErrorKind::InvalidInput));
    assert!(!base.join(PLUGINS_DOMAIN).exists(), "nothing is made for a refused writer");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn a_latency_on_a_very_short_ring_does_not_panic() {
    let base = scratch("shortring");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("ring.header"), [0u8; 64]).unwrap();
    fs::write(base.join("ring.data"), [0u8; 400]).unwrap();
    let flow = FlowInformation { id: "short".into(), label: "short".into(), domain: String::new(), directory: base.clone(), layout: Layout::TapRing, channels: 1, rate: 48000, ring_length: 100 };
    let mut reader = Reader::open(&flow).unwrap();
    reader.set_latency(1000);
    assert_eq!(reader.latency(), 50);
    reader.set_latency(1);
    assert_eq!(reader.latency(), 50);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn reads_the_taps_own_ring_layout() {
    let base = scratch("tapring");
    let domain = base.join("domain-wbs-dmf-01");
    let flow_folder = domain.join("program");
    fs::create_dir_all(&flow_folder).unwrap();
    fs::write(flow_folder.join("flow_def.json"), r#"{"flow_id":"program","label":"Master Bus","sample_rate":48000,"channel_count":2}"#)
        .unwrap();
    let ring_length = 1000u32;
    let mut header = vec![0u8; 64];
    header[0..4].copy_from_slice(&TAP_MAGIC.to_le_bytes());
    header[8..12].copy_from_slice(&700u32.to_le_bytes());
    header[44..48].copy_from_slice(&48000u32.to_le_bytes());
    header[48..52].copy_from_slice(&2u32.to_le_bytes());
    header[52..56].copy_from_slice(&ring_length.to_le_bytes());
    fs::write(flow_folder.join("ring.header"), &header).unwrap();
    let mut ring_data = Vec::new();
    for channel in 0..2u32 {
        for frame in 0..ring_length {
            ring_data.extend_from_slice(&((channel * 10000 + frame) as f32).to_le_bytes());
        }
    }
    fs::write(flow_folder.join("ring.data"), ring_data).unwrap();
    let flow = find_flow(&base, "Master Bus").unwrap();
    assert_eq!(flow.layout, Layout::TapRing);
    let mut reader = Reader::open(&flow).unwrap();
    reader.set_latency(100);
    assert_eq!(reader.head(), 700);
    let (mut left, mut right) = (vec![0f32; 10], vec![0f32; 10]);
    reader.read(&mut [&mut left[..], &mut right[..]], 48000.0);
    assert_eq!(left[0], 600.0);
    assert_eq!(right[9], 10609.0);
}

#[test]
fn clock_locked_writer_sits_at_media_time() {
    let base = scratch("clock");
    let mut writer = Writer::create(&base, &test_flow(&new_uuid(), 1, 48000)).unwrap();
    writer.write(&[&[0.25f32; 480]]);
    let now = media_index(tai_nanoseconds(), 48000);
    assert!(now.abs_diff(writer.head_index()) < 2400, "head {} versus media time {}", writer.head_index(), now);
}

#[test]
fn uuids_are_version_4_and_differ() {
    let (first, second) = (new_uuid(), new_uuid());
    assert_ne!(first, second);
    assert_eq!(first.len(), 36);
    assert_eq!(&first[14..15], "4");
}

#[test]
fn a_flow_in_two_domains_is_listed_once_from_the_least_nested() {
    let base = scratch("two-domains");
    let id = new_uuid();
    let writer = Writer::create(&base, &test_flow(&id, 1, 1000)).unwrap();
    let copy = base.join("outer").join("inner").join(format!("{id}.mxl-flow"));
    fs::create_dir_all(&copy).unwrap();
    for file_name in ["flow_def.json", "data", "channels"] {
        fs::copy(writer.directory().join(file_name), copy.join(file_name)).unwrap();
    }
    let flows = list_flows(&base);
    assert_eq!(flows.len(), 1, "{flows:?}");
    assert_eq!((flows[0].domain.as_str(), flows[0].directory.as_path()), (PLUGINS_DOMAIN_LABEL, writer.directory()));
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn a_kept_flow_stays_and_a_removed_one_is_not_present() {
    let base = scratch("keep");
    let (kept_id, removed_id) = (new_uuid(), new_uuid());
    let mut kept = Writer::create(&base, &test_flow(&kept_id, 1, 1000)).unwrap();
    let removed = Writer::create(&base, &test_flow(&removed_id, 1, 1000)).unwrap();
    kept.keep_on_drop();
    let reader = Reader::open(&find_flow(&base, &removed_id).unwrap()).unwrap();
    assert!(reader.present());
    drop(kept);
    drop(removed);
    assert!(!reader.present(), "its writer removed it");
    assert!(find_flow(&base, &kept_id).is_some(), "kept after its writer");
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn a_reader_trims_its_rate_toward_its_latency() {
    let base = scratch("trim");
    let id = new_uuid();
    let mut writer = Writer::create(&base, &test_flow(&id, 1, 48000)).unwrap();
    writer.set_clock_locked(false);
    let mut written = 0usize;
    let mut write_ramp = |writer: &mut Writer, count: usize| {
        let ramp: Vec<f32> = (written..written + count).map(|frame| frame as f32).collect();
        writer.write(&[&ramp]);
        written += count;
    };
    write_ramp(&mut writer, 1024);
    let mut reader = Reader::open(&find_flow(&base, &id).unwrap()).unwrap();
    reader.set_latency(256);
    let mut block = [0.0f32; 64];
    // The ramp's value is its frame, so the span of a block is the rate it was read at.
    let mut span = |reader: &mut Reader| {
        reader.read(&mut [&mut block[..]], 48000.0);
        block[63] - block[0]
    };
    assert!((span(&mut reader) - 63.0).abs() < 0.01, "locks at the flow's own rate");
    // 192 frames behind, closer than the latency: a little slower
    assert!((span(&mut reader) - 63.0 * 0.9995).abs() < 0.01, "slower when too close");
    // far behind the latency: faster, by 0.1 % at most
    write_ramp(&mut writer, 328);
    assert!((span(&mut reader) - 63.0 * 1.001).abs() < 0.01, "faster when too far");
    let _ = fs::remove_dir_all(&base);
}

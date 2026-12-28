// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Discovery: the flows under the MXL (Media eXchange Layer) root, in either of the two layouts, libmxl's (as the CBC
//! (Canadian Broadcasting Corporation) tools write it) and the Audio Tap's own.

use crate::{is_private_folder, read_json, ring_bytes, unsigned_32_at, TAP_MAGIC};
use serde_json::Value;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------------------------
// Finding flows

/// The two layouts a flow can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// `<id>.mxl-flow/{flow_def.json, data, channels}`: libmxl, the CBC tools, Ward-Beck plugins.
    Continuous,
    /// `<flow>/{flow_def.json, ring.header, ring.data}`: the Audio Tap's own flows.
    TapRing,
}

/// A flow found under the MXL root (the field names `dir` and `ring_len` stay: other repositories read them).
#[derive(Clone, Debug, PartialEq)]
pub struct FlowInfo {
    pub id: String,
    pub label: String,
    pub domain: String,
    pub dir: PathBuf,
    pub layout: Layout,
    pub channels: usize,
    pub rate: u32,
    pub ring_len: usize,
}

impl FlowInfo {
    /// "Domain · label", for a picker.
    pub fn name(&self) -> String {
        if self.domain.is_empty() {
            self.label.clone()
        } else {
            format!("{} · {}", self.domain, self.label)
        }
    }
}

/// A whole number, or the numerator of a `{"numerator", "denominator"}` rational.
fn number_or_numerator(value: Option<&Value>) -> Option<u64> {
    value.and_then(|present| present.as_u64().or_else(|| present.get("numerator").and_then(|numerator| numerator.as_u64())))
}

/// The flow in `directory`, if it is one (a `flow_def.json` and one of the two layouts).
pub fn flow_at(directory: &Path, domain: &str) -> Option<FlowInfo> {
    let flow_definition = read_json(&directory.join("flow_def.json"))?;
    let folder = directory.file_name()?.to_string_lossy().into_owned();
    let id = ["id", "flow_id"]
        .iter()
        .find_map(|key| {
            flow_definition.get(*key).and_then(|value| value.as_str()).filter(|text| !text.is_empty()).map(str::to_string)
        })
        .unwrap_or_else(|| folder.trim_end_matches(".mxl-flow").to_string());
    let label = flow_definition
        .get("label")
        .and_then(|value| value.as_str())
        .filter(|text| !text.is_empty())
        .unwrap_or(&id)
        .to_string();
    let (layout, channels, rate, ring_length) = if directory.join("ring.header").is_file() {
        let header = fs::read(directory.join("ring.header")).ok()?;
        if header.len() < 64 || unsigned_32_at(&header, 0) != TAP_MAGIC {
            return None;
        }
        (Layout::TapRing, unsigned_32_at(&header, 48) as usize, unsigned_32_at(&header, 44), unsigned_32_at(&header, 52) as usize)
    } else if directory.join("data").is_file() && directory.join("channels").is_file() {
        let mut header = vec![0u8; 0x90];
        use std::io::Read;
        File::open(directory.join("data")).ok()?.read_exact(&mut header).ok()?;
        let channel_count = number_or_numerator(flow_definition.get("channel_count"))
            .map(|count| count as usize)
            .unwrap_or(unsigned_32_at(&header, 0x88) as usize);
        let rate = number_or_numerator(flow_definition.get("sample_rate")).unwrap_or(48000) as u32;
        (Layout::Continuous, channel_count, rate, unsigned_32_at(&header, 0x8C) as usize)
    } else {
        return None;
    };
    if channels == 0 || ring_length == 0 || rate == 0 || ring_bytes(channels, ring_length).is_none() {
        return None;
    }
    Some(FlowInfo {
        id,
        label,
        domain: domain.to_string(),
        dir: directory.to_path_buf(),
        layout,
        channels,
        rate,
        ring_len: ring_length,
    })
}

/// Every flow under `base`, domain by domain (nested domains too, as the Tap walks them). A flow published in
/// several domains (the Tap cross-publishes its Test Signals) is listed once, from the least nested domain.
pub fn list_flows(base: &Path) -> Vec<FlowInfo> {
    let mut out: Vec<FlowInfo> = Vec::new();
    // Another user's folder could offer anything, and links to anywhere: nothing in it is listed.
    if !is_private_folder(base) {
        return out;
    }
    let mut seen = std::collections::HashSet::new();
    let mut queue: Vec<(PathBuf, usize)> = vec![(base.to_path_buf(), 0)];
    while !queue.is_empty() {
        let (domain_path, depth) = queue.remove(0); // breadth first: the least nested copy of a flow comes first
        let Ok(real) = fs::canonicalize(&domain_path) else { continue };
        if !seen.insert(real) {
            continue; // a domain behind a symbolic link (the Tap's wbs-test-signals) is the same folder
        }
        let label = if depth == 0 {
            String::new()
        } else {
            read_json(&domain_path.join("domain_def.json"))
                .and_then(|domain_definition| domain_definition.get("label").and_then(|value| value.as_str()).map(str::to_string))
                .unwrap_or_else(|| {
                    domain_path.file_name().map(|folder_name| folder_name.to_string_lossy().into_owned()).unwrap_or_default()
                })
        };
        let Ok(folder_listing) = fs::read_dir(&domain_path) else { continue };
        let mut entries: Vec<PathBuf> =
            folder_listing.flatten().map(|entry| entry.path()).filter(|entry_path| entry_path.is_dir()).collect();
        entries.sort();
        for entry_path in entries {
            if entry_path.join("flow_def.json").is_file() {
                if depth > 0 {
                    if let Some(flow) = flow_at(&entry_path, &label) {
                        if !out.iter().any(|listed| listed.id == flow.id) {
                            out.push(flow);
                        }
                    }
                }
            } else if depth < 4 {
                queue.push((entry_path, depth + 1));
            }
        }
    }
    out
}

/// The flow `key` names: its universally unique identifier, its folder name or its label.
pub fn find_flow(base: &Path, key: &str) -> Option<FlowInfo> {
    let flows = list_flows(base);
    flows
        .iter()
        .find(|flow| flow.id == key)
        .or_else(|| {
            flows.iter().find(|flow| flow.dir.file_name().map(|folder_name| folder_name.to_string_lossy() == key).unwrap_or(false))
        })
        .or_else(|| flows.iter().find(|flow| flow.label == key))
        .cloned()
}

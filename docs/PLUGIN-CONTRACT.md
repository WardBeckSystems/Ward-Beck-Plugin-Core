<!-- Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). -->
# Plugin contract of Plugin Core

This document tells you what a Ward-Beck module plugin and its hosts share. DSP means Digital Signal Processing.
The source is correct if this document is different.

## New in the contract (newest first)

| Date | Change |
|---|---|
| 2026-12-30 | `wbs_panel::CheckIn::start_to`: the check-in with a port of your own, for tests. |
| 2026-12-19 | `wbs_panel::CheckIn`: a plugin tells the local Audio Tap that it runs. |
| 2026-12-19 | Public names are spelled in full (for example `ModuleDefinition`, `FaceDefinition`). Parameter identifiers, CLAP and VST3 identifiers and saved setting keys did not change. |
| 2026-12-13 | `InsertProcessor::ways` and `InsertProcessor::split` for a module that splits its input. `InsertProcessor::process_keyed` and `InsertProcessor::keyed` for a KEY input. |

## A module DSP: the `InsertProcessor` trait (`inserts/src/lib.rs`)

| Method | Contract |
|---|---|
| `process(sample_rate, channels)` | Processes planar audio in place. |
| `settings()` | Gives the settings to save, as JSON (JavaScript Object Notation), with the names that `set` takes. |
| `set(changes)` | Changes the named settings. A wrong name or a value out of range is an error. |
| `meters()` | Gives what the lamps, meters and screens show. |
| `process_keyed(…, key)`, `keyed()` | Optional KEY input. |
| `ways()`, `split(…)` | Optional. The number of outputs. The default is 1. |

To add an insert, add one `ModuleDefinition { id, name, year, category, make }` to `MODULES`. **Do not change or use an
`id` again.** Saved settings and the API (Application Programming Interface) use it. A module that is removed goes into
`RETIRED`. Then add its golden file (see [README.md](../README.md#golden-files-each-modules-sound-pinned)).

## Commands to a chain of inserts

`InsertChains::post` takes these commands. The browser (`web-dsp/`) and the Audio Tap (`/api/inserts`) use the same
commands.

| Command | Result |
|---|---|
| `{"slot", "add": "M466"}` | Adds a module at the end. |
| `{"slot", "index", "remove": true}` | Removes it. |
| `{"slot", "index", "on": false}` | Bypasses it. |
| `{"slot", "index", "settings": {…}}` | Changes settings. |
| `{"slot", "index", "move": n}` | Moves it to position n. |

`status()` gives `{modules, slots}`. `meters()` gives the meters of each slot. `save()` and `load()` keep the chains.
Each module also has a preamp: `pre_gain_db` (-20 to 40), `pre_drive` and `out_drive` (0 to 100), `out_db` (-20 to 20).

## A plugin panel (`panel/`)

- `Rack::new(face_json)` or `Rack::of(faces)` draws the face. The XTM (Ward-Beck XTM console) tool
  `tools/plugin-faces.mjs` writes `face.json`.
- Implement `Wiring`: `bind(key)` gives the parameter of a control; `meter(name)` gives a meter value.
- A control with no parameter is drawn and does nothing.

## Check-in (`panel/src/check_in.rs`)

Keep an `Option<CheckIn>` in the plugin. In `initialize`, start it one time:

```rust
self.check_in = Some(wbs_panel::CheckIn::start(model, name, wbs_panel::format_of(context.plugin_api()), Self::VERSION));
```

It uses its own thread, not the audio thread. See [HTTP-API.md](HTTP-API.md).

In a test, start it with `CheckIn::start_to(port, …)` and listen on that port of 127.0.0.1. `CheckIn::start` posts to the
Audio Tap that runs on the computer.

## MXL flows (`mxl/`)

MXL (Media eXchange Layer) flows are in shared memory. `Writer::create(base, &FlowSpecification)` makes a flow.
`Writer::write` and `Reader::read` are safe on the audio thread. `list_flows` and `find_flow` find flows. Do not call
them on the audio thread. The format is in [MXL-BRIDGE.md](MXL-BRIDGE.md).

## The browser interface (`web-dsp/src/lib.rs`)

A C ABI (Application Binary Interface): `wbs_alloc`, `wbs_command`, `wbs_reply`, `wbs_io`, `wbs_process` and
`wbs_nrc`. A block is 128 frames, two channels.

## Release contract

A module repository calls `.github/workflows/plugin-release.yml` with its crate name. Push the tag
`plugin-v<version>` in that repository.

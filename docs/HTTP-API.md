<!-- Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). -->
# HTTP API of the plugins

HTTP means HyperText Transfer Protocol. API means Application Programming Interface.

**The plugins have no HTTP server.** A DAW (Digital Audio Workstation) controls them with plugin parameters. They
only send one request to the Audio Tap on the same computer.

## Check-in: `POST http://127.0.0.1:8467/api/daw`

Each instance sends this at the start and then each 30 s.

```json
{"id": "<one for each instance>", "model": "M466C", "name": "COMPRESSOR", "host": "REAPER", "format": "CLAP", "version": "26.12.22"}
```

| Key | Meaning |
|---|---|
| `id` | Necessary. One value for each instance. |
| `model` | Necessary. Model number. |
| `name` | Module name, in capital letters. |
| `host` | File name of the program that loaded the plugin, in capital letters. |
| `format` | `VST3`, `CLAP` or `STANDALONE`. |
| `version` | Plugin version. |

- The Tap answers `{"ok": true}`, or 400 if `id` or `model` is missing.
- `GET /api/daw` gives the instances of the last 90 s. The XTM (Ward-Beck XTM console) lists them.
- If no Tap runs, the plugin ignores the error. Each step has a limit of 300 ms. The DAW does not wait.

The `wbs-modules`, `wbs-ltc-gen` and `wbs-mxl-bridge` bundles of this repository do the check-in.

The full API of the Tap is in the
[Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap) repository.

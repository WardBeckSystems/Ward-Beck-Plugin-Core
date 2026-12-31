# Ward-Beck Plugin Core

[![CI](https://github.com/WardBeckSystems/Ward-Beck-Plugin-Core/actions/workflows/ci.yml/badge.svg)](https://github.com/WardBeckSystems/Ward-Beck-Plugin-Core/actions/workflows/ci.yml)

Every Ward-Beck module plugin, and what they share. **The plugins are free**: no licence key, no iLok, no
activation, nothing locked ([LICENSE-PLUGINS.txt](LICENSE-PLUGINS.txt)). Each plugin lives in its own module repo
(`MODULES.<CATEGORY>.<Mxxx>`, folder `SOFTWARE/plugin`) and depends on this repo's panel kit.

## Manual

**What it is for.** The plugins put the Ward-Beck modules in your DAW (digital audio workstation), the program where you
record and mix. This repository also has what the plugins share, for people who build them.

**How it works.** A plugin has the same sound processing as the module of the same name in the XTM. It works inside the
DAW and needs no Audio Tap. The WBS MXL Bridge is different: it connects a track to MXL (Media eXchange Layer), where
the Audio Tap and the XTM can use it. Each plugin has its own manual: see [Manuals](#manuals).

### How to install a plugin

1. Find the module in the table [Plugins](#plugins) and open its releases.
2. Download the file for your system.
3. Unzip it into the VST3 or the CLAP folder: see **Install** under [Plugins](#plugins).
4. Start the DAW and let it search for plugins.
5. Add the plugin to a track.

The panel of the module opens, and the sound of the track goes through it.

### How to send a track to the XTM

1. Install the WBS MXL Bridge and add it to the track.
2. Make sure that SEND is in. Its green lamp lights.
3. Read the flow name on the panel.
4. Pick this flow at a RECEIVER or a fader of the XTM.

The meters of the XTM show the track. To bring a flow back into the track, push RETURN and pick the flow at FROM. The
[bridge manual](bridge/MANUAL.md) has all controls.

### How to remove a plugin

1. Close the DAW.
2. Run the uninstaller from the zip of the plugin ([uninstall/README.md](uninstall/README.md)).
3. Read the list and confirm.

### When it does not work

| What you see | Cause | What to do |
|---|---|---|
| The DAW does not list the plugin. | The file is in the wrong folder, or the DAW did not search again. | Compare the folder with **Install**, then search again. |
| macOS blocks the plugin. | The macOS builds are not notarised yet. | Run `xattr -dr com.apple.quarantine` on the plugin. |
| The RETURN lamp of the bridge is amber and the track is silent. | No flow is picked, or its sender stopped. | Pick a flow at FROM and start its sender. |
| The XTM does not list the flow of the bridge. | The Tap and the plugin use different MXL folders. | Set `WBS_SHM_BASE` to the same folder for both. |

## New features (newest first)

| Date | Feature |
|---|---|
| 2026-12-25 | M466X Multiband Limiter in `wbs-modules`: 3, 4 or 5 bands, a true-peak ceiling after the sum, stereo and 5.1 linking (XTM.WBSps.ca#265). |
| 2026-12-23 | McCurdy EQ150 insert (M462S) agrees with its data sheet: the MLF band reads at 100 Hz; the HF and LF slopes are 6 dB each octave. |
| 2026-12-20 | New inserts: M406K McCURDY COMPRESSOR, and the McCurdy filters M462N, M462D, M462S and M462T. |
| 2026-12-19 | Each plugin in this repository checks in with the local Audio Tap ([docs/HTTP-API.md](docs/HTTP-API.md)). |
| 2026-12-17 | NRC (National Research Council Canada) time signal in `web-dsp/`; M465M and M465T plate reverbs. |
| 2026-12-14 | The `wbs-modules` bundle (11 plugins), `wbs-ltc-gen`, and MXL Bridge track names from REAPER. |

**For developers:** [plugin contract](docs/PLUGIN-CONTRACT.md) · [HTTP (HyperText Transfer Protocol) API (Application Programming Interface)](docs/HTTP-API.md) · [MIDI (Musical Instrument Digital Interface) support](docs/MIDI.md) · [MXL (Media eXchange Layer) bridge](docs/MXL-BRIDGE.md).

## Plugins

| Module | Plugin | Year | Source | Download (VST3, CLAP and standalone: Windows, macOS, Linux) |
|---|---|---|---|---|
| M404 | Hi-Lo Pass Equalizer | 1968 | [MODULES.FILTERS.M404](https://github.com/WardBeckSystems/MODULES.FILTERS.M404-Equalizer/tree/main/SOFTWARE/plugin) | [releases](https://github.com/WardBeckSystems/MODULES.FILTERS.M404-Equalizer/releases/latest) |
| M462 | Equalizer | 1974 | [MODULES.FILTERS.M462](https://github.com/WardBeckSystems/MODULES.FILTERS.M462-Equalizer-Module/tree/main/SOFTWARE/plugin) | [releases](https://github.com/WardBeckSystems/MODULES.FILTERS.M462-Equalizer-Module/releases/latest) |
| M462A | Equalizer | 1976 | [MODULES.FILTERS.M462A](https://github.com/WardBeckSystems/MODULES.FILTERS.M462A-Equalizer-Module/tree/main/SOFTWARE/plugin) | [releases](https://github.com/WardBeckSystems/MODULES.FILTERS.M462A-Equalizer-Module/releases/latest) |
| M402B | Effects Equalizer | 1970 | [MODULES.FILTERS.M402B](https://github.com/WardBeckSystems/MODULES.FILTERS.M402B-Effects-Equalizer/tree/main/SOFTWARE/plugin) | [releases](https://github.com/WardBeckSystems/MODULES.FILTERS.M402B-Effects-Equalizer/releases/latest) |
| M462B | Parametric EQ | 1974 | [MODULES.FILTERS.M462B](https://github.com/WardBeckSystems/MODULES.FILTERS.M462B-Equalizer-Module/tree/main/SOFTWARE/plugin) | [releases](https://github.com/WardBeckSystems/MODULES.FILTERS.M462B-Equalizer-Module/releases/latest) |
| M464 | High Pass / Low Pass Filter | 1976 | [MODULES.FILTERS.M464](https://github.com/WardBeckSystems/MODULES.FILTERS.M464-High-Pass-Low-Pass-Filter/tree/main/SOFTWARE/plugin) | [releases](https://github.com/WardBeckSystems/MODULES.FILTERS.M464-High-Pass-Low-Pass-Filter/releases/latest) |
| M406B | Compressor/Limiter | 1969 | [MODULES.DYNAMICS.M406B](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M406B-Compressor-Limiter/tree/main/SOFTWARE/plugin) | [releases](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M406B-Compressor-Limiter/releases/latest) |
| M466 | Compressor - Limiter | 1976 | [MODULES.DYNAMICS.M466](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M466-Limiter-Compressor-Module/tree/main/SOFTWARE/plugin) | [releases](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M466-Limiter-Compressor-Module/releases/latest) |
| M467 | Noise Gate | 1976 | [MODULES.DYNAMICS.M467](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M467-Noise-Gate-and-Meter-Module/tree/main/SOFTWARE/plugin) | [releases](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M467-Noise-Gate-and-Meter-Module/releases/latest) |

Each plugin is one Rust crate: the module's signal path (`dsp`, also run by the
[Ward-Beck Audio Tap](https://github.com/WardBeckSystems/Ward-Beck-Audio-Tap) as an insert) and its front panel,
the module's face as the XTM draws it. Every panel carries the WBS logo bottom right (a link to
[ward-beck.ca](https://ward-beck.ca)).

**Bundles in this repository:**

| Bundle | Plugins | Source |
|---|---|---|
| `wbs-modules` | WBS M466C Compressor, M466L Limiter, M466D De-esser, M466S Noise Reduction, M464V Variable Filter, M462P Parametric Equalizer, M402G Graphic Equalizer, M404F FIR Filter, M467E Expander, M466R RMS Limiter, M406L Leveler, M466X Multiband Limiter: the XTM racks' DSP (`inserts/`) behind each module's XTM face (`modules/faces/`, from the XTM's `tools/plugin-faces.mjs --core`) | [modules/](modules) |
| `wbs-ltc-gen` | WBS LTC Generator: every LTC generator of the Audio Tap's LTC rack (TC24 … TC100; UTC, COMPUTER, OFFSET, TAI, or the DAW's TRANSPORT; ST 309 date) | [ltc/](ltc) |
| `wbs-mxl-bridge` | WBS MXL Bridge: SEND / RETURN through MXL | [bridge/](bridge), [docs/MXL-BRIDGE.md](docs/MXL-BRIDGE.md) |

Build one: `cargo xtask bundle wbs-modules --release` (or `wbs-ltc-gen`, `wbs-mxl-bridge`); WBSps.ca's
`tools/build_plugins.py MODULES LTCGEN` builds, deploys and loads them in REAPER.

**Formats.** VST3, CLAP and a standalone application for Windows, macOS (universal) and Linux, in each module
repo's releases. AAX (Pro Tools) for Windows and macOS: [Ward-Beck AAX releases](https://github.com/WardBeckSystems/Ward-Beck-Plugin-Core/releases?q=aax).
TDM / RTAS for legacy Pro Tools 9 and 10 HD systems are not built yet.

**Install.** Unzip the VST3 into `C:\Program Files\Common Files\VST3`, `/Library/Audio/Plug-Ins/VST3` or `~/.vst3`,
and the CLAP into `…\Common Files\CLAP`, `/Library/Audio/Plug-Ins/CLAP` or `~/.clap`. The macOS builds are not
notarised yet: if macOS blocks one, run `xattr -dr com.apple.quarantine` on it.

### The earlier C++ suite

The C++ CLAP suite that came first (`2030.env/vst` in WBSps.ca) is filed module by module too: each module repo's
`SOFTWARE/cpp` holds that module's processor and editor (`vst/`), the DSP cores it uses (`dsp/`), its CLAP shell
and parameter table (`shell/`), its panel layout, circuit diagram and panel art (`gui/`), its catalog entry
(`<Mxxx>.json`) and build plan (`notes/`): [M402](https://github.com/WardBeckSystems/MODULES.FILTERS.M402-Equalizer/tree/main/SOFTWARE/cpp), [M404](https://github.com/WardBeckSystems/MODULES.FILTERS.M404-Equalizer/tree/main/SOFTWARE/cpp), [M405D](https://github.com/WardBeckSystems/MODULES.METER.M405D-Extended-Range-VU-Meter/tree/main/SOFTWARE/cpp), [M406](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M406-Compressor-Limiter/tree/main/SOFTWARE/cpp), [M462A](https://github.com/WardBeckSystems/MODULES.FILTERS.M462A-Equalizer-Module/tree/main/SOFTWARE/cpp), [M462B](https://github.com/WardBeckSystems/MODULES.FILTERS.M462B-Equalizer-Module/tree/main/SOFTWARE/cpp), [M464](https://github.com/WardBeckSystems/MODULES.FILTERS.M464-High-Pass-Low-Pass-Filter/tree/main/SOFTWARE/cpp), [M466](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M466-Limiter-Compressor-Module/tree/main/SOFTWARE/cpp), [M466M](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M466M-Compressor-Meter-Module/tree/main/SOFTWARE/cpp), [M467](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M467-Noise-Gate-and-Meter-Module/tree/main/SOFTWARE/cpp), [M472](https://github.com/WardBeckSystems/MODULES.FILTERS.M472-Equalizer-Module/tree/main/SOFTWARE/cpp), [M522B](https://github.com/WardBeckSystems/MODULES.FILTERS.M522B-Equalizer-Module/tree/main/SOFTWARE/cpp), [M7880](https://github.com/WardBeckSystems/MODULES.COMMUNICATION.M7880-Intercom-System/tree/main/SOFTWARE/cpp).

## Manuals

Each plugin has a manual beside its source: what the module was, how to install it, the panel with every control
numbered, ranges and defaults, signal flow, the same DSP in the Audio Tap, specifications and troubleshooting.

| Plugin | Manual |
|---|---|
| M404 Hi-Lo Pass Equalizer | [MANUAL.md](https://github.com/WardBeckSystems/MODULES.FILTERS.M404-Equalizer/blob/main/SOFTWARE/plugin/MANUAL.md) |
| M462 Equalizer | [MANUAL.md](https://github.com/WardBeckSystems/MODULES.FILTERS.M462-Equalizer-Module/blob/main/SOFTWARE/plugin/MANUAL.md) |
| M462A Equalizer | [MANUAL.md](https://github.com/WardBeckSystems/MODULES.FILTERS.M462A-Equalizer-Module/blob/main/SOFTWARE/plugin/MANUAL.md) |
| M402B Effects Equalizer | [MANUAL.md](https://github.com/WardBeckSystems/MODULES.FILTERS.M402B-Effects-Equalizer/blob/main/SOFTWARE/plugin/MANUAL.md) |
| M462B Parametric EQ | [MANUAL.md](https://github.com/WardBeckSystems/MODULES.FILTERS.M462B-Equalizer-Module/blob/main/SOFTWARE/plugin/MANUAL.md) |
| M464 High Pass / Low Pass Filter | [MANUAL.md](https://github.com/WardBeckSystems/MODULES.FILTERS.M464-High-Pass-Low-Pass-Filter/blob/main/SOFTWARE/plugin/MANUAL.md) |
| M406B Compressor/Limiter | [MANUAL.md](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M406B-Compressor-Limiter/blob/main/SOFTWARE/plugin/MANUAL.md) |
| M466 Compressor - Limiter | [MANUAL.md](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M466-Limiter-Compressor-Module/blob/main/SOFTWARE/plugin/MANUAL.md) |
| M467 Noise Gate | [MANUAL.md](https://github.com/WardBeckSystems/MODULES.DYNAMICS.M467-Noise-Gate-and-Meter-Module/blob/main/SOFTWARE/plugin/MANUAL.md) |
| M459S SONIC Distortion | [MANUAL.md](https://github.com/WardBeckSystems/M459S-SONIC.WBSps.ca/blob/main/plugin/MANUAL.md) |
| Watermark | [MANUAL.md](https://github.com/WardBeckSystems/Ward-Beck-Watermark/blob/main/MANUAL.md) |
| MXL Bridge | [MANUAL.md](https://github.com/WardBeckSystems/Ward-Beck-Plugin-Core/blob/main/bridge/MANUAL.md) |

The panel pictures (`manual/panel.png`, numbered; `manual/panel-pressed.png`, buttons in) are made by
`python3 tools/plugin_manuals.py --build` in a WBSps.ca checkout: it opens each standalone on a headless display with
`WBS_PANEL_MAP=<file.json>`, which makes `wbs-panel` write where every control sits for one frame
(`panel/src/map.rs`; off, and free, when the variable is unset).

## Building

```bash
cd SOFTWARE/plugin                              # in a module repo
cargo xtask bundle wbs-m464 --release          # target/bundled/wbs-m464.vst3 and .clap
cargo test --locked --no-default-features      # the DSP's tests, as the release runs them
cargo run --release --features standalone --bin wbs-m464-standalone   # the panel without a DAW
```

### Golden files: each module's sound, pinned

`inserts/tests/golden.rs` gives every insert module (all of `MODULES`) an impulse and a 1 kHz sine stepped from
-60 to 0 dBFS, at its defaults and at a working setting. It checks the response against
`inserts/tests/golden/<ID>.json`:
- the first samples (±1e-4);
- 31 third-octave magnitudes, the energy and tail, and each step's level (±0.1 dB);
- the response's time centre (±0.1 ms).

The test also fails if a module answers differently twice, or if a working setting changes nothing. It runs with
`cargo test --workspace` (CI). When a change to a module's sound is meant, write the files again and commit them
with it:

```bash
WBS_GOLDEN_BLESS=1 cargo test -p wbs-inserts --test golden
```

Inside a [WBSps.ca](https://github.com/WardBeckSystems/WBSps.ca) checkout, `python3 tools/build_plugins.py`
builds and tests every plugin, deploys it into `~/.vst3` and `~/.clap`, and checks that REAPER starts and loads
each one as VST3 and as CLAP.

**Releases.** Each module repo's `.github/workflows/plugin.yml` calls this repo's
[`plugin-release.yml`](.github/workflows/plugin-release.yml): push a tag `plugin-v<version>` in the module repo
and it builds Windows, macOS and Linux and publishes the release.

## The complexity gate of the Ward-Beck repositories

One gate for every repository that holds Rust or Python (WardBeckSystems/XTM.WBSps.ca#300). It fails CI (Continuous
Integration) on a new or grown complex function: `clippy::cognitive_complexity` over 25, `clippy::too_many_arguments`
over 7, or `ruff --select C901` over 10. What is over a limit today is in each repository's
`.github/complexity-baseline.json`.

A repository calls it from `.github/workflows/complexity.yml` with
`uses: WardBeckSystems/Ward-Beck-Plugin-Core/.github/workflows/complexity.yml@main`. A job that needs its own
preparation uses the action `WardBeckSystems/Ward-Beck-Plugin-Core/.github/actions/complexity-gate@main` instead.

To write a baseline again (only with a reason; making the function smaller is better), in a checkout of the judged
repository, with this one beside it:

    RUSTUP_TOOLCHAIN=1.94.1 RUFF="pipx run ruff==0.15.11" \
      python3 -I ../Ward-Beck-Plugin-Core/.github/actions/complexity-gate/complexity-gate.py --write-baseline

Folders that cannot be measured are named, with the reason, in `.github/complexity-gate.json`. The rules and their
limits: [the script](.github/actions/complexity-gate/complexity-gate.py).

## In this repo

| Folder | What |
|---|---|
| `mxl/` | `wbs-mxl`: MXL flows for the plugins. `Writer` puts a plugin's audio into an MXL flow (the open libmxl continuous layout, domain "Ward-Beck Plugins", Active while held), `Reader` plays any flow back (the Tap's own rings too), behind its writer, resampled and drift-corrected. Real-time safe. [docs/MXL-BRIDGE.md](docs/MXL-BRIDGE.md) |
| `bridge/` | **WBS MXL Bridge** (`wbs-mxl-bridge`): the conduit plugin. SEND puts the track into its own MXL flow, RETURN plays any MXL flow into the track (the Audio Tap's program bus, a Bit Spitter, a POD-33 tone, another plugin's SEND), so the Audio Tap and XTM route to and from the DAW. `cargo xtask bundle wbs-mxl-bridge --release` |
| `panel/` | `wbs-panel`: module front panels for plugin editors, drawn with egui (no images, sharp at any size). `Rack` draws a module's face as the XTM ([xtm.wbsps.ca](https://xtm.wbsps.ca)) draws it, from the `face.json` beside each plugin crate, which the XTM's `tools/plugin-faces.mjs` writes from the same panel definition the website uses (`node tools/plugin-faces.mjs --check` tells when one is stale): the Ward-Beck.ca rack grey with silver trims, the brand top left, a Robertson screw top centre, the model number top right, what it does at the foot; ribbed Bakelite knobs with coloured caps (and the winged rings of concentric pairs), push keys, lamps, engraving and wires, the edgewise VU; the WBS logo bottom right, a link to ward-beck.ca. Each plugin wires the face's settings to its parameters (`Wiring`). `Face` is the earlier kit, after the concept drawing in `art/`, still used by SONIC and the MXL bridge. The engraving is set in Liberation Sans Bold (`panel/fonts`, SIL Open Font License). |
| `inserts/` | `wbs-inserts`: the module DSP (Digital Signal Processing) behind one trait (`InsertProcessor`), and chains of modules by name. The Audio Tap and the XTM use it. |
| `filter-design/` | `wbs-filter-design`: the filter sections that the DSP modules share. |
| `web-dsp/` | `wbs-web-dsp`: the inserts and the NRC time signal for the browser. |
| `modules/`, `ltc/` | The `wbs-modules` and `wbs-ltc-gen` bundles. |
| `xtask/` | `cargo xtask bundle`. |
| `uninstall/` | Scripts that remove the plugins ([uninstall/README.md](uninstall/README.md)). |
| `art/` | `concept-rack-gemini.svg`: the concept rendering of the M582C / M584 / M456 / M407 rack the earlier `Face` kit follows (a concept drawing, not archive evidence). |
| `build-shims/linux/` | pkg-config shims for building on a machine without `libx11-xcb-dev` / `libjack-dev` (run `build-shims/linux/links.sh` once, then `PKG_CONFIG_PATH=build-shims/linux LIBRARY_PATH=build-shims/linux/lib`). |
| `.github/workflows/` | `plugin-release.yml`: the release build every module repo calls. |

**MXL.** Every plugin can be a conduit to MXL, the shared-memory media exchange the Audio Tap and XTM use:
[docs/MXL-BRIDGE.md](docs/MXL-BRIDGE.md) is the twenty-step plan and the format; the bridge plugin is the first to do it.

Plugins are built with [nih-plug](https://github.com/robbert-vdh/nih-plug).

Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).

## Reference documents

- [SBOM.md](SBOM.md): Software Bill of Materials (SBOM) — Ward-Beck-Plugin-Core

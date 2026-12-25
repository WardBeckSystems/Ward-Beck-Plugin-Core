# WBS MXL Bridge — plugin manual

The MXL Bridge is a conduit, not a module of the 1970s: a VST3 / CLAP insert (and standalone app) that connects a DAW
track to MXL, the shared-memory media exchange the Ward-Beck Audio Tap and the XTM route through. **SEND** puts the
track into an MXL flow of its own; **RETURN** plays any MXL flow into the track (the Tap's program bus, a Bit Spitter,
another plugin's SEND). Both together are an insert loop: send to the Tap, route and process in the XTM, return. No
network and no daemon sit in the audio path. The format and the plan are in [docs/MXL-BRIDGE.md](../docs/MXL-BRIDGE.md).

## Install

Free. No key, no activation.

| OS | VST3 | CLAP |
|---|---|---|
| Linux | `~/.vst3/wbs-mxl-bridge.vst3` | `~/.clap/wbs-mxl-bridge.clap` |
| Windows | `C:\Program Files\Common Files\VST3\` | `C:\Program Files\Common Files\CLAP\` |
| macOS | `/Library/Audio/Plug-Ins/VST3/` or `~/Library/Audio/Plug-Ins/VST3/` | `/Library/Audio/Plug-Ins/CLAP/` or `~/Library/Audio/Plug-Ins/CLAP/` |

Build from the Ward-Beck-Plugin-Core folder (the bridge is a member of its workspace):

```bash
cargo xtask bundle wbs-mxl-bridge --release      # target/bundled/wbs-mxl-bridge.vst3 and .clap
cargo run --release -p wbs-mxl-bridge --features standalone --bin wbs-mxl-bridge-standalone -- --backend dummy
```

The standalone `wbs-mxl-bridge-standalone` shows the panel without a DAW. `--backend auto` (the default) uses JACK
when it is there and falls back to `dummy` (no audio in or out). On Linux `--backend alsa` with `--input-device` /
`--output-device` plays through ALSA; `--sample-rate` and `--period-size` (default 48000 / 512) apply to every backend
but JACK. `--help` lists the rest. With `dummy` the SEND flow is still made, so the Tap can see it.

The MXL root is `/dev/shm/mxl` on Linux and `<temp>/mxl` on macOS and Windows; `WBS_SHM_BASE` overrides it. The
Audio Tap and the plugin must use the same root. On Linux, when another user holds `/dev/shm/mxl`, the root is
`/dev/shm/mxl-<user number>` (see [docs/MXL-BRIDGE.md](../docs/MXL-BRIDGE.md)).

## The panel

![MXL Bridge panel at default settings, numbered](manual/panel.png)

The panel stands upright as in the console: WBS and MXL at the top, SEND above RETURN. The WBS logo bottom right
opens ward-beck.ca.

## Controls

| # | Control | Range | Default | What it does |
|---|---|---|---|---|
| 1 | SEND (red push) | in / out | in | In: the track as it comes in (before RETURN) is written into this instance's own MXL flow, in the domain "Ward-Beck Plugins". The audio carries on untouched. Out: nothing is written. |
| 2 | SEND lamp (green) | — | on | Lit while SEND is in and the flow exists. |
| 3 | SEND flow name (readout) | — | `WBS MXL Bridge xxxx` | The label the Tap and the XTM list the flow under: `WBS MXL Bridge` plus the first four characters of its UUID (so it differs between installs; `bcb2` in the picture). The UUID is made once and saved with the session, so routes to it hold when the session is reopened; a duplicated track gets a new one. `no flow` if the flow could not be made. |
| 4 | RETURN (white push) | in / out | out | In: the track's output is replaced by the flow chosen in FROM, at the RETURN level. With no flow, or before it opens, the track is silent. |
| 5 | RETURN lamp | — | off | Green: following a moving writer. Amber: RETURN is in but waiting (no flow chosen, the flow is gone, or its writer has stopped). Off: RETURN out. |
| 6 | RETURN LEVEL (knob) | −60 … +12 dB | 0.0 dB | Gain on the returned flow only, smoothed over 20 ms. No effect with RETURN out. |
| 7 | FROM (drop-down) | the flows found | choose a flow | Every MXL flow under the root except this instance's own SEND, listed as label (channels, rate), rescanned every 2 s. The choice is saved with the session by UUID; a flow that has gone shows as `<id> (gone)` and is picked up again when it comes back. Empty list: "no MXL flows (is the Audio Tap running?)". |

## Pressed in

![MXL Bridge with RETURN pressed in](manual/panel-pressed.png)

RETURN is in and its lamp is amber: no flow is chosen in FROM yet, so the bridge waits and the track is silent.

## Signal flow

```mermaid
flowchart LR
  IN[track in] --> S{SEND in?}
  S -- yes --> W[MXL writer: own flow, 10 s ring] --> TAP[Audio Tap / XTM]
  S --> R{RETURN in?}
  R -- no --> OUT[track out]
  TAP2[chosen MXL flow] --> RD["reader: 2,048 frames behind the writer,<br/>resampled, drift-corrected"]
  R -- yes --> RD --> G[RETURN LEVEL] --> OUT
```

Finding and opening flows happens on the bridge's own thread (every 500 ms); the audio thread only copies through
memory maps.

## Operating tips

- Knobs: drag up / down; Shift while dragging for fine; the scroll wheel moves 1 %; double-click returns to the default.
- Push-buttons latch: click toggles; pressed in = on, the cap sits lower and darker.
- To feed the Tap only, leave SEND in and RETURN out: the plugin adds no latency and changes nothing.
- For an insert loop, route the SEND flow through the XTM, then pick the result in FROM. With RETURN in, the plugin
  reports the reader's latency (2,048 frames at the flow's rate, about 43 ms at 48 kHz) so the host can compensate.
- A flow at another rate (48 kHz into a 44.1 kHz session) is resampled on the way in. A mono flow fills both sides;
  extra flow channels are skipped.
- SEND writes at most two channels (the track's first two).

## In the Ward-Beck Audio Tap

The bridge has no insert form: it is the way in and out of the Tap. Its SEND flow is an open MXL continuous flow
(`<root>/domain-wbs-plugins/<uuid>.mxl-flow`), and the Tap's domain scan lists it like any other: in its `/api` scan,
the XTM Data tab, Discovery and the Receivers' MoIP picker. Any flow the Tap makes can be picked in FROM.

## Specifications

| | |
|---|---|
| Latency | 0 with RETURN out; with RETURN in, the reader's latency (2,048 frames at the flow's rate, less for a very short ring), reported to the host |
| Sample rates | any; the SEND flow is written at the session rate, a RETURN flow at another rate is resampled (drift trim up to ±0.1 %) |
| Channels | stereo in / out, or mono in / out |
| SEND flow | planar 32-bit float, 10 s ring, label `WBS MXL Bridge xxxx` |
| Parameters | 3 (SEND, RETURN, RETURN LEVEL), plus the SEND UUID and the FROM choice saved in the state |
| Formats | VST3, CLAP, standalone |
| IDs | CLAP `ca.ward-beck.mxl-bridge`; VST3 class `WBS-MXL-Bridge01` |
| Version | 26.12.22 |
| MIDI | no MIDI input or output |
| Check-in | tells the Audio Tap on this computer that it runs ([docs/HTTP-API.md](../docs/HTTP-API.md)) |

## Troubleshooting

- **The track went silent:** RETURN is in with no flow chosen, or the flow's writer stopped (amber lamp). Pick a flow
  in FROM or put RETURN out.
- **FROM is empty:** no flows under the MXL root. Start the Audio Tap, and check both use the same root
  (`WBS_SHM_BASE`).
- **SEND shows `no flow`:** the flow could not be made under the MXL root (permissions, or the folder is missing). The
  host's log has the reason ("cannot make the SEND flow under ...").
- **The Tap does not show my SEND:** SEND is out (lamp dark), or the Tap and the plugin use different roots.
- **The host does not list it:** check the bundle is in the VST3 / CLAP folder above, then rescan plugins.
- **Linux standalone without sound:** with no JACK server, `auto` falls back to `dummy`. Start JACK, or run with
  `--backend alsa --output-device <name>` (an empty name lists the devices).

Anthony Peter Kuzub — Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). Licensed under the Apache License 2.0; maintainer: i@like.audio

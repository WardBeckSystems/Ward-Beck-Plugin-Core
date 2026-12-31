# The MXL bridge: Ward-Beck plugins ⇄ MXL ⇄ the Audio Tap and XTM

A Ward-Beck VST3 / CLAP plugin is a conduit to MXL: it writes what it hears into an MXL flow, and plays an
MXL flow back into the DAW. The Audio Tap (Rust) and XTM (the HTML racks) see a plugin's flow like any other,
and a plugin can return any flow the Tap or XTM make. MXL shared memory is the bridge; no network, no daemon
in the audio path.

## Analysis: twenty steps

1. **What MXL is here.** MXL (EBU DMF) flows live in shared memory under `<shm>/<domain>/<flow>/`:
   `/dev/shm/mxl` on Linux, `<temp>/mxl` on macOS and Windows, `WBS_SHM_BASE` overrides. The folder is used only
   when it is private: a real folder (not a symbolic link) of this user or of root that others cannot write. A
   missing folder is made with mode 0755; this user's own folder loses group and others write permission. When
   another user holds `/dev/shm/mxl`, this user's flows are in `/dev/shm/mxl-<user number>`; writers open every
   file with `O_NOFOLLOW`. A flow is planar
   Float32 audio in a ring, timed against TAI (SMPTE 2059-1).
2. **Two layouts exist, and the bridge reads both.** The Tap's own flows are `ring.header` (64 bytes, magic
   `MXL1`; write head at 8, sample rate at 44, channels at 48, ring length at 52) and `ring.data`. Flows that
   other writers own use the open MXL *continuous* layout that libmxl and the CBC tools write:
   `<id>.mxl-flow/{flow_def.json, data, channels}`, `data` a 2,064-byte header (channels at 0x88, ring length at
   0x8C, the writer's absolute head index, a u64, at 0xC8) and `channels` the planar ring.
3. **Plugins write the open layout.** A plugin's flow is a continuous `.mxl-flow`: the format libmxl, mxl-info and
   the Tap's external-flow reader (`ExtFlow`) already understand. The writer holds an exclusive `flock` on
   `data` while it runs, which is how MXL tools tell an *Active* flow.
4. **Where plugin flows live.** One domain for all of them: `<shm>/domain-wbs-plugins/` with a `domain_def.json`
   (label "Ward-Beck Plugins"). The Tap's domain scan walks every domain folder, so the flows show up in its
   `/api` scan, XTM's Data tab, Discovery and the Receivers' MoIP picker without changes to either.
5. **A flow's identity.** Each plugin instance gets a UUID once and keeps it in the plugin state (`#[persist]`),
   so a reopened session writes to the same flow and every route to it in the Tap / XTM still holds. The label
   is the host application and the start of the UUID, e.g. "REAPER 3F2A", so the Stream Manager finds a DAW's flows by its name.
   The host does not give the track to nih-plug, so in REAPER a script (`bridge/reaper/wbs_mxl_bridge_tracks.lua`,
   started from `Scripts/__startup.lua`) reads each bridge's SEND UUID from its state once a second and writes
   `<flow>/track.json` (`number`, `name`, `project`, `app`). The bridge then renames its flow after the track
   ("REAPER 3 KICK") and adds `track` and the tags `urn:x-wbs:track-number` / `urn:x-wbs:track-name` to its
   `flow_def.json`; a renamed or moved track renames the flow within two seconds.
6. **A shared crate, not code in each plugin.** `wbs-mxl` (this repo, `mxl/`): `Writer` and `Reader`, no
   nih-plug, no Tap code, only `memmap2` and `libc`/`windows` file locking. Every module plugin, the bridge, and
   later the Pro Tools builds use the same crate; the format is written in one place.
7. **The writer.** `Writer::create(base, &FlowSpecification)` makes the folder, writes
   `flow_def.json` (NMOS-style: id, label, format audio, media_type audio/float32, sample_rate {numerator,
   denominator}, channel_count, bit_depth 32, domain id and label), the 2,064-byte `data` header and the
   zeroed `channels` ring, takes the lock and maps `data` and `channels` read-write.
8. **Writing from the audio thread.** `Writer::write(&[&[f32]])` copies the block into the ring at the head
   (wrapping), then publishes the new absolute head index at 0xC8 with a release store. No allocation, no
   syscalls, no locks in `process()`: the maps were made in `initialize()`.
9. **Ring size.** 10 seconds at the host's rate (480,000 frames at 48 kHz), the same as the Tap's rings, so
   XTM's eye and the Tap's 10-second views work on plugin flows as they are.
10. **The reader.** `find_flow(base, key)` finds a flow by UUID, folder or label in any domain and detects its
    layout. `Reader::open(&flow)` maps the ring read-only and reads the writer's head (0xC8 index modulo the ring, or `ring.header`'s head).
11. **Reading behind the writer.** The reader keeps its own cursor a fixed latency behind the writer's head
    (default 2,048 frames, about 43 ms at 48 kHz) and advances it by each block. If the distance leaves its
    window (the writer stalled, restarted or jumped), it snaps back to head minus latency. That is how the Tap's
    Receivers follow a flow (`apps/receivers`), so a plugin and a test point behave the same.
12. **Clock domains.** The DAW's audio clock and the writer's clock are not the same crystal. The reader
    resamples by the rate ratio (linear, fractional cursor) and corrects slow drift by nudging the ratio by up
    to ±0.1 % toward the target latency, so it never needs to snap in normal running.
13. **Rates.** A flow at 48 kHz played into a 44.1 kHz session is resampled by the same path (step 12); a
    plugin's own flow is written at the session rate and says so in `flow_def.json`.
14. **Channels.** Send writes the plugin's channels (mono or stereo); Return maps the flow's first channels onto
    the plugin's outputs (a mono flow fills both sides; extra flow channels are skipped).
15. **The conduit plugin.** `WBS MXL Bridge` (this repo, `bridge/`): a VST3 / CLAP / standalone insert with
    **SEND** (input → its MXL flow, audio passes through) and **RETURN** (output ← a chosen MXL flow), each a
    latching button with its lamp, a return level, and the flow picker. SEND and RETURN together make an insert
    loop through MXL: send to the Tap, route through XTM, return.
16. **Picking a return flow.** The panel lists the flows it finds (scanned off the audio thread, every
    2 seconds) by domain and label; the choice is kept in the plugin state by UUID. Its lamp is green while the
    reader is locked to a moving writer, amber while waiting, off when RETURN is out.
17. **Latency.** With RETURN in, the plugin reports its reader latency to the host so the DAW can compensate;
    SEND alone adds none.
18. **Every module plugin can do the same.** The modules' plugins (M404 … M467) get SEND / RETURN through the
    same crate when their front panels have room for it; the bridge comes first because it is the conduit on
    its own, usable with any plugin from any maker.
19. **Proving it.** `wbs-mxl` tests write with `Writer` and read with an independent copy of the Tap's
    `ExtFlow` rules (head at 0xC8, planar wrap), across a wrap and a writer restart; the live check runs a writer
    and asks the running Tap (`:8467`) for its domain scan to see the flow listed and Active.
20. **Shipping.** The bridge is built and loaded with the others (`tools/build_plugins.py` in WBSps.ca, REAPER
    loads it as VST3 and CLAP); releases ride the same `plugin-release.yml`. The format is free and open: any
    MXL reader can take a plugin's flow, and the plugins stay free (LICENSE-PLUGINS.txt).

## Where things are

| Piece | Where |
|---|---|
| MXL reader and writer | `mxl/` (crate `wbs-mxl`) |
| The conduit plugin | `bridge/` (crate `wbs-mxl-bridge`): `cargo xtask bundle wbs-mxl-bridge --release` |
| The Tap's MXL engine (its own flows, the domain scan, `ExtFlow`) | Ward-Beck-Audio-Tap `apps/mxl` |
| XTM, where the flows are routed and seen | Data tab, Discovery, Receivers (MoIP picker), the router |

Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).

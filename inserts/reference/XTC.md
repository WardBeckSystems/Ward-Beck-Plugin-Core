# Crosstalk cancellation (XTC): what the M705C is built on (the CTC-1 until 2026-12-17: its id is still `CTC-1`)

Kept with the DSP (user, 2026-12-12: "i want to make sure all of this is kept in the rust and dsp library of the cross
talk echo plugin"). The code:

| | |
|---|---|
| `inserts/src/xtc.rs` | the library: geometry, head shadow, Spatial Intercom's XTC settings, and Colin Fahy's Python rewritten in Rust for files (bit-exact against it, see *Checked*) |
| `inserts/src/ctc.rs` | M705C, the live insert (PROCESSING → ECHO in the XTM): the same recursion as a sample-by-sample feedback loop |
| `inserts/examples/xtc.rs` | the Python's command, in Rust: `cargo run --release -p wbs-inserts --example xtc -- in.wav out.wav -s 0.8 -l 1.5 -e 0.215` |
| `inserts/reference/crosstalk_cancellation/` | the Python and its paper (`CrosstalkCancellation.pdf`), unchanged, MIT, © 2016 Colin Fahy |

## What crosstalk cancellation does

Binaural audio is meant for headphones: each ear hears only its own channel. Over two speakers each ear also hears the
opposite speaker (crosstalk), and the 3D image falls apart. XTC sends an inverted, delayed and quieter copy of each
channel from the other speaker so that, at the listener's head, the crosstalk cancels. Done well, a pair of speakers
reproduces sound from the sides and from behind.

## ROOM: every XTC has a room

Each M705C carries a room designation, A … E, as Spatial Intercom's users and inputs do. Its badge colours: **A** red,
**B** blue, **C** green, **D** pink, **E** amber. The geometry belongs to that room's speakers, and the room's
reflections decide how well the cancellation works, so an M705C is never without one (default A; `room` accepts `"C"`
or `"ROOM C"`). In Spatial Intercom a user has a default room and each of their inputs a room; an input shown as a bare
black **ROOM** has none, and should take its user's.

### The rooms themselves (`xtc::Room`, M705C `rooms`)

Spatial Intercom's Admin › Rooms page, one tab per room (`RoomData`, `defaultRoom` in its `rooms_defs.ts`). Each input
that is in a room is encoded by its C++ `advanced_spatializer` (not public) to 3rd-order Ambisonics with reflections
off the room's six surfaces; the controls it sends are `reflections`, `shape`, `attn`, `highshelf`, `lowshelf`.
Every M705C keeps all five rooms in its settings (`rooms`: `{"A": RoomData, …}`, a `node.rooms` list, or one RoomData
with its letter), checked against these ranges, and hands them on with the module. The cancelling does not use them:
in Spatial Intercom they act on the encoder, before the XTC.

| Section | Control | Key | Range | Default |
|---|---|---|---|---|
| Algorithm | Enable Room Simulation | `enabled` | on / off | off |
| | Reflection count | `reflections` | 0 … 236 | 0 (sent only while enabled) |
| Room Shape | Room Size | `room.size` | 5 … 20 (unit not given; metres?) | 10 |
| | Room Depth, Height, Width | `room.depth` `.height` `.width` | 0 … 1 | 0.5 |
| Attenuation | Front, Back, Left, Right, Ceiling, Floor | `attn.front` … `attn.floor` | 0 … 1 | 0 |
| EQ | High Band Gain, Frequency | `eq.high.gain`, `eq.high.freq` | −15 … +5 dB, 1000 … 10000 Hz | 0 dB, 8000 Hz |
| | Low Band Gain, Frequency | `eq.low.gain`, `eq.low.freq` | −15 … +5 dB, 20 … 600 Hz | 0 dB, 100 Hz |

## 1. XTC in Spatial Intercom

A setting of each user's binaural decoder inside its DSP engine. Its C++ audio processing is not public; only the
settings and their control path are.

```text
Admin › Users › (user) › XTC section          UserEditor.vue
   → socket '-users.user.xtc' {user, xtc}
Server users module                            users.js:374
   → graph builder event 'modifyxtc'           dsp_graph_builder.js:198
SimpleUsersModule.setXTCSettings()             dsp_modules.js:403
   → AdvancedBinauralDecoder.remote.set('xtc', settings)
C++ DSP node 'advanced_binaural_decoder'       (not public)
```

- The editor also sends `user.modify`, so the settings are saved with the user.
- They are sent to the DSP again whenever the decoder comes back online (`onRemoteAlive`) and whenever the audio graph is
  rebuilt.

Where it sits, per user:

- Advanced binaural decoder: 3rd-order Ambisonics in, binaural stereo out, steered by that user's headtracker.
- A second stereo "ref" bus: stereo sources skip the binaural rendering on this path.
- The two switches are these two paths: Enable for Binaural (the decoder's output), Enable for Stereo (the ref bus).

Settings per user (`XTCSettings`; `xtc::SpatialIntercom` in Rust; M705C takes them as they are):

| Field | Default | In the editor | Meaning | M705C |
|---|---|---|---|---|
| `enabled_bin` | false | Enable for Binaural | XTC on the binaural output | either on = IN |
| `enabled_st` | false | Enable for Stereo | XTC on the stereo ref path | either on = IN |
| `dist_spk` | 42 | Speaker Distance (cm) | between the two speakers | SPKR (÷100) |
| `dist_ears` | 21.5 | Ear Distance (cm) | head width | HEAD (÷100) |
| `dist_listener` | 60 | Listener Distance (cm) | from the speakers' midpoint to the head | DIST (÷100) |
| `accuracy` | 1000 | not shown | sent to the DSP, undocumented (a filter length or a precision?) | carried, not used |
| user `room` | – | Default Room | A … E | ROOM |

The defaults are a desk: speakers 42 cm apart, the listener 60 cm away. They can also be given to M705C as one object:
`{"xtc": {…}, "room": "C"}`.

Not known: the algorithm inside its DSP (RACE-style or filter inversion; whether the headtracker steers the XTC). The
three distances are exactly the inputs of the Fahy geometry below, so it very likely uses that approach or a similar
one: an inference, not confirmed. Its fake backend only stores the values; no audio.

## 2. Colin Fahy's crosstalk_cancellation (Python, 2016)

Reads a stereo binaural WAV, resamples it to 44.1 kHz, applies XTC, writes a normalised WAV. Files only.

`python crosstalk_cancellation.py in.wav out.wav -s 0.8 -l 1.5 -e 0.215`

| Option | Default | Meaning |
|---|---|---|
| `-s` | 0.3048 m (12 in) | between the speakers |
| `-l` | 0.5588 m (22 in) | listener to the speakers' midpoint |
| `-e` | 0.215 m | ear to ear |
| `-v` | – | debug logging |

Needs numpy, scipy, audioread and its own `audio/io.py`.

### The algorithm: RACE fitted to the speakers and the listener

The base is Glasgal's Recursive Ambiophonic Crosstalk Elimination (RACE, 2007), which uses a fixed 60 … 100 µs delay and
2 … 3 dB of attenuation, set by ear. Fahy works both out from the geometry instead.

1. Geometry (S = half the speaker spacing, L = listener distance, r = head radius):

   ```text
   d1 = √(L² + (S − r)²)          a speaker to the near ear
   θ  = acos(S / √(L² + S²))
   Δd = r·(π − 2θ)                the extra path round the head to the far ear
   d2 = d1 + Δd
   azimuth = atan(S / L)          sets the head-shadow filter
   ```

2. Between the ears: delay = Δd / 343.2 m/s, as a fractional delay (linear interpolation); attenuation = d1 / d2
   (inverse distance); head shadow = a first-order shelving low pass driven by the azimuth (Zölzer, DAFX 2011), gain 1 at
   low frequencies and α at Nyquist.
3. Recursive cancellation, each channel: invert, delay, head-shadow, attenuate: the first cancel signal. Repeat on each
   new cancel signal until its peak is under −70 dB of the original's. Cancel signals alternate far ear, near ear; they
   are summed and added to the original left and right.

### Worked numbers (tests: `xtc::tests::worked_numbers`)

| Setup | Δd | Delay | Attenuation | Delay at 48 kHz |
|---|---|---|---|---|
| Python defaults (30.5 cm apart, 55.9 cm away) | 5.7 cm | 167 µs | −0.85 dB | 8.0 samples |
| Spatial Intercom defaults (42 cm, 60 cm, 21.5 cm head) | 7.2 cm | 211 µs | −0.98 dB | 10.1 samples |

Both delays are longer than RACE's 60 … 100 µs, and the attenuation much weaker than its 2 … 3 dB. Low frequencies drop
only about 0.9 dB a pass, so reaching −70 dB takes around 80 passes: a long cancelling tail and a strong bass boost
before the final normalisation.

### Its quirks (kept in `xtc.rs` so the output matches)

- `fractional_delay` pads round(i) zeros, then convolves with `[f, i − f]` (not `[f, 1 − f]`) and scales the peak back
  to where it was; the interpolation is not what the comment says, the normalisation hides it.
- `filtfilt` runs the head shadow forward and back: zero phase, but the shelf squared (scipy's odd padding of 6 samples,
  steady-state start).
- The copy that falls under −70 dB is dropped (the generator `return`s it).
- The output is normalised to peak + 0.00003, then truncated to 16 bits.

### Limits

- Files only: `filtfilt` needs the whole file and runs the filter twice; it cannot run live.
- A fixed listener on the centre line. The paper suggests headtracking as the fix (Spatial Intercom has headtrackers).
- Metres; Spatial Intercom's fields are centimetres.
- Results depend heavily on the room, especially reflections (hence ROOM). The author found it best with speakers about
  12 in (30 cm) apart.
- 2016 Python; ran here unchanged on numpy 1.26 / scipy 1.11 (calling its functions past `audio.load`).

## Live (M705C) against the file version

| | M705C (`ctc.rs`) | Python / `xtc::cancel_file` |
|---|---|---|
| Runs | live, sample by sample | a whole file |
| Recursion | a cross-coupled feedback loop, yL = L − A·H·LC·z^−D·yR (the series summed for ever) | ~80 copies, stopped at −70 dB |
| Head shadow | once, causal | twice (filtfilt), zero phase |
| Bass | LOW CUT in the cancelling path (default 200 Hz) | boosted, then the file normalised |
| Level | DEPTH × d1/d2, loop gain held under 0.95 | d1/d2 |
| Fractional delay | linear [1 − f, f] | the Python's [f, i − f], renormalised |
| Rate | the stream's | 44.1 kHz (the Python); the file's (`xtc.rs`) |

## Checked

`cargo test -p wbs-inserts` (xtc and ctc tests, golden files). The Rust command against the Python on a 0.5 s stereo
test (tone + noise, float 32 at 44.1 kHz, the Python's defaults): the same 22 456 frames, 0 LSB of difference.

## Comparison

| | Spatial Intercom XTC | Fahy script | M705C |
|---|---|---|---|
| Runs | live, per user, in its DSP engine | offline, file in, file out | live, an insert on any flow |
| Input | binaural decoder output and/or the stereo ref bus | a stereo binaural WAV | channel pairs 1/2, 3/4 … |
| Geometry | speaker, ear, listener distances (cm) | the same three (m) | the same three (m, or its cm) |
| Room | per user and per input, A … E, five rooms of simulation | – | ROOM A … E, the five rooms kept |
| Headtracking | in the decoder (whether XTC uses it: unknown) | none | none yet |
| Source | settings and control path only | complete | complete |

## References (from the paper)

- Glasgal, R. (2007). 360° localization via 4.x RACE processing. AES 123rd Convention.
- Choueiri, E. Y. (2008). Optimal crosstalk cancellation for binaural audio with two loudspeakers. Princeton (the BACCH approach).
- Cecchi, S., Primavera, A., Virgulti, M., Bettarelli, F., Li, J., Piazza, F. (2014). An efficient implementation of acoustic crosstalk cancellation for 3D audio rendering. IEEE ChinaSIP.
- Lee, K. S., Lee, S. P. (2010). A real-time audio system for adjusting the sweet spot to the listener's position. IEEE Trans. Consumer Electronics 56(2).
- Zölzer, U., Arfib, D. (eds.) (2011). DAFX: Digital Audio Effects, pp. 155-157. Wiley.

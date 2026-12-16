# FR-OS architecture

## Decision 001 • A native openDJ client

Use a local branch of openwave-studio/opendj at b55bc7db744ccd533a7cef9b8c9d5534cd45f127.
Keep the full desktop app buildable. Add a small Rust binary using the same
engine, registry and Slint window toolkit. See [evidence](docs/fros-research.md).

One process owns exactly one `AudioEngine`, one `ControlRegistry` and a
catalogue of track handles. The Windows launchers use one visible Slint
surface on a private 1280×800 X server. The host decodes LZ4 frames into
reused pixel buffers. Deck selection, file imports and MIDI arrive over
the input pipe. A scanner thread reads tags and optional legacy USB metadata.
The default two-row view and optional four-row view read the same engine
positions. Every visible row caches its waveform by track revision, time,
span and loop. Changing view does not stop transport. The Player view
restores the selected deck's large waveform and reference strip.
The dedicated Realtek output uses a per-session PulseAudio server and waveOut.
The separate tablet target has one four-channel landscape layout.

In Linux dual-display mode, two top-level windows run on a single
event loop. Their local state selects 1/3 or 2/4, a browser cursor and view.
Each reads the engine's published visual positions and loaded tracks. A layer
change only changes which handles that window reads and writes. Never start
two instances of the desktop app to implement two displays.

The key evidence is in `crates/engine/src/lib.rs` (start, load_track,
loaded_tracks, visual_positions), `visual.rs` (timestamped positions),
`crates/control/src/lib.rs` (atomic handles), `crates/tablet/src/main.rs`
(a second client of this API), and `crates/app/src/mini_player.rs`
(two Slint windows with distinct globals). The stock mini player hides the
main window. It does not implement independent performance surfaces.

Mixxx remains the fallback if openDJ's beta audio or hardware integration
fails validation. Its mature mixer and legacy USB readers are valuable.
BiteDJ's layer logic is useful prior art but its platform constraints and the
cost of replacing the Qt skin are significant. libdjinterop is a potential
read-only adapter for a later milestone.

## Boundaries in this build

- [main.rs](fros/src/main.rs) creates the engine with a large initialization
  stack. A 16 ms Slint timer polls state and delivers control changes.
  Time is sampled once per update for both windows. The engine thread
  drives actual playback. Secondary windows never own a second stream.
- [library.rs](fros/src/library.rs) performs discovery and tag reads on a
  worker with a bounded queue. The UI takes at most 64 rows per update.
  Search and sorting are still on the UI thread. Measure large catalogues
  and move expensive filtering to a worker before appliance deployment.
  The browser query and cursor are per side. The single unaddressed
  encoder targets the last active view. LOAD targets its channel.
  Session tags and played IDs are shared. A second worker handles cover
  lookup and openDJ analysis for visible tracks. The request queue holds
  24 jobs, the result queue holds four, and the client keeps at most 192
  thumbnail entries. Raw waveform pixels become Slint images on the UI
  thread. The engine's single preview stream has a side owner and is
  stopped on browser exit. The WSL development stereo fallback is guarded
  by polling all four channels. It cannot guarantee live output isolation.
- [display.rs](fros/src/display.rs) reads openDJ's controls, cues, position,
  song tags and analysis. [wave.rs](fros/src/wave.rs) draws peaks and RMS
  from the existing waveform pyramid. The main and reference strips align
  at the center of the screen and scale according to the local beat lengths.
  The default three-band view uses blue, amber and white. The scrolling
  strips mirror one rendered half. The overview averages seven neighboring
  bins for a steadier envelope without changing cue or seek coordinates.
  Each side selects its own pad tool. Pitch, jump size and loop state
  belong to the selected engine channel.
  A phase view compares fractional beat positions modulo one beat.
  The overview maps the entire recording. Zoom never changes transport.
- [controller.rs](fros/src/controller.rs) sends virtual events through the
  same upstream FLX10 mapping. Physical discovery is opt-in. Stems and
  LEDs in mapping tests are simulated. DSP remains in openDJ.
- Code in this client does no work inside the audio callback. A slow UI
  can delay commands and draws. An abort can still kill the process,
  including audio. Future recovery should move ownership to a supervised
  engine process with bounded control messages and snapshot resync.

The laptop preview uses ALSA through a process-specific PulseAudio
configuration. No change to the system default is needed. The setup page
can assign a window to an output at runtime. Physical USB touch device
association belongs to the Linux compositor. See [hardware](HARDWARE.md).

## Upstream maintenance

Keep changes to upstream code and manifests small. Review the lockfile
and [source research](docs/fros-research.md) after every update. Retest
deck numbering, load protection, layer events, stem ordering, marker time
units, actual output and the window gestures after changing revisions.

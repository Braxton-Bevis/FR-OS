# FR-OS milestones

The Windows demo now defaults to one display with two waveform rows,
an optional four-row view, a focused Player mode, 1–16 bar zoom,
NS6II or FLX10 MIDI, direct Realtek output, live folder and USB imports,
and legacy PDB metadata. The [tablet target](crates/tablet/README.md)
has a standalone four-channel layout. Next steps include signed iPad
deployment, controller timing measurements, physical FLX10 qualification
and evaluating OneLibrary-only exports.

The first deliverable is a working laptop prototype. Admission to live use depends on evidence in [PERFORMANCE.md](PERFORMANCE.md) and [HARDWARE.md](HARDWARE.md).

| Phase | Implemented or researched | Remaining acceptance work |
|---|---|---|
| 0 · Foundation | Pinned source review, license notes, build scripts, openDJ decision | Audit final redistribution bundle, model licenses and dependency sources |
| 1 · Shared engine | Four channels, twin Slint windows, live transport, WSLg launcher and generated test recordings | Verify native Linux device enumeration, reconnect and long-run stability. Test the UI failure boundary |
| 2 · Screens | Compact header, centered three-band and RGB waveforms, overview, cues, loops, semitone shift, adjustable beat jumps, protected seek and load, separate browsing, phase and reference modes, gain and tempo | Phrase and memory flags, persisted cue edits, full touch keyboard, display assignment persistence, independent calibration, third diagnostics monitor |
| 3 · Controller | FLX10 mapping, virtual MIDI and LED observation, opt-in discovery | Physical jog and scratch accuracy, LCD imagery, LED exercise, audio returns, booth and cue isolation. See [matrix](CONTROLLER_SUPPORT.md) |
| 4 · Library | Local scanning, 12-row browser, artwork and waveform previews, stereo audition, session tags and played marks, search, sorting, tempo and harmonic filters, [portable format design](LIBRARY_COMPATIBILITY.md) | Headphone isolation, large-library benchmarks, Linux mount events, safe eject and removal, multi-source identity, persistent playlists and history, XML and PDB/ANLZ. Verify OneLibrary only with authorized real exports |
| 5 · Stems | Engine file support and grouped controls, original mix default | Confirm stem readiness and correct part naming with fixtures. Qualify live, prepared and load-aware hybrid scheduling, solo, EQ, effects, disk limits and FRipper exchange |
| 6 · Appliance | No custom distribution or persistent OS changes | Compare minimal Debian stable and Ubuntu LTS on AMD hardware. Benchmark a compositor-only kiosk, boot splash, automatic login, hidden cursor, mapping, offline operation, recovery, backup, reversible updates and rollback. Measure power-to-ready against 15 seconds |
| 7 · Validation | Software tests and short instrumented runs | Four different long tracks, track changes, heavy browsing, effects, separation and removal tests over hours. Verify latency, sustained frame pacing, thermals, memory and zero-dropout target independently |

## Next engineering checkpoint

Keep the shared-engine design if it passes a native Linux audio soak. Compare software and GPU rendering at both 1280×800 outputs while collecting callback timing. Validate emergency recovery with an isolated audio process before promising uninterrupted UI restart. Prioritize that work and the FLX10 channel-pair test over custom OS packaging. Do not enable write-back to external libraries or alter FRipper.

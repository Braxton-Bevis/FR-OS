# DDJ-FLX10 on iPad

FR-OS bundles the [mapping](../res/controllers/Pioneer-DDJ-FLX10.opendj-mapping),
[device definition](../res/controllers/devices/Pioneer%20DDJ-FLX10.opendj-device)
and [script](../res/controllers/Pioneer-DDJ-FLX10-script.js). The target is
the rekordbox layout. The physical controller, its firmware and its USB audio
routes still need an iPad test.

## What to try

Open **INFO → CONTROLLER** on the waveform screen to check the MIDI
mapping. Check **MENU → Audio Output** separately for available channels.
With two tracks playing, engage SYNC on the second deck. Pause and resume
that deck, then jog, release and listen for the return to the beat.
Repeat with the master paused and resumed. Press the lit BEAT SYNC key
again and hold through release. Confirm the key and jog display stay off,
then change the other deck’s tempo to check independence. SHIFT + BEAT
SYNC still selects the master.

Compare the [instruction manual](https://pioneer-support.zendesk.com/hc/en-us/articles/16716272919193-How-to-use-your-DDJ-FLX10-controller-Instruction-Manual)
(pp. 15–20, 78–103), [control diagram](https://www.pioneerdj.com/-/media/pioneerdj/software-info/controller/ddj-flx10/ddj-flx10_hardwarediagram_rekordbox_e1.pdf#page=2)
and [MIDI message list](https://www.pioneerdj.com/-/media/pioneerdj/software-info/controller/ddj-flx10/ddj-flx10_midi_message_list_e1.pdf#page=1).
All MIDI byte values below are hexadecimal. The table describes software behavior.

| Control | FR-OS behavior and limits |
| --- | --- |
| CUE/LOOP CALL (D12–13) | Once the deck has settled, SHIFT + left saves the current position or active loop. Left and right call the previous and next memory points. SHIFT + right deletes the nearby point or current saved loop. Paused recall also moves the cue. Calling a saved loop prepares its bounds for reloop. Points live in the app's local cue store. No writes to the music or drive. |
| Loop and jog (D3, D14–16) | 4 BEAT starts a four-beat loop or exits. IN/OUT set points, then halve/double the loop. SHIFT + IN or OUT selects an edge to trim with the jog. SHIFT + platter uses CC 1F and 4 BEAT JUMP + platter uses CC 29. Calibrate the assumed 5,760 ticks per turn on hardware. |
| Transport (D7–8, D20–24) | SHIFT + SLIP toggles vinyl. SHIFT + SLIP REVERSE toggles continuous reverse. Normal slip reverse follows the held button. SHIFT + JUMP moves 16 beats. Hold JUMP to search. SHIFT + TEMPO RESET cycles 6, 10, 16 and 100 percent ranges with speed preserved within the new limits. Hold KEY SYNC for master tempo. |
| Pads (P1–14) | HOT CUE has two eight-pad banks. BEAT JUMP starts with paired 1, 2, 4 and 8 beat pads. PAGE scales the bank by 16 per deck. SAMPLER has two banks, with SAMPLER VOL (M20) adjusting all 16 slots. Press KEYBOARD again to use the stem pads, then pad 7 for the deck's stem effect. Stems require separated audio. |
| Mixer (M1–7) | SHIFT + channel CUE switches that channel's EQ knobs to Part ISO when stems are available. HI controls instruments, MID vocals and LOW drums. To test crossfader start, assign a loaded paused deck to B, put the fader fully left, hold SHIFT and move towards B, then return left before releasing SHIFT. Only visible decks started by this gesture can back-cue. THRU, bypass and Automix suppress this start. Reverse follows the software setting. |
| Browse and effects | Holding VIEW adds the selection to Automix as a local alternative to tagging. SHIFT + BROWSE zooms. Dedicated FX AUTO/TAP messages work independently of SHIFT event ordering. Beat FX and Sound Color FX use openDJ effects and routing. |

## Verification

Run these without hardware from the checkout.

```sh
node --test crates/controllers/tests/flx10.test.cjs
cargo test --locked -p opendj-controllers --test mappings ddj_flx10
cargo test --locked -p opendj-tablet cues::
cargo test --locked -p opendj-engine --no-default-features a_prepared_saved_loop
```

Ten Node checks passed with a simulated controller host. They exercise the
shipped mappings and script. The Rust tests cover MIDI dispatch into engine
controls, cue persistence and loop preparation. On a connected iPad first
check device discovery, output pairs and headphone isolation at low gain.
Repeat on both USB inputs, all four deck layers, then check LED state,
pickup, jog timing, disconnect/reconnect and recall after a cold launch.

## Remaining differences

- Jog time, tempo, position and key use MIDI. The separate HID waveform and cover image path is unavailable in this iPad build.
- Mix Point Link, Part Instant Doubles, FX Part Select across the effect buses, beat-sync rate cycling and the full set of alternate pad pages are incomplete. The stem pad effect is a separate function.
- External input selection, microphone and booth routing, sampler PFL, loading custom samples, DMX lighting, dual-host handoff and controller utility settings require separate work or hardware confirmation. Verify the eight-beat slip-reverse limit and actual sampler banks on the device.
- Shared controller files also serve other hosts. Memory control events require a host with a cue store. The Windows client and its USB behavior were outside this iPad test.

# DDJ-FLX10 on iPhone, iPad and Windows

FR-AZ follows the **rekordbox** button layout. The native apps share the
[mapping](../res/controllers/Pioneer-DDJ-FLX10.opendj-mapping),
[device definition](../res/controllers/devices/Pioneer%20DDJ-FLX10.opendj-device)
and [script](../res/controllers/Pioneer-DDJ-FLX10-script.js).
See the [control coverage matrix](flx10-coverage.md) for MIDI bytes,
differences from rekordbox, and features that still need hardware testing.

## First connection

1. Power the controller, connect it over USB and select the matching computer input on the mixer channels.
2. In **INFO → CONTROLLER**, confirm that the DDJ-FLX10 mapping appears. Check **MENU → Audio** separately. Start at low gain and check master and headphones independently. A successful MIDI connection only confirms the control path.
3. Select a source with playable tracks. Tap **VIEW** on either side to open the library. Turn **BROWSE** to select, then press it to open a folder or load the selected track onto that side's current deck. **BACK** changes focus. Tap **VIEW** again to return to the decks.
4. Try **SHIFT + VIEW** for related tracks, **SHIFT + BACK** for playlists and **SHIFT + BROWSE** to zoom. Holding VIEW adds the selection to the Automix queue.

## Try a set

| Control | What to check |
| --- | --- |
| Transport and sync | Start both tracks and engage BEAT SYNC on one. Pause and resume it, then jog and release. Check that it recovers the beat. Repeat with the master paused and resumed. Press the lit key again, hold and release. Check that the lamp stays off when the other deck changes tempo. SHIFT + BEAT SYNC selects the master. |
| Grid and tempo | SHIFT + QUANTIZE taps tempo. On an unlocked grid, SHIFT + the top of the platter adjusts beat spacing. SHIFT + the rim moves the grid. Hold 4 BEAT JUMP and turn the top for fast search. SHIFT + JUMP moves 16 beats. SHIFT + TEMPO RESET cycles 6, 10, 16 and 100 percent ranges. Hold KEY SYNC for master tempo. |
| Slip and cue | SHIFT + SLIP toggles vinyl. Hold SLIP REVERSE and release to resume at the elapsed position. At a known BPM, the roll ends automatically after eight beats measured at the starting tempo. SHIFT + SLIP REVERSE toggles sustained reverse. SHIFT + CUE returns to the track start without changing play state. |
| Loop | 4 BEAT/EXIT enters or exits a four-beat loop. IN and OUT set the boundaries, then halve or double an active loop. While looping, SHIFT + IN or OUT selects an edge to trim with the jog. Outside a loop, SHIFT + OUT re-engages the prepared loop. |
| Memory | SHIFT + CALL left saves a point or loop locally. CALL left and right recall memory points. Paused recall also moves the cue. SHIFT + CALL right deletes the nearby point or saved loop. SHIFT + 4 BEAT/EXIT arms the nearest saved memory loop and lights the shifted key. Play towards it to enter automatically. Press the combination again to disarm it. Reloading resets arming. |
| Pads | Try [Pad FX 2](#performance-pads) with SHIFT + PAD FX 1. Release SHIFT and check that the selected mode stays lit. Change pages, then switch between decks 1/3 and 2/4 to check each deck’s selection. |
| Mixer | SHIFT + channel CUE switches EQ to Part ISO with prepared stems. HI controls instruments, MID vocals and LOW drums. To test crossfader start, assign a paused deck to B, put the fader fully left, hold SHIFT and move towards B. Return left before releasing SHIFT to back-cue. THRU, bypass and Automix suppress this start. |
| Effects | Set FX CH SELECT to a playing channel. Select ECHO, set a beat division and turn the effect on. Sweep LEVEL/DEPTH from minimum to maximum and back. Try SHIFT + BEAT for AUTO or TAP, and SHIFT + ON/OFF to release. Repeat on MASTER. Select FILTER and sweep that channel's COLOR control through its midpoint. |

## Performance pads

From the deck view, hold **SHIFT** and press a mode button on the same side.
Let go of SHIFT. The second mode stays selected. Use **PAGE ◀ / ▶** without
SHIFT to change banks. Press the original mode button alone to return.

| Button | Main mode | With SHIFT |
| --- | --- | --- |
| HOT CUE | Set or play A–H or I–P. SHIFT + a pad deletes that cue. | **Keyboard** asks you to select a cue, then plays it at different pitches. An empty pad sets a cue at the playhead. Repeat SHIFT + HOT CUE to switch between Keyboard and the stem pads. |
| PAD FX 1 | **Pad FX 1** has banks A–H and I–P. | **Pad FX 2** has banks Q–X and Y–AF. |
| BEAT JUMP | Pads form backward and forward pairs. Start with 1, 2, 4 and 8 beats. PAGE reaches 1/16–1/2 or 16–128 beats. | **Beat Loop** starts a loop. Press the same pad again to exit. PAGE switches between short and long loops. |
| SAMPLER | The left side starts on slots 1–8 and the right on 9–16. Tap to play or restart. SHIFT + pad stops playback. SAMPLER VOL adjusts all 16 deck samples. | **Key Shift** changes the pitch of the playing track. |

**Pad FX.** Hold a hardware pad or its on-screen button. The active pad
lights white on the FLX10. If you hold the same effect on both, release
both to stop it. Up to three different pads can play together per deck.
Changing banks, switching modes or loading a track releases the effects.
FR-AZ supplies 32 fixed presets. Custom rekordbox pad assignments do not
transfer. Try these in order from the top left to the bottom right.

| Bank | Top row | Bottom row |
| --- | --- | --- |
| A–H | Echo, Reverb, Low Pass, High Pass | Flanger, Phaser, Crush, Full Echo |
| I–P | Sweep, Chorus, Filter Echo, Tape Echo | Drive, Hall, Multi Tap, Pan |
| Q–X | Roll, Gate, Echo Out, Brake | Noise, Spiral, Deep Gate, Full Reverb |
| Y–AF | Slip Roll, Reverse Roll, Reverse Echo, Helix | Robot, Pitch Echo, Spiral Up, Spiral Down |

**Range limits.** The shortest loop is 1/32 beat, so the first two
short-loop pads both use 1/32. The others double from 1/16 to 2 beats.
The long page doubles from 4 to 512 beats. Keyboard and Key Shift cover
two pages around the original key. The engine caps pitches at ±6 semitones,
so some edge pads share a pitch. The [rekordbox diagram, pages 3–4](https://cdn.rekordbox.com/files/20260508181021/DDJ-FLX10_HardwareDiagram_en.pdf#page=3)
shows the full hardware layout.

## Displays and verification

iPhone and iPad use MIDI for time, playhead, cue, tempo, key and sync indicators. Windows additionally bundles the [USB HID jog-screen mapping](../res/controllers/Pioneer-DDJ-FLX10-screens.opendj-mapping) for artwork and waveforms. Physical HID access, rendering and reconnect behavior need a Windows controller test.

Replay the mappings without opening hardware ports.

```sh
node --test crates/controllers/tests/flx10*.test.cjs
cargo test --locked -p opendj-controllers --test mappings ddj_flx10
cargo test --locked -p opendj-tablet cues::memory
cargo test --locked -p opendj-engine armed_memory_loop
```

Repeat the hardware checks on decks 1/3 and 2/4. Check fader pickup, jog feel, button lamps, audio routing, disconnect and reconnect. Record the host, firmware and app build with each result.

Compare against AlphaTheta’s [instruction manual](https://downloads.support.alphatheta.com/manuals/DDJ_FLX10_DRI1822D_manual.pdf), [rekordbox diagram](https://cdn.rekordbox.com/files/20260508181021/DDJ-FLX10_HardwareDiagram_en.pdf) and [MIDI message list](https://downloads.support.alphatheta.com/software_info/dj-controllers/DDJ-FLX10/DDJ-FLX10_MIDI_Message_List_E1.pdf).

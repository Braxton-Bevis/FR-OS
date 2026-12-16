# Numark NS6II on iPad

The tablet includes the [MIDI mapping](../res/controllers/Numark%20NS6II.opendj-mapping), the [device definition](../res/controllers/devices/Numark%20NS6II.opendj-device) and its [QuickJS script](../res/controllers/Numark-NS6II-scripts.js). The same four engine channels drive the touch UI and controller. A physical NS6II on iPadOS remains unverified.

## Connect and check

1. Connect the powered controller to the iPad with a USB data cable or powered hub. Choose the corresponding USB port on the NS6II and select **PC** for the software channels. The [Numark guide, pp. 6–7 and 15–16](https://www.numark.com/images/product_downloads/NS6II-UserGuide-v1.1.pdf#page=6) explains the source selectors, MIDI behavior and dual-computer routing.
2. On the waveform screen, open **INFO → CONTROLLER** and check for the NS6II. Check the audio route separately under **MENU → Audio & decks → Audio Output**. If iPadOS exposes four outputs, start with master on 1–2 and headphones on 3–4, as in the [Mixxx NS6II audio notes](https://manual.mixxx.org/2.6/en/hardware/controllers/numark_ns6ii). Start at low level. With a channel fader down and PFL on, the cue should be audible only in the headphones. Check split cue and the hardware cue mix.
3. Test all four layers, physical fader pickup, both Shift buttons, each pad mode, platter resolution, display updates and resets after switching USB sides. Recheck after disconnecting and reconnecting. Record the model, OS, firmware, actual port names and channel order.

## Mapping guide

The [NS6II User Guide, pp. 8–15](https://www.numark.com/images/product_downloads/NS6II-UserGuide-v1.1.pdf#page=8) and [Serato quickstart](https://support.serato.com/hc/en-us/articles/17935502952847-Numark-NS6II-Quickstart-Guide) inform the button behavior. MIDI addresses come from the repository’s Swiftb0y mapping. The controls below describe FR-OS build 10.

| Area | Actions |
| --- | --- |
| Transport | Deck selects 1/3 or 2/4. Play, Cue, Sync, Bleep and Scratch have Shift actions for cue stutter, return to start, unsync, keylock and elapsed/remaining. SYNC follows the actual deck state. Shift + jog searches. Slip + jog shifts an unlocked grid. Slide on the strip to seek, with or without Shift. A paused deck stays paused. |
| Tempo and mixer | Pitch uses 14-bit input and pickup arrows. Shift + bend changes range. Gain, three-band EQ, momentary touch kills, filter, channel level, A/thru/B assignment, crossfader and contour target the shared mixer. PFL selects one channel or several by holding buttons together. |
| Library | VIEW opens the track list or returns to the players. Turn BROWSE to highlight a row, or hold SHIFT while turning to move five rows at a time by default. BACK goes to folders. Turn to select a folder and press the encoder or AREA to enter it. LOAD targets the indicated deck. A playing deck must have its channel fader at zero unless the setting requires a pause. Successful loads return to Waveform. On SOURCE turn BROWSE to highlight USB 1, USB 2 or the local library. Press to select or use BACK to close. Grant access to a new music folder in Files. L. PREP adds to Automix. |
| Sort | Hold SHIFT and press VIEW for BPM, BACK for title, AREA for key, or L. PREP for artist. Repeat for descending order and again for the source order. The selected track stays highlighted, including duplicate entries. Tap SORT on the iPad for all five fields, including duration. Tap # to restore source order immediately. |
| Stems | Tap SLIP. FX1 toggles bass and drums, FX2 toggles instruments, FX3 toggles vocals, and TAP restores every part at its normal level. A group lights when its parts are prepared at the current position and switched on. Tap SLIP again to restore FX controls. The stem bank follows the selected layer. |
| Slip | Tap SHIFT + SLIP to toggle normal Slip. Hold this combination for at least 550 ms to toggle Quantize. |
| Cues | Successive presses select cues 1–8, cue with auto-loop, then 9–16. Shift + pad clears. Parameter changes loop length and Shift + Parameter steps the key. |
| Auto / Roll | Press AUTO once for beat loops and again for momentary rolls. Parameter changes the size range for that page. Shift + Parameter moves a loop by its length. |
| Loop | The top row saves or triggers four loops per bank, sharing cue slots 9–12 and 13–16. Ordinary cues in those slots are protected. Shift + a top pad clears its saved loop. See below for pads 5–8. The third LOOP page adjusts key. |
| Slicer | Moving and looping slices use the engine’s four- or eight-beat domain. Parameter adjusts repeat length, Shift + Parameter adjusts domain. Additional pages provide beat jumps and beat-grid controls. |
| Sampler | Eight built-in samples, fixed or velocity-sensitive. Shift + pad stops playback. Custom sample loading from Files is outside this mapping. |
| FX | In FX mode each bank has channel assignments, three slots and touch activation. Shift + an FX button steps through effects. Tap the tempo button to set tempo or hold it for automatic tempo. Shift + Beat changes control focus between three slots and slot 1. Encoder changes time division and its press requests one beat. Filter Roll varies roll size. Filter FX changes parameter 1 on enabled, assigned effects. |
| Displays | The script emits BPM, pitch, duration and time via SysEx, with short messages for keylock, pitch range, pickup, platter, meters and pad lights. Verify actual graphics, colors and timing on both jog displays. |

### Search during playback

Slide on the capacitive strip above the jog to move through a playing track. Stop moving at the desired point. The strip reports positions without a release message, so FR-OS treats about 100 ms without movement as release. Playback continues from the last position. Searching outside a loop exits it. The SYNC lamp follows the deck state. With SYNC enabled, allow a few beats for the follower to line up again after a search, jog or pause. Use **Shift + SYNC** to leave sync intentionally.

### Loop lengths and pad lights

On either of the first two **LOOP** pages, the bottom row works as follows.

| Pad | Tap | With Shift |
| --- | --- | --- |
| 5 | Loop in | Toggle reloop |
| 6 | Loop out | Retrigger from the stored loop start |
| 7 | 4 beats | 16 beats |
| 8 | 8 beats | 32 beats |

Tap the same length again to exit. The active length lights its pad green, including after releasing Shift. A saved loop on the top row lights blue when available and green when its start and end match the running loop. **Parameter** halves or doubles the loop on these pages. Hold **Shift** with Parameter to move it.

The default **AUTO** page runs from 1/16 to 8 beats. Pads 7 and 8 use the same four shortcuts as LOOP. After changing the AUTO range with Parameter, the shifted pads follow the adjusted lengths. Step the range back to 1/16 to restore the shortcuts. The separate **ROLL** page starts at 1/2 beat.

### FX and stems

With the stem bank off, FX1 toggles the first effect slot. **Sweep** is the default in that slot. Assign the FX bank to a channel, center its first knob and switch FX1 on. Turn left to gate quieter sounds or right to narrow the frequency band. The on-screen dial shows **Gate**, **Dry** at center or **Band**. To restore Sweep after changing effects, open **FX**, tap the slot name and choose **Sweep**. FR-OS remembers deck effect choices, including cleared slots, across launches.

The [top FX row](https://www.numark.com/images/product_large/NS6II_ortho_3000x1875_web.jpg) doubles as a stem bank in FR-OS. Use Wi-Fi the first time to download the model. Load a track, tap SLIP and wait for the parts to light up. Separation happens on the iPad. Both drum bands switch together with bass. The iPad’s **STATUS → STEMS** strip keeps bass and drums separately controllable and labels the hardware buttons. A partial group is unlit. Tap its button to restore all of its parts. **SOLO** followed by a part isolates it. **ALL** clears stem effects and restores all levels. The scrolling waveform and deck overview redraw as stem levels or mutes change, starting near the playhead. Allow time for the rest of the track to fill in. Returning to FX leaves the current mix in place. A new track load restores the full mix on that deck, even if it is the same song again.

FR-OS uses its own effects and ranges. Single FX focuses controls on slot 1 and leaves any active effects in other slots running. The hardware mixer handles analog sources, microphone, booth, headphone mix and USB handoff. The tablet does not provide Serato Flip, licensed expansion behavior or NS6II timecode calibration. The inherited split-cue inversion workaround and 1,000-tick jog estimate need firmware-specific testing. No physical compatibility or latency guarantee follows from message replay.

## Regression checks

Run from the repository root without opening controller ports.

```sh
node --test crates/controllers/tests/ns6ii.test.cjs
cargo test --locked -p opendj-tablet numark_ns6ii
cargo test --locked -p opendj-tablet navigation::tests
cargo test --locked -p opendj-tablet library::tests
```

The script tests check device address coverage, handler lookup and simulated MIDI with the bundled prelude. The Rust tests use the controller runtime, engine registry and a short synthesized track in memory. These tests exercise mapped strip positions, release timing, transport state, loop lengths and outgoing lamp messages. They cannot establish how a physical unit reports a finger lift, displays colors or routes audio.

Before performing, test both sides and all layers on the actual controller. Try a short swipe and a long drag on a synced deck, then seek on a paused deck and check Cue and Play. Verify the four loop lengths, the shifted lamps after release and the saved-loop bank. Check that SLIP switches FX1 between the routed effect and the bass/drums group. Recheck the controls after changing USB sides.

# Numark NS6II on iPad

The tablet includes the [MIDI mapping](../res/controllers/Numark%20NS6II.opendj-mapping), the [device definition](../res/controllers/devices/Numark%20NS6II.opendj-device) and its [QuickJS script](../res/controllers/Numark-NS6II-scripts.js). The same four engine channels drive the touch UI and controller. A physical NS6II on iPadOS remains unverified.

## Connect and check

1. Connect the powered controller to the iPad with a USB data cable or powered hub. Choose the corresponding USB port on the NS6II and select **PC** for the software channels. The [Numark guide, pp. 6–7 and 15–16](https://www.numark.com/images/product_downloads/NS6II-UserGuide-v1.1.pdf#page=6) explains the source selectors, MIDI behavior and dual-computer routing.
2. On the waveform screen, open **INFO → CONTROLLER** and check for the NS6II. Check the audio route separately under **MENU → Audio & decks → Audio Output**. If iPadOS exposes four outputs, start with master on 1–2 and headphones on 3–4, as in the [Mixxx NS6II audio notes](https://manual.mixxx.org/2.6/en/hardware/controllers/numark_ns6ii). Start at low level. With a channel fader down and PFL on, the cue should be audible only in the headphones. Check split cue and the hardware cue mix.
3. Test all four layers, physical fader pickup, both Shift buttons, each pad mode, platter resolution, display updates and resets after switching USB sides. Recheck after disconnecting and reconnecting. Record the model, OS, firmware, actual port names and channel order.

## Mapping guide

The [NS6II User Guide, pp. 8–15](https://www.numark.com/images/product_downloads/NS6II-UserGuide-v1.1.pdf#page=8) and [Serato quickstart](https://support.serato.com/hc/en-us/articles/17935502952847-Numark-NS6II-Quickstart-Guide) inform the button behavior. MIDI addresses come from the repository’s Swiftb0y mapping. The controls below describe FR-OS build 11.

| Area | Actions |
| --- | --- |
| Transport | Deck selects 1/3 or 2/4. Play, Cue, Sync, Bleep and Scratch have Shift actions for cue stutter, return to start, unsync, keylock and elapsed/remaining. SYNC follows the actual deck state. Shift + jog searches. Slip + jog shifts an unlocked grid. Slide on the strip to seek, with or without Shift. A paused deck stays paused. |
| Tempo and mixer | Pitch uses 14-bit input and pickup arrows. Shift + bend changes range. Gain, three-band EQ, momentary touch kills, filter, channel level, A/thru/B assignment, crossfader and contour target the shared mixer. PFL selects one channel or several by holding buttons together. |
| Library | VIEW opens the track list or returns to the players. Turn BROWSE to highlight a row, or hold SHIFT while turning to move five rows at a time by default. BACK goes to folders. Turn to select a folder and press the encoder or AREA to enter it. LOAD targets the indicated deck. A playing deck must have its channel fader at zero unless the setting requires a pause. Successful loads return to Waveform. On SOURCE turn BROWSE to highlight USB 1, USB 2 or the local library. Press to select or use BACK to close. Grant access to a new music folder in Files. L. PREP adds to Automix. |
| Sort | Hold SHIFT and press VIEW for BPM, BACK for title, AREA for key, or L. PREP for artist. Repeat for descending order and again for the source order. The selected track stays highlighted, including duplicate entries. Tap SORT on the iPad for all five fields, including duration. Tap # to restore source order immediately. |
| Stems | FX1 toggles bass and drums, FX2 toggles instruments, FX3 toggles vocals, and TAP restores every part at its normal level. A group lights when its parts are prepared at the current position and switched on. The stem bank follows the selected layer. |
| Slip | Tap SLIP / QUANTIZE for the waveform on this deck. Tap SHIFT + SLIP for Quantize. Hold the combination for 550 ms for Slip. |
| Cues | Successive presses select cues 1–8, cue with auto-loop, then 9–16. Shift + pad clears. Parameter changes loop length and Shift + Parameter steps the key. |
| Auto / Roll | Press AUTO once for beat loops and again for momentary rolls. Parameter changes the size range for that page. Shift + Parameter moves a loop by its length. |
| Loop | The top row saves or triggers four loops per bank, sharing cue slots 9–12 and 13–16. Ordinary cues in those slots are protected. Shift + a top pad clears its saved loop. See below for pads 5–8. The third LOOP page adjusts key. |
| Slicer | Moving and looping slices use the engine’s four- or eight-beat domain. Parameter adjusts repeat length, Shift + Parameter adjusts domain. Additional pages provide beat jumps and beat-grid controls. |
| Sampler | Eight built-in samples, fixed or velocity-sensitive. Shift + pad stops playback. Custom sample loading from Files is outside this mapping. |
| FX | The capacitive knobs operate the effects while the three buttons control stems. Select Touch FX or Touch All and assign the bank to a channel. Shift + an FX button steps through effects. Use the screen for tempo. Shift + TAP changes control focus between three slots and slot 1. Encoder changes time division and its press requests one beat. Filter Roll varies roll size. Filter FX changes parameter 1 on enabled, assigned effects. |
| Displays | The script emits BPM, pitch, duration and time via SysEx, with short messages for keylock, pitch range, pickup, platter, meters and pad lights. Verify actual graphics, colors and timing on both jog displays. |

### Waveform, Quantize and Slip

The original track waveform appears until the current section has usable stems. Then the scroll and overview switch to a four-part display using the [rekordbox palette](https://cdn.rekordbox.com/files/20260409151936/rekordbox7.214_manual_EN.pdf#page=209). Drums are blue, bass magenta, instruments red and vocals green. Muting a part removes it in this view. The display uses levels before effects. Library thumbnails stay on the original track.

Tap **SLIP / QUANTIZE** to switch this deck to the original waveform. Tap again for stems. When stems are ready, the MIX / STEM label on wider deck headers also switches views. The lamp shows the colored view. The other deck, current mutes, hot cues and playback position are unaffected. Loading another track restores automatic view selection.

Tap **SHIFT + SLIP** to snap cue and loop positions to the grid. Hold **SHIFT + SLIP** for 550 ms to toggle Slip. In Slip the original playback position continues during tricks such as a scratch or loop. When you finish, the track resumes where it would have been. **SLIP + jog** edits the unlocked beat grid without changing views.

### Search during playback

Slide on the capacitive strip above the jog to move through a playing track. Stop moving at the desired point. The strip reports positions without a release message, so FR-OS treats about 100 ms without movement as release. Playback continues from the last position. Searching outside a loop exits it. The SYNC lamp follows the deck state. With SYNC enabled, allow a few beats for the follower to line up again after a search, jog or pause. Tap a lit **SYNC** to turn it off. **Shift + SYNC** always turns it off. Switching off either member of a two-way pair releases both decks.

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

The starting FX rack is **Phaser**, **Reverb**, **Gate**. Phaser takes 16 beats for one cycle, or four bars of 4/4. Its initial depth is 35%. Assign a bank to the desired channel and select Touch FX or Touch All. Touch knob 1 over a percussion break and release on the downbeat to restore the previous state. Use knob 2 for space on the outgoing vocal. You can pick Sweep or another effect by tapping a slot name on the FX page. FR-OS saves custom selections and cleared slots. On upgrade, a saved Sweep or Echo in slot 1 and Echo in slot 2 are treated as previous defaults. Custom choices made after the upgrade take priority.

Enable **Settings → Waveform → Set timer → Show** to display the clock. It starts hidden. The **REMAIN** timer at the top measures the set. Tap the clock, choose a countdown length and press **START**, or select **STOPWATCH** to count up. Reset a paused timer before editing the duration. The separate time under each deck follows that song.

The [top FX row](https://www.numark.com/images/product_large/NS6II_ortho_3000x1875_web.jpg) controls stems directly in FR-OS. Use Wi-Fi the first time to download the model. Load a track and press a stem button or tap SLIP. If the track is unprepared the first press starts preparation. Wait for the lights, then press the part you want to change. **HQ 12s** means twelve seconds are ready ahead. Playing or seeking outside the prepared section can restore the original mix until the new section is ready. Wait for steady **HQ** for whole-track coverage. No delayed mutes are queued. Separation happens on the iPad. Both drum bands switch together with bass. The iPad’s **STATUS → STEMS** strip keeps bass and drums separately controllable and labels the hardware buttons. A partial group is unlit. Tap its button to restore all of its parts. **SOLO** followed by a part isolates it. **ALL** clears stem effects and restores all levels. The scrolling waveform and deck overview redraw as stem levels or mutes change, starting near the playhead. Allow time for the rest of the track to fill in. A new track load restores the full mix on that deck, even if it is the same song again.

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

Before performing, test both sides and all layers on the actual controller. Try a short swipe and a long drag on a synced deck, then seek on a paused deck and check Cue and Play. Verify the four loop lengths, the shifted lamps after release and the saved-loop bank. Hold a touch effect and toggle FX1 without releasing the knob. Check the effect cuts out on release if it started off. Verify each SLIP lamp follows the selected view and each deck retains its own choice. Recheck the controls after changing USB sides.

# Controller compatibility

The iPad uses native CoreMIDI with the bundled mappings. The manual-based
checks and remaining gaps are recorded separately for the
[DDJ-FLX10](docs/flx10-ipad.md) and [NS6II](docs/ns6ii-ipad.md).

Windows uses **FR-OS-FLX10.cmd** for short MIDI input and feedback.
The Windows host does not transport HID pictures or SysEx. The separate
**FR-OS-NS6II.cmd** opens Numark MIDI input only. The laptop session
received physical NS6II input and loaded a USB track. Its master audio
went to the Realtek route. Button coverage and timing still need testing.
The iPad target bundles mappings for both controllers.

**Physical FLX10 verification is outstanding.** The [upstream guide](https://opendj.app/docs/controllers/pioneer-ddj-flx10) and [mapping](res/controllers/Pioneer-DDJ-FLX10.opendj-mapping) designate this controller as beta. The following inventory covers openDJ commit `b55bc7db744ccd533a7cef9b8c9d5534cd45f127` and the FR-OS client. “Implemented but untested” means the mapping and engine control exist and physical tests are outstanding.

## Try the virtual controller

[Rig](fros/src/controller.rs) sends synthetic MIDI through the upstream mapping and JavaScript interpreter connected to the same control registry as audio. It does not emulate a USB audio device, mixer circuitry, jog mechanics or touch. Hardware discovery is disabled by default. The six actions take a zero-based target deck on channels `90` to `93`.

| Action | MIDI note in hex | Expected result |
|---|---|---|
| layer | 3C | Set the left 1/3 or right 2/4 layer without stopping either deck. The parameter identifies the destination. |
| play | 0B | Toggle playback on the addressed deck. |
| cue | 0C | Tap CUE with at least 85 ms between press and release to span audio callbacks. |
| drums | 0D | Toggle kick and hi-hat, parts 1 and 5. |
| vocal | 0E | Toggle vocals, part 4. |
| inst | 0F | Toggle bass and instruments, parts 2 and 3. |

The last three change mute controls. Isolated sound requires actual stems on that deck. LED messages from the stand-in are discarded after observation. Diagnostics show the latest press or monitored input as RX, and the first three bytes of the latest virtual output as SIM TX. Display updates can supersede button feedback. The automated check asserts a specific vocal LED message with a simulated ready state.

Run from the checkout in Ubuntu.

```bash
source fros/env.sh
cargo test --locked -p fr-os virtual_flx10
cargo test --locked -p opendj-controllers --test mappings ddj_flx10
cargo test --locked -p opendj-controllers --test hid ddj_flx10
```

The [mapping tests](crates/controllers/tests/mappings.rs#L2298-L2558) inject messages into real engine controls. The [HID fixture](crates/controllers/tests/hid.rs#L324-L414) supplies an artificial waveform and JPEG bytes to a fake device. Passing these tests validates software behavior only.

## Physical test inventory

| Function | Status | Evidence and outstanding test |
|---|---|---|
| Play and cue | Implemented but untested | Deck-local play and cue_default. Check press, hold, release and hot cue interaction. |
| Jog wheels, touch and scratching | Implemented but untested | [Touch and turn handlers](res/controllers/Pioneer-DDJ-FLX10-script.js#L844-L905) assume 5,760 ticks per turn. Measure touch latency, direction, release and drift. |
| Pitch bend and tempo sliders | Implemented but untested | Rim scales ticks, tempo combines MSB and LSB. Test both limits and pickup across layers. |
| Deck switching | Implemented but untested | [deckSelected](res/controllers/Pioneer-DDJ-FLX10-script.js#L541-L557) updates [Controller],deck3 or deck4. Check both sides concurrently. |
| Four-channel mixing, trim, EQ and channel faders | Implemented but untested | Mapped to software mixer controls. Check physical order 3, 1, 2, 4, gain range and channel isolation. |
| Crossfader | Implemented but untested | Check A, THRU, B routing and endpoints. |
| Headphone cue | Partially supported | Channel PFL, mix, level and MASTER CUE bindings exist. Isolated audio needs a separate monitor pair. |
| Master output | Requires further investigation | Confirm Linux device enumeration, channel order, hardware gain and software gain. |
| Booth output | Requires further investigation | Verify physical monitor feed and level. No independent USB booth pair in the manual. |
| Performance pads and hot cues | Partially supported | PAGE switches hot cues A–H/I–P and sampler banks. Check colours, held pads and shifted releases on hardware. |
| Beat jump and beat loop | Implemented but untested | Test jump, held search, IN/OUT, halve, double and reloop. |
| Slip, quantize, beat sync | Implemented but untested | Test reverse, release, grid alignment and SHIFT + SYNC leader selection. |
| Master tempo | Implemented but untested | Hold KEY SYNC for key lock. Verify long and short presses on the controller. |
| Beat FX | Partially supported | Software approximations, state exchange and channel/master routing. The [script](res/controllers/Pioneer-DDJ-FLX10-script.js#L514-L540) leaves MIC and SAMPLER unrouted. |
| Sound Color FX | Implemented but untested | Six software presets. Compare neutral position and sound through both physical and software inputs. |
| Stem controls | Partially supported | [ACTIVE PART logic](res/controllers/Pioneer-DDJ-FLX10-script.js#L609-L640) groups five internal parts into three buttons. FX PART SELECT is missing. |
| Browse encoder and load | Partially supported | One shared MoveVertical control, deck-specific LoadSelectedTrack on press. Validate focus when both browsers are open, including load protection. |
| LEDs and jog illumination | Implemented but untested | Verify pad colours, FX state, rings, channel meters and reset on exit. |
| Jog LCD displays | Partially supported | MIDI sends position, time, tempo and key. [Separate HID mapping](res/controllers/Pioneer-DDJ-FLX10-screens.opendj-mapping) needs hidraw access and waveform/cover providers. FR-OS has no verified physical image path. |
| Channel fader start | Implemented but untested | Verify SHIFT and fader pickup. Verify crossfader start at both endpoints and guard against interrupting a running deck. |
| CUE/LOOP MEMORY | Partially supported | iPad stores and recalls points and loops. Check call, overwrite, delete and persistence on the player. |
| MIX POINT, INPUT SELECT, mic and sampler | Partial or unsupported | See the FLX10 matrix for mixer hardware controls, sample loading and the remaining gaps. |

## Bench mode

On native Linux with the controller available to the user account, close other DJ applications and use `FROS_HARDWARE=1 bash fros/run.sh`. This enables openDJ automatic discovery for **all matched controllers**. Disconnect unrelated control surfaces for the test. The monitor reads real input. Physical LED traffic is generated by each device's own mapping when controls change, and SIM TX remains virtual. “FLX10 mapped” only reports a running MIDI mapping. It does not verify audio routing or a working LCD.

Use the [AlphaTheta support page](https://pioneer-support.zendesk.com/hc/en-us/articles/16716711647129-DDJ-FLX10-MIDI-compatible-software) and [MIDI message list](https://www.pioneerdj.com/-/media/pioneerdj/software-info/controller/ddj-flx10/ddj-flx10_midi_message_list_e1.pdf#page=1) to compare each captured control with the [device definition](res/controllers/devices/Pioneer%20DDJ-FLX10.opendj-device). Record firmware, USB port, Linux kernel, audio server, mapping revision, event bytes and observed sound or light before promoting any row to “Verified on physical hardware.” The [audio checklist](HARDWARE.md) covers output isolation.

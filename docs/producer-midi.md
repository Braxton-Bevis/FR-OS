# Producer Mode • keyboards and sampling

## First session

1. Connect the Launchkey by USB and turn **Producer Mode** on in Settings. The app selects the first available Launchkey performance input. Tap **Next input** to cycle through other keyboards or MIDI sources. A generic keyboard requires an explicit selection.
2. Select **Piano** and play. The keys play the selected sound, with note velocity, a two-semitone pitch bend in either direction and sustain on CC64. The pedal engages at 64 and releases below it.
3. Set the Launchkey pads to **Drum** and use the bank beginning at MIDI note 36 on channel 10. You can play these one-shots while the keys still play the piano. The app treats note numbers 36 through 51 as pads 1 through 16. Novation's [MK4 pad diagram](https://userguides.novationmusic.com/hc/article_attachments/41118569982994) places pads 1–4 and 9–12 along the bottom, with 5–8 and 13–16 on top.
4. Pick a length, grid and empty loop. Arm it and wait through the full four-beat countdown. For an even keyboard attack, choose **Setup → Playing → Fixed · 100**. See [Live loops](producer-looper.md) for overdubs, quantization and stopping.
5. In **Sampler**, choose a playing local deck. Tap **Quick rec** for the first free pad or **Pick pad** and strike the target pad. In Manual, strike it again to finish. **Quantize rec** and **Quantize play** are independent. For a pitched sample use **Sounds → Sample → Dry D1**. See [the recording guide](producer-mode.md#record-a-live-pad) for signal routing and limits.

## Launchkey modes

Leave the keyboard in standalone MIDI mode. FR-AZ listens to the primary performance port. It sends no configuration, LED, SysEx or DAW commands to the keyboard. Existing DJ mappings continue to handle their own devices. Channel 16 control buttons, transport, DAW integration, aftertouch and external clock are outside this first mapping.

| Model | Drum pads | Knobs and faders |
| --- | --- | --- |
| Launchkey Mini MK3 | Shift + Drum, second pad from the **top** left | Shift + the top-right Custom pad for knobs. Use touch for loop transport if the pads send notes only. |
| Launchkey MK3 25, 37, 49, 61, 88 | Shift + Drum, second pad from the **bottom** left | Choose a Custom pot bank. The larger fader models can also use a Custom fader and button bank. |
| Launchkey Mini 25/37 MK4 and Launchkey MK4 | Shift + Drum on the bottom row | Shift + one of the four top-right Custom pads, encoder page 1. On fader models choose a Custom fader bank too. |

These selections follow Novation's [Mini MK3 guide, pp. 18 and 29](https://downloads.novationmusic.com/novation/launchkey-mk3/launchkey-mini-mk3), [MK3 guide, pp. 18 and 28](https://fael-downloads-prod.focusrite.com/customer/prod/downloads/Launchkey%20MK3%20User%20Guide%20v6%20-%20EN.pdf), [Mini MK4 controls](https://userguides.novationmusic.com/hc/en-gb/articles/27441214482706-Control-areas-of-the-Launchkey-Mini-37-MK4) and [full-size MK4 controls](https://userguides.novationmusic.com/hc/en-gb/articles/27613113138706-Control-areas-of-the-Launchkey-61-MK4). Novation describes the USB interfaces, channel 16 buttons and velocity-zero note releases in its [MK3 programmer's guide, pp. 4–5](https://fael-downloads-prod.focusrite.com/customer/prod/downloads/launchkey_mk3_programmer_s_reference_guide_v1_en.pdf) and [MK4 programmer's guide, pp. 5–7](https://fael-downloads-prod.focusrite.com/customer/prod/downloads/launchkey_mk4_programmer_s_reference_guide-pdf-en_0.pdf).

## MIDI controls

Use **channel 1** with absolute 7-bit controls (0–127). The Launchkey columns match the example CC numbers pictured in Novation Components for [MK3 knobs](https://support.novationmusic.com/hc/article_attachments/4416580364306), [MK3 faders](https://support.novationmusic.com/hc/article_attachments/4416588129170), [MK4 encoders](https://support.novationmusic.com/hc/article_attachments/39433756933266) and [MK4 faders](https://support.novationmusic.com/hc/article_attachments/20993817970578). Custom banks can differ. The assignments to sounds and loops below are FR-AZ choices.

The initial **FX knobs** bank maps CC21–28 to Pitch, Mod, Tone, Release, Reverb, Delay, Live and Master in that order. Pitch bend and CC1 modulation also work directly. Reverb and dotted-eighth delay apply to the keyboard sounds. Choose **Mix knobs** for the table below. Fader assignments remain the same across banks. **Setup → MIDI Learn** stores mappings separately for each input and bank. **Reset bank** only resets the selected bank.

| Producer control | Knob CC | Launchkey fader CC | Alternative CC |
| --- | --- | --- | --- |
| Loop 1–4 levels | 21–24 | 71–74 | 41–44 |
| Live level | 25 | 75 | 45 |
| Tone | 26 | 76 | 46 |
| Release | 27 | 77 | 47 |
| Producer master | 28 | 79 | 48 |
| Recording grid | — | 78 | 88 |
| Record or overdub slots 1–4 | — | Buttons 11–14 | 80–83 |
| Stop or restart slots 1–4 | — | Buttons 15–18 | 84–87 |

- Set loop buttons to momentary, sending 127 on press and 0 on release. Clear stays on screen. On a Launchkey, reserve CC11–18 for these buttons. An expression pedal configured for CC11 could also fire a loop at full travel.
- The grid goes from Off to 1/4, 1/8, 1/16, 1/32 and eighth-note triplets at values 0, 22, 43, 64, 86 and 107.
- Levels use soft pickup to avoid sudden jumps. Move in the direction shown until the hardware reaches the on-screen value.
- To remap a knob or fader, open **Setup**, tap the desired **MIDI Learn** target, then move the control. Tap the target again to cancel. The first movement assigns it without changing the sound. The app remembers the channel and CC per input name. A learned assignment replaces that target's standard controls. Bank select, pedal controls, loop buttons, channel mode messages and channel 16 are reserved. Use absolute 7-bit CC for Learn. Relative encoders, NRPN and 14-bit CC are unsupported.
- To program a different bank, see Novation's [Mini MK3 Components guide](https://support.novationmusic.com/hc/en-gb/articles/360009345719-Launchkey-Mini-MK3-Components-Guide), [MK3 Components guide](https://support.novationmusic.com/hc/en-gb/articles/360014619639-Launchkey-MK3-Components-Guide) or [MK4 Components guide](https://support.novationmusic.com/hc/en-gb/articles/20229018847506-Launchkey-MK4-Components-Guide).

## Hardware checks before release

The automated tests exercise MIDI messages and source audio. Physical compatibility still needs bench testing. Repeat on a Mini, a compact full-key model and a fader model from each generation where available.

1. Connect the keyboard and DJ controller together with Producer Mode off. Verify normal playback, cue lights and browsing. Enable Producer Mode and confirm just one keyboard input plays, even with both Novation USB ports available.
2. Play a sustained chord, bend and release. Strike all 16 pads at soft and loud velocities while holding the keyboard's note 36. Releasing a pad should leave the keyboard note sounding.
3. Check each level, including pickup after changing it on screen. Learn a custom control, reconnect the keyboard and restart the app. Verify only the intended target changes.
4. Arm each loop by button. Confirm one action per press and no repeated action on release. Try every grid position. Unplug with notes, pedal and bend held during loop playback. Confirm notes release, the loops continue and the DJ decks stay audible.
5. Capture a pitched phrase and a pad, listen across the cuts, then test a too-short ending and a protected deck. Failed grabs should leave the old sample in place.

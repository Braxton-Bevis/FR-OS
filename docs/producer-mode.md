# Producer Mode for FR-AZ 1.1

Choose **Menu → Producer → On → Done**. The lower panel remembers the last page. Switch between **Sounds**, **Sampler**, **Loops** and **Talkbox** as you play. Both DJ decks stay visible. Completed loops keep playing across pages. **Panic** stops Producer notes, pads and the click. The talkbox output starts muted.

The piano starts hidden. To play by touch, choose **Setup → Playing → On-screen piano → Show**. It appears in Sounds, Loops and Talkbox. The Sampler page reserves that space for 16 pads. Turn Producer Mode off to restore the normal deck layout. Quitting the app clears takes and captured pads. Imported sounds remain on this device.

![Performance workspace with two generated tracks](screenshots/ipad/producer/producer.png)

## Play the keyboard

Connect a Launchkey and select **Sounds**. Start with Piano, Synth or Kit. Open **Library** to choose among 96 factory patches in 12 families. Use the arrows beside Library to step through sounds. **FX knobs** controls pitch, modulation, tone, release, reverb, delay, live level and master. Drag vertically or double-tap to reset a dial. Switch to **Mix knobs** for loop levels. Each bank keeps its own MIDI assignments. The effects target pitched instruments and leave the sampled pads and dedicated talkbox carrier dry.

Under **Setup → Playing → Key velocity**, choose **Fixed · 100** for an even attack from soft and hard key presses. This applies to new MIDI and touch notes, including notes you record in a loop. It leaves existing takes, note releases and pad dynamics alone. Choose **Dynamic** to play with your own touch. The app remembers the setting.

**Key Free** plays chromatically. Tap to follow the left deck, lock its current key, follow the right deck, lock its key, then return to Free. Unknown keys skip the lock step. Held notes stay in their original key. New notes outside the selected major or natural minor scale move to the adjacent lower scale degree.

Choose **Library → Import** to copy a single note into **My sounds**. Audio files can be up to 10 seconds and 16 MB. Record a clean C4 for accurate tuning. On iOS a melodic SF2 or DLS file up to 64 MB can supply one C4 note from bank 0, program 0. The app transposes this note across the keyboard. It does not load the whole bank or its velocity layers. **Remove** only deletes the app copy. **Sounds → Sample → Dry D1** or **Dry D2** uses 1, 2 or 4 beats of the original file at its cursor for the current pitched sample.

## Record a live pad

![Sampler in record mode with generated data](screenshots/ipad/producer/sampler.png)

1. Play a local track. Prepare stems and mute parts or adjust the channel filter if desired. Choose **Sampler** and select the deck. The recording includes the stereo stem mix, playback speed, EQ, filter and channel inserts. It excludes channel faders, the crossfader, master effects, other decks, metronome and Producer playback.
2. Tap the length to select **Manual**, 1, 2, 4, 8 or 16 beats. Enable **Quantize rec** to wait for the next deck beat. With Manual and record quantization off, the pad starts and stops immediately without requiring BPM.
3. Tap **Quick rec → 1** to record straight to the first free pad. The number changes as you fill the bank. To choose a pad or replace an existing sample, tap **Pick pad** and strike a screen or MIDI drum pad. Fixed lengths finish automatically. Tap **Finish** or the recording pad to end a manual take. **Cancel** or leaving Sampler discards the open take. Changing tracks or loading protected material aborts capture.
4. A purple stripe marks every recorded sample. Dark pads play the factory kit. Green indicates playback and amber **Q** means queued. **Quantize play** independently schedules a pad for the next beat of the selected playing deck, falling back to the Producer clock. At **Full**, quick recording stops until you choose a pad to replace with **Pick pad**.
5. A manual recording holds up to 24 seconds or 1,152,000 stereo frames, whichever comes first. At 96 kHz that is 12 seconds. Shorten a fixed take if the requested length exceeds the buffer.

This workflow draws on [Ableton post-effects routing](https://www.ableton.com/en/manual/routing-and-i-o/), [clip launch quantization](https://www.ableton.com/en/manual/launching-clips/) and [Roland SP-404MKII sample timing](https://static.roland.com/manuals/sp-404mk2_reference_v4/en-US/7906701978472587.html).

## Layer loops

Open **Loops**. With Sync on, the clock follows the sync leader or first playing deck with tempo. The internal tempo takes over when neither is available. The + and − buttons select internal tempo.

Choose four bars and Grid 1/16. Tap **Record**. Watch the slot count down **4, 3, 2, 1** and start playing on the following beat. A fresh count also precedes each overdub. While synced, the count starts on the next whole beat, even halfway through the deck's bar. The loop repeats automatically. Drag its **VOL** dial up or down, or double-tap to reset it to 76%.

Open **Setup → Timing** to select **Off**, **Headphones** or **Master** for the metronome. For a private click, assign a separate headphone output under **Menu → Audio**. Without it, the headphone click stays silent. Use the click button in Loops to toggle the selected output. Selecting **Master** makes the click audible to the room. **Timing** also lets you quantize recorded notes only or both live and recorded notes. Pad recording and playback have their own controls.

See the [Launchkey MK2, MK3 and MK4 setup chart](producer-midi.md) for sizes, pad modes, knobs, faders and MIDI Learn. The [loop performance guide](producer-looper.md) covers timing, recording limits, handy control assignments and undo.

## Powered talkbox

1. Start with the talkbox and interface output levels low. Use the power supply specified for the unit. For an MXR M222, follow the [manufacturer's connection guide](https://www.jimdunlop.com/content/manuals/M222.pdf).
2. Connect a compatible multichannel audio interface. Assign **Master** and optional **Headphones** in Audio. Reserve a spare pair. On a four-output interface, using outputs 3–4 for the carrier requires freeing them from headphone duty. Changing the output graph can interrupt playback, so set it up before performing.
3. From **Talkbox → Output**, choose a free pair. Each output in the selected pair carries the same mono synth. Connect one output at a level suitable for the instrument input, using attenuation or a reamp box if the interface requires it. No amplified speaker output belongs on this input. **Hear on master** auditions the raw synth in your DJ mix. Keep the physical talkbox disconnected from master.
4. With **Keys** selected, play one low note and raise the level gradually. Position the tube by your vocal mic and shape the sound with your mouth. The mic goes to the external vocal channel. The app does not record the microphone. A loop recalls carrier notes and still needs live mouth shaping.
5. Choose **D1 Vox** or **D1 Mids** to drive the synth with a playing stem. The first use may need model downloads and analysis. The detector listens to the isolated part before the stem mute. A missing or unfinished region releases the carrier. **Keys** stops following. **Mute** silences the carrier output. The dedicated send starts muted and disarms on audio device changes or leaving Producer Mode.

This experimental path uses a [YIN-style pitch estimator](https://pubmed.ncbi.nlm.nih.gov/12002874/) and produces internal MIDI note and velocity events for a monophonic synth. Expect better tracking on a single dry vocal than a chord, harmony, fast slide or heavily processed mix. It does not transcribe chords, recreate lyrics, or send MIDI to external synths. Short attacks can be missed. Pad hits and percussion bypass the key scale.

## Stems and performance display

**Menu → Stems** defaults to **Fast** (Spleeter) on iOS and Windows, including on upgrades from the earlier HQ-only versions. Approve the model download on first use. A stem request from a controller, the screen or Talkbox uses the same setting. Choose **HQ** for the alternative separation engine. Reload the track after changing the method. Already loaded decks keep their current audio and settings.

**Menu → Waveform** includes the 3-Band AZ palette, playhead position, startup zoom and four-deck overview or stack. On iPad the overview shows four seekable addresses and two scrolling tracks. Tap a title to switch layers. Phone uses the stacked layout. The [XDJ-AZ manual](https://downloads.support.alphatheta.com/manuals/all-in-one-dj-systems/XDJ-AZ/html/en/000COV_en/Part_names/Part_names.htm) informed the display. FR-AZ retains touch transport and stem controls.

![Four-deck development layout with generated test data](screenshots/ipad/producer/four-deck.png)

## Device checkout before distribution

- On an M5 iPad and a Windows laptop, start with a local track. Test Fast from a clean install and from an upgrade with a prior HQ cache. Request stems from the deck and Talkbox. Switch to HQ, reload the same track, then repeat with Fast. Verify the deck never silently changes method.
- Arm on each beat and between beats. Monitor four headphone clicks before recording begins. Record the master separately to check for click leakage. Disconnect and restore the interface, then repeat after switching Producer Mode off and on.
- With Producer Mode off, test FLX10 and NS6II playback, deck switching, SYNC, cue, browser and normal audio routing. Repeat with a Launchkey connected. Verify unplugging it clears held keys.
- With both keyboard generations, verify pedal, bends, pad order, level pickup, triplet and straight grids, two synchronized takes and a deck seek. Confirm re-entry restores only completed loops.
- Test the spare pair with the talkbox disconnected and levels down first. Confirm no master music or cue signal is present. Verify disarming on disconnect. Then try the powered unit and compare a solo vocal to a dense instrumental passage.

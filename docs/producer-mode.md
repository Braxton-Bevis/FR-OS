# Producer Mode for FR-AZ

This opt-in workspace moves the two active decks to the top of the screen. Both transports, waveforms and scrubbing remain available. **Menu → Producer → On → Done** enters the workspace. The choice persists. Tap **Studio** or **Setup** to return to the controls. On a short display, switch between **Loops** and **Keys** to give the keyboard room.

![Producer Mode with generated tracks](screenshots/ipad/producer/producer.png)

## First eight bars

1. Load a local track with a beat grid. Press Play. With **Sync** enabled, **Synced** indicates deck time. The clock follows the current sync leader or the first playing deck with a tempo. With neither, it runs at the displayed internal tempo. **−** and **+** switch to the internal clock. **Click** is audible on the master, so turn it off before going live.
2. Play a **Piano** chord or use **Synth**. **Key Free** is chromatic. Tap to follow the left deck, lock its current key, follow the right deck, lock that key, then return to Free. An unknown key shows a dash and skips the lock step. The app keeps a held note at its original pitch through key or instrument changes. New notes outside the detected major or natural minor scale move to the adjacent lower scale degree. The source track and completed loops keep their pitches.
3. Set **4 bars**, **Grid 1/16** and arm **Record** on the first slot. Play four bars. Playback starts automatically. Select **Pads**, then record a second four-bar layer. Raise or lower the two loop faders independently. The selected sound, touch keys, 16 pads, pitch bend and sustain accept MIDI input.
4. **Grid** cycles through Off, quarter, eighth, sixteenth, thirty-second and triplet eighth notes. **Setup → MIDI Learn → Grid** assigns that choice to a dial. In **Record only** the keys play immediately and the recorded attacks snap to the closest grid line. **Live + record** deliberately delays attacks until the next subdivision and gives short taps a brief gate. Choose Off for unquantized notes. Bar launches stay synchronized.
5. **Sample → Grab D1** copies a short, decoded passage at the deck cursor for pitched playback. In **Pads**, tap a destination before grabbing. Replacing a sound changes what an existing loop plays. Samples and takes are session-only. **Panic** clears held notes, pending attacks and active takes, and stops loops. Completed takes can be restarted.

See the [Launchkey MK3 and MK4 setup chart](producer-midi.md) for sizes, pad modes, knobs, faders and MIDI Learn. The [loop performance guide](producer-looper.md) covers timing, recording limits, handy control assignments and undo.

## Powered talkbox

1. Start with the talkbox and interface output levels low. Use the power supply specified for the unit. For an MXR M222, follow the [manufacturer's connection guide](https://www.jimdunlop.com/content/manuals/M222.pdf).
2. Connect a compatible multichannel audio interface. Assign **Master** and optional **Headphones** in Audio. Reserve a spare pair. On a four-output interface, using outputs 3–4 for the carrier requires freeing them from headphone duty. Changing the output graph can interrupt playback, so set it up before performing.
3. From **Talkbox → Output**, choose a free pair. Each output in the selected pair carries the same mono synth. Connect one output at a level suitable for the instrument input, using attenuation or a reamp box if the interface requires it. No amplified speaker output belongs on this input. **Hear on master** auditions the raw synth in your DJ mix. Keep the physical talkbox disconnected from master.
4. With **Keys** selected, play one low note and raise the level gradually. Position the tube by your vocal mic and shape the sound with your mouth. The mic goes to the external vocal channel. The app does not record the microphone. A loop recalls carrier notes and still needs live mouth shaping.
5. Choose **D1 Vox** or **D1 Mids** to drive the synth with a playing stem. The first use may need model downloads and analysis. The detector listens to the isolated part before the stem mute. A missing or unfinished region releases the carrier. **Keys** stops following. **Mute** silences the carrier output. The dedicated send starts muted and disarms on audio device changes or leaving Producer Mode.

This experimental path uses a [YIN-style pitch estimator](https://pubmed.ncbi.nlm.nih.gov/12002874/) and produces internal MIDI note and velocity events for a monophonic synth. Expect better tracking on a single dry vocal than a chord, harmony, fast slide or heavily processed mix. It does not transcribe chords, recreate lyrics, or send MIDI to external synths. Short attacks can be missed. Pad hits and percussion bypass the key scale.

## Stems and performance display

**Menu → Stems** shows each visible deck's preparation state. A model download, file check, queue wait, and section preparation have different labels. **CPU** under Drums & Bass is a fallback if GPU analysis has trouble. The vocal pass still uses Metal. Reload a track after changing quality, readiness or backend. Check both a fresh analysis and a cached result. Capture the stage and whether playback continued if the screen flashes.

**Menu → Waveform** includes the 3-Band AZ palette, playhead position, startup zoom and four-deck overview or stack. On iPad the overview shows four seekable addresses and two scrolling tracks. Tap a title to switch layers. Phone uses the stacked layout. The [XDJ-AZ manual](https://downloads.support.alphatheta.com/manuals/all-in-one-dj-systems/XDJ-AZ/html/en/000COV_en/Part_names/Part_names.htm) informed the display. FR-AZ retains touch transport and stem controls.

![Four-deck development layout with generated test data](screenshots/ipad/producer/four-deck.png)

## Device checkout before distribution

- First test the reported M5 case with a track from On My iPad. Start with the same settings, then try CPU and compare. Record the stage, audio continuity and whether the decks reload. Check for a system termination or GPU error in device logs.
- With Producer Mode off, test FLX10 and NS6II playback, deck switching, SYNC, cue, browser and normal audio routing. Repeat with a Launchkey connected. Verify unplugging it clears held keys.
- With both keyboard generations, verify pedal, bends, pad order, level pickup, triplet and straight grids, two synchronized takes and a deck seek. Confirm re-entry restores only completed loops.
- Test the spare pair with the talkbox disconnected and levels down first. Confirm no master music or cue signal is present. Verify disarming on disconnect. Then try the powered unit and compare a solo vocal to a dense instrumental passage.

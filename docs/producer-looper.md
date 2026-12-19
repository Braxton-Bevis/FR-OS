# Performing with Producer Mode loops

Each of the four loop slots records a performance on the built-in instruments. A slot remembers which instrument played each key, its velocity and release, one-shot pad hits, sustain and pitch bend. You can play piano over a drum loop, then switch to a synth without changing the piano part.

**Loops last for this app session.** They contain events. Replacing a pad sample changes what that pad plays on the next repeat. A talkbox performance replays the carrier notes and still needs the tube and your mouth to shape the sound. These slots do not capture a microphone, external synth audio or your DJ master.

## Build a groove

1. Open **Loops**. Choose **Sync** to follow a playing deck or use **−** and **+** to set your own tempo. With no leader the internal tempo takes over.
2. Pick **1 bar** and a **1/16** grid. Tap **Record** in an empty slot. Watch **In 4 → 3 → 2 → 1** and start on the next beat, when the slot turns red. Play a kick on each beat and a clap on beats two and four. After four recorded beats the slot repeats automatically.
3. Choose **4 bars** and set the grid to **Off**. Arm a second slot, wait through its count and play a chord progression. The first slot repeats four times while you play. Drag each loop's volume dial up or down to balance the two parts. Double-tap a dial to restore its starting level of 76.
4. To layer another part, tap **Overdub +** on a playing slot. After its own four-beat count, the overdub runs for one loop. The existing parts keep playing. **Undo** removes the last pass.

## Hear the count in headphones

The visual countdown always runs. The metronome starts **Off**. Assign a separate headphone pair in **Audio**, then choose **Setup → Timing → Headphones**. The click follows the headphone level and cue mix. If the headphone route disappears, the click stays off the main output. **Master** deliberately sends the click to the audience.

Tap the click button in **Loops** to turn the selected destination on or off. When the initial headphone destination is unavailable, **Set click** opens Timing. If you only have a stereo output, leave the click off for a silent countdown or choose **Master** to hear it through that output.

## Set key response

In **Setup → Playing → Key velocity**, select **Fixed · 100** to give soft and hard key presses the same MIDI velocity. New keyboard notes play and record at 100 until you select **Dynamic**. Previous takes keep their velocities. Sampler pads keep their touch response.

## Timing and controls

| Action | What happens |
| --- | --- |
| Arm a slot | The first free take counts immediately. With a deck or loop playing, the count starts on the next whole beat. Every take gets four full beats before recording. Tap again to cancel. |
| Choose a length | The next empty slot uses 1, 2, 4 or 8 bars in 4/4. Existing slots keep their lengths. |
| Change recording grid | Each pass uses the setting in effect when recording begins. Choices are Off, 1/4, 1/8, 1/16, 1/32 and eighth-note triplets. |
| Finish early | Tap the record control during capture. Recording ends on the next bar of that take. The loop keeps its original length. |
| Arm another slot during capture | The new slot counts four beats. The previous take continues until its own end or the new recording starts, whichever comes first. Only one slot records at a time. |
| Stop or relaunch | The change takes effect on the next bar. A stopped loop restarts from the beginning. Tap the same control again before the change to cancel it. |
| Undo | This cancels a pending action first, then discards an active pass or removes the most recent completed pass. Each press makes one change. |
| Clear | Erases that slot immediately. This is permanent. |
| Panic or exit Producer Mode | Stops the loops and discards unfinished passes. Completed loops remain available to restart during the session. |

Choose **Setup → Timing** to adjust **Key timing** and **Note grid**. **Record only** plays live notes immediately. **Live + record** holds new keys until the next grid line. A quick tap still plays briefly. Repeated strikes on the same key before that line become one note. The Sampler has separate switches for recording and playback timing.

With a grid selected, playback moves attacks to the nearest division and carries their releases with them, bounded by the phrase. A hit just before the end can land on the first beat of the repeat. Pedal and wheel movements keep their timing. Holding a chord into the first downbeat includes it in the take. Pad hits that sound during the count stay out of the loop.

With deck follow on, the first loop starts against the deck's beat grid. A running loop follows tempo and gently corrects its beat timing. Jumping to a cue or rolling a short deck loop keeps the recording moving forward. To realign bar one after a large jump, stop all slots and relaunch on the desired downbeat.

Each slot holds up to eight passes including the first recording. Undo a pass to make room for another. Each pass can hold 4,096 events including releases and controller movements. A silent pass takes no space. If a pass exceeds capacity, the engine discards that pass to avoid missing key releases and preserves earlier passes.

## Design references

Apple describes quantized starts and playback after a fixed-length recording in [Record to Live Loops cells in Logic Pro for iPad](https://support.apple.com/guide/logicpro-ipad/record-to-live-loops-cells-lpipa81b6586/3.3/ipados/26). Ableton separates the clip launch boundary from note timing and describes overdub and undo in [Recording New Clips, sections 20.3.3 and 20.5](https://www.ableton.com/en/manual/recording-new-clips/). The [Push 2 manual, sections 37.3.7 and 37.4.2](https://www.ableton.com/en/manual/using-push-2/) also informed the choice of phrase length and optional recording grid.

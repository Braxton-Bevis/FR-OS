# Testing higher-isolation stems on iPhone and iPad

Build 14 prioritizes the cue or current playback position on iPhone and iPad. Build 13 waited for the whole track before enabling the pads. Both use Kim Vocal 2 and HTDemucs without Spleeter. Completed HQ caches remain compatible.

## Listening check

1. Load a local track and press the unshifted NS6II SLIP button, or open STATUS → STEMS. On a first install, cancel the download, confirm the original song still plays and request it again. Choose DOWNLOAD + HQ on Wi-Fi. A controller press alone cannot approve a model download.
2. Keep FR-OS open. Note the time to the first lit pad separately from the time to finish caching the track. While the other sections process, HQ 12s means twelve seconds of source audio are ready ahead. Below four seconds the display turns amber. Wait for steady HQ for whole-track isolation.
3. After HQ appears, press FX1 and FX2 to leave vocals. Listen for hi-hats and synth notes between syllables. TAP restores all parts. Press FX1 and FX3 to leave instruments. Check bright notes, sustained chords and the stereo image. Leave effects off, EQ neutral and tempo at zero for comparisons.
4. Toggle SLIP twice while isolated. The audible parts should stay unchanged. Seek within and beyond the prepared section. Outside that section the deck can return to the original mix while the new audio prepares. Check that the chosen parts return once ready. Restore with TAP. Check a second deck while the first is processing. A cached reload should bypass separation.
5. Replace a track mid-job. The new track should start unmuted, with no previous track’s stem data. Check responsiveness, temperature, memory and audio continuity on a phone and iPad.

## Checking an iPad mini 6

Use an uncached three-minute, 44.1 kHz local song with the model files already installed. Leave the deck paused at the cue and try again on another song during playback. The progressive path checks for about 1.72 GB of available app memory on a three-minute track. When there is less memory, FR-OS can run the two models separately and wait for completion. Clips shorter than 7.8 seconds also take the whole-track path. These are estimates and iPadOS can change the memory budget mid-job.

## Build 14 checks

On an M1 Mac, two ordered Metal submissions in flight cut median warm vocal inference from 3.664 to 3.225 seconds per eight-second window. The reconstructed stereo PCM matched exactly. This measures only the vocal pass. For a three-minute track the new schedule uses 29 vocal and 29 backing predictions, down from 44 and 31 respectively. The first cue at the start of a paused track normally needs one pair. A seek near a join may need neighbouring windows too.

Independent MLX and PyTorch simulations used five 16-second clips. Average vocal SI-SDR was 14.86 dB with the previous HQ method and 14.82 dB with the progressive method. Instrument SI-SDR was 11.18 and 11.19 dB respectively. This small sample includes two difficult excerpts with audible bleed. The tests cover crossfade boundaries, reconstruction, out-of-order publication and cancellation. Physical iPad timing, memory pressure, controller lamps and audio continuity during a live set still need checking.

## Build 13 simulator check

An instrumented iOS run used the pinned model files locally. The virtual GPU ran the vocal model and the CPU ran HTDemucs. The test captured 264,600 stereo frames from the deck at 44.1 kHz, covering seconds 2–8 of the controlled house drop. The vocal and instrument solos each correlated above 0.999999 with an independent HQ render of the same clip. Both levels differed by less than 0.001 dB. TAP restored the input samples exactly. Against the isolated recording, vocal SI-SDR was 14.92 dB and instrument SI-SDR was 13.83 dB.

The run covered first-use cancellation, confirmation, queuing a second deck, seeking, toggling the view and restoring the mix. It preceded the changes to GPU allocation, GPU startup and CPU optimization. It did not measure device performance, hardware output or a full song on an iPad.

## Implementation

- The tablet requests the HQ worker directly from the player, mixer or mapped stem controls. Embedded NI STEM files retain their native parts. The iOS loader and on-demand bank both skip Fast.
- A separate worker converts the stereo source to 44.1 kHz. Rust performs a centered 2048-point periodic Hann transform with hop 441. Each 8-second window uses 801 frames. The progressive path applies the backing model to 7.8 seconds per window. The windows advance by at most 6.3 seconds. Complementary 1.2-second ramps combine the corrected estimates. Only complete, immutable playback chunks are published.
- Apple Metal and Metal Performance Shaders run a fixed model using half-precision weights and float reductions. All shaders are in the signed app. The download contains tensors only. The hash and length are validated before inference. The two models share a worker. The lower-memory path releases the vocal model before loading the backing model.
- Subtract the isolated voice from the original mix first. HTDemucs estimates drums, bass and instruments from this backing. Distribute residual energy using a shared stereo estimate of local power, then derive instruments from the difference so the four outputs sum back to the mix before playback quantization.
- Write aligned cache files only after separation succeeds. A version marker distinguishes old HTDemucs-only output. The audio thread never waits for model loading. Resource or prediction errors leave the original mix playable. The available-memory check is an estimate, not a guarantee against iOS memory pressure.
- The waveform uses per-part energy, peaks and attack highlights. Drum attacks are blue, bass magenta, instruments warm red and vocals mint. The view stays selected as new tiles arrive. [Algoriddim's waveform options](https://help.algoriddim.com/user-manual/djay-ios/mixing-basics/waveform-options) and the supplied images informed the visual design.

## Earlier vocal model validation

On an 8 GB M1 Mac, the Rust and Metal vocal render was compared against a separate MLX implementation. All five 16-second stereo renders correlated above 0.99999 with their reference model runs. The vocal pass took 11.5–13.3 seconds per excerpt including model setup. This excludes HTDemucs, cache encoding and device costs.

| Material | Fast vocal SI-SDR | New vocal SI-SDR | Fast mute SI-SDR | New mute SI-SDR |
| --- | ---: | ---: | ---: | ---: |
| Three controlled house mixes | 9.75 | 19.82 | 14.25 | 24.02 |
| Two independent test excerpts from one band | 3.08 | 7.40 | 8.19 | 11.78 |

All values are average dB, higher is better. The fast comparison reconstructs the Spleeter path in float32 using the same weights. It is not a recording from the app. The mute here is the mix less vocals. The controlled tracks use real solo recordings from [vocadito](https://doi.org/10.5281/zenodo.5578807) and [VocalSet](https://doi.org/10.5281/zenodo.1203819) with generated backings. The additional evaluation uses summed stems from two [MUSDB18](https://sigsep.github.io/datasets/musdb.html) test tracks. Training overlap is unknown. No test recordings or derived audio are bundled. These metrics establish neither field performance nor parity with djay Pro. Record the same excerpts on the same device, noting the [automatic Neural Mix quality](https://help.algoriddim.com/user-manual/djay-ios/settings/advanced), before any comparison.

## Model credits

[Kimberley Jensen's Kim Vocal 2](https://huggingface.co/KimberleyJSN/melbandroformer) uses the [Mel-Band RoFormer architecture](https://arxiv.org/abs/2310.01809). The [MLX conversion by Xocialize](https://huggingface.co/mlx-community/mel-roformer-kim-vocal-2-mlx/tree/64cbfcb004e39430e5f584552c05949440ec39ce) is pinned by revision and SHA-256. The package carries its [MIT notice](../crates/tablet/ios/KimVocal2-LICENSE.txt). Spleeter and HTDemucs use the project's existing [model pins](../scripts/models/SHA256SUMS).

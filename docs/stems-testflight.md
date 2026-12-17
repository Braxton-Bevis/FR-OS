# Testing higher-isolation stems on iPhone and iPad

Build 13 prepares HQ directly on iPhone and iPad. The public submission stays on its existing version. Build 12 ran Spleeter first and required a separate upgrade.

## Listening check

1. Load a local track and press the unshifted NS6II SLIP button, or open STATUS → STEMS. On a first install, cancel the download, confirm the original song still plays and request it again. Choose DOWNLOAD + HQ on Wi-Fi. A controller press alone cannot approve a model download.
2. Keep FR-OS open through the vocal, backing and cache stages. An uncached song needs full-track processing before the stem controls light up. The original mix remains available. A failed job should explain how to retry.
3. After HQ appears, press FX1 and FX2 to leave vocals. Listen for hi-hats and synth notes between syllables. TAP restores all parts. Press FX1 and FX3 to leave instruments. Check bright notes, sustained chords and the stereo image. Leave effects off, EQ neutral and tempo at zero for comparisons.
4. Toggle SLIP twice and seek while isolated. The audible parts should stay unchanged. Restore with TAP. Check a second deck while the first is processing. A cached reload should bypass separation.
5. Replace a track mid-job. The new track should start unmuted, with no previous track’s stem data. Check responsiveness, temperature, memory and audio continuity on a phone and iPad.

## Checking an iPad mini 6

Start with a single 44.1 kHz local song. The first download can total 540 MB. A five-minute track requires about 1.58 GB of additional available app memory to pass the preflight check. This estimate includes working space for both models. If the memory warning appears, unload other decks and try a shorter song. Time the first run from the start of vocal separation until HQ appears, then time the cached reload separately.

## Build 13 simulator check

An instrumented iOS run used the pinned model files locally. The virtual GPU ran the vocal model and the CPU ran HTDemucs. The test captured 264,600 stereo frames from the deck at 44.1 kHz, covering seconds 2–8 of the controlled house drop. The vocal and instrument solos each correlated above 0.999999 with an independent HQ render of the same clip. Both levels differed by less than 0.001 dB. TAP restored the input samples exactly. Against the isolated recording, vocal SI-SDR was 14.92 dB and instrument SI-SDR was 13.83 dB.

The run covered first-use cancellation, confirmation, queuing a second deck, seeking, toggling the view and restoring the mix. It preceded the changes to GPU allocation, GPU startup and CPU optimization. It did not measure device performance, hardware output or a full song on an iPad.

## Implementation

- The tablet requests the HQ worker directly from the player, mixer or mapped stem controls. Embedded NI STEM files retain their native parts. The iOS loader and on-demand bank both skip Fast.
- A separate worker converts the stereo source to 44.1 kHz. Rust performs a centered 2048-point periodic Hann transform with hop 441. Each 8-second window uses 801 frames. Overlapping predictions have complementary edge ramps and are normalized by accumulated weight.
- Apple Metal and Metal Performance Shaders run a fixed model using half-precision weights and float reductions. All shaders are in the signed app. The download contains tensors only. The hash and length are validated before inference. The worker releases the model before the next stage.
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

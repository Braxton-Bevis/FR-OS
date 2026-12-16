# Testing higher-isolation stems on iPhone and iPad

Build 12 is an internal TestFlight experiment. Leave the public version on its existing build. This test keeps local playback and the fast Spleeter path independent of the new model.

## Five-minute listening check

1. Before installing either HQ model, load a local song with a vocal break and a dense drop. Press the unshifted NS6II SLIP button, or open STATUS → STEMS. Note a cue on a difficult line. Wait for fast separation.
2. Solo vocals. Listen for cymbals and synth notes between words. Restore all parts and press FX3 to mute vocals. Listen for words, reverb and missing synths. FX1 groups drums and bass, FX2 switches instruments, and TAP restores all.
3. Choose + HQ and confirm the download. Let it finish with FR-OS open. Keep the deck at its original tempo with effects and EQ off. Repeat the same cue after the HQ badge appears. Check vocal consonants, sustain, the kick attack and stereo image with headphones.
4. Press SLIP twice while playing. Confirm switching views leaves audio untouched. Seek past the current render, toggle stems and check for a brief flash back to the USB waveform. Try deck 2 independently. Enable and disable each group while paused. Its colors should appear and disappear.
5. Reload the song, then replace it during another preparation. The new song must start unmuted and never inherit an old separation. Check decompression, UI responsiveness, temperature and audio glitches on an actual phone and iPad.

## Implementation

- The tablet uses its existing track-aware job queue. After opt-in and installation, switching on the controller stem view requests HQ when fast stems are usable. Previously prepared native STEM files are left intact.
- A separate worker converts the stereo source to 44.1 kHz. Rust performs a centered 2048-point periodic Hann transform with hop 441. Each 8-second window uses 801 frames. Overlapping predictions have complementary edge ramps and are normalized by accumulated weight.
- Apple Metal and Metal Performance Shaders run a fixed model using half-precision weights and float reductions. All shaders are in the signed app. The download contains tensors only. The hash and length are validated before inference. The worker releases the model before the next stage.
- Subtract the isolated voice from the original mix first. HTDemucs estimates drums, bass and instruments from this backing. Distribute residual energy using a shared stereo estimate of local power, then derive instruments from the difference so the four outputs sum back to the mix before playback quantization.
- Write aligned cache files only after separation succeeds. A version marker distinguishes old HTDemucs-only output. The audio thread never waits for model loading. Resource or prediction errors leave the fast stems usable. The available-memory check is an estimate, not a guarantee against iOS memory pressure.
- The waveform uses per-part energy, peaks and attack highlights. Drum attacks are blue, bass magenta, instruments warm red and vocals mint. The view stays selected as new tiles arrive. [Algoriddim's waveform options](https://help.algoriddim.com/user-manual/djay-ios/mixing-basics/waveform-options) and the supplied images informed the visual design.

## Validation before device listening

On an 8 GB M1 Mac, the Rust and Metal vocal render was compared against a separate MLX implementation. All five 16-second stereo renders correlated above 0.99999 with their reference model runs. The vocal pass took 11.5–13.3 seconds per excerpt including model setup. This excludes HTDemucs, cache encoding and device costs.

| Material | Fast vocal SI-SDR | New vocal SI-SDR | Fast mute SI-SDR | New mute SI-SDR |
| --- | ---: | ---: | ---: | ---: |
| Three controlled house mixes | 9.75 | 19.82 | 14.25 | 24.02 |
| Two independent test excerpts from one band | 3.08 | 7.40 | 8.19 | 11.78 |

All values are average dB, higher is better. The fast comparison reconstructs the Spleeter path in float32 using the same weights. It is not a recording from the app. The mute here is the mix less vocals. The controlled tracks use real solo recordings from [vocadito](https://doi.org/10.5281/zenodo.5578807) and [VocalSet](https://doi.org/10.5281/zenodo.1203819) with generated backings. The additional evaluation uses summed stems from two [MUSDB18](https://sigsep.github.io/datasets/musdb.html) test tracks. Training overlap is unknown. No test recordings or derived audio are bundled. These metrics establish neither field performance nor parity with djay Pro. Record the same excerpts on the same device, noting the [automatic Neural Mix quality](https://help.algoriddim.com/user-manual/djay-ios/settings/advanced), before any comparison.

## Model credits

[Kimberley Jensen's Kim Vocal 2](https://huggingface.co/KimberleyJSN/melbandroformer) uses the [Mel-Band RoFormer architecture](https://arxiv.org/abs/2310.01809). The [MLX conversion by Xocialize](https://huggingface.co/mlx-community/mel-roformer-kim-vocal-2-mlx/tree/64cbfcb004e39430e5f584552c05949440ec39ce) is pinned by revision and SHA-256. The package carries its [MIT notice](../crates/tablet/ios/KimVocal2-LICENSE.txt). Spleeter and HTDemucs use the project's existing [model pins](../scripts/models/SHA256SUMS).

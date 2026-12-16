# FR-OS · Mac agent handoff

You are taking over the **standalone iPad build** of Fundravers FR-OS.
Work in [Braxton-Bevis/FR-OS](https://github.com/Braxton-Bevis/FR-OS).
Start from the latest `main` on a new branch such as `mac/ipad-first-run`.
If you already have a checkout, inspect its remotes and local changes first.
Preserve any work in progress. Work through build failures, fix them in the
repo, and test the result. The first milestone is a running landscape iPad
Simulator build. Continue to a signed personal iPad build when the device
and local signing configuration are available.

The iPad must run the audio engine and interface itself. It should work
without the PC, a remote display, a DJ controller, or an internet connection
for normal playback of local music. A Mac is the build host.

## Get oriented

- Read [the FR-OS notes](fros/AGENTS.md), [tablet README](crates/tablet/README.md),
  [architecture](ARCHITECTURE.md), [controller matrix](CONTROLLER_SUPPORT.md),
  [library compatibility](LIBRARY_COMPATIBILITY.md) and [performance notes](PERFORMANCE.md).
  The Ubuntu cache and WSL scripts describe the Windows rig. Use a native
  macOS toolchain on the Mac.
- Build the **opendj-tablet** Rust binary under [crates/tablet](crates/tablet).
  Its Slint entry is [ui/main.slint](crates/tablet/ui/main.slint). The
  [Rust entry](crates/tablet/src/main.rs) binds the UI to four channels in
  one engine. Look in `src/folder.rs`, `src/session.rs` and `src/wave.rs` for
  file access, audio sessions and the waveform renderer.
- [project.yml](crates/tablet/ios/project.yml) is the XcodeGen source.
  The project and target are named **openDJ**, the display name is **FR-OS**,
  and the configured iOS deployment target is 16.0. Edit the YAML or
  [Cargo build phase](crates/tablet/ios/build_for_ios_with_cargo.bash)
  for lasting fixes. Generated Xcode files are ignored.
- `fros/` contains the separate Windows/Linux deck client. Use it as a visual
  and behavior reference. Its Windows speaker, MIDI and display bridges
  are specific to the laptop. Keep those launchers working.

## Build and test on the Mac

Record the checkout SHA, macOS version, CPU, Xcode version, installed iOS
runtimes, Rust versions and XcodeGen version. Check the selected Xcode
developer directory before changing machine settings. Use an installed
iPad Simulator runtime. If required, install missing project prerequisites
within your permissions. The example below assumes Apple silicon, full
Xcode, Rust via rustup, XcodeGen, and Python 3. On an Intel Mac, use the
`x86_64-apple-ios` simulator target and `ARCHS=x86_64` instead.

From the repository root, run the following checks. If the tools are
missing, XcodeGen is available via `brew install xcodegen`.

```sh
git status --short --branch
git rev-parse HEAD
sw_vers
uname -m
xcode-select -p
xcodebuild -version
xcrun simctl list devices available
rustc -Vv
cargo -V
xcodegen --version
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cargo metadata --locked --no-deps --format-version 1 >/dev/null
cargo test --locked -p opendj-tablet
```

Build the Simulator app before trying to sign for a device. Use a fresh
development bundle ID to keep the preview separate from upstream openDJ.
Check the generated scheme list if Xcode reports a missing scheme.

```sh
cd crates/tablet/ios
xcodegen generate
xcodebuild -project openDJ.xcodeproj -list
xcodebuild -project openDJ.xcodeproj -scheme openDJ \
  -configuration Debug -sdk iphonesimulator \
  -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath "$HOME/Library/Developer/Xcode/DerivedData/FROS-Preview" \
  ARCHS=arm64 ONLY_ACTIVE_ARCH=YES CODE_SIGNING_ALLOWED=NO \
  PRODUCT_BUNDLE_IDENTIFIER=local.fundravers.fros.preview build
cd ../../..
```

Inspect the built app bundle for the executable, assets, Info.plist,
controller scripts and mappings from [controllers.txt](crates/tablet/controllers.txt).
Check that controller device definitions are present at the expected depth.
Install and run it on an available iPad Simulator using Xcode or `simctl`.
Capture screenshots of both channel modes, the mixer and the library.
If a platform-specific failure blocks the Simulator, isolate the first error,
fix it where possible, and continue native Mac tests independently.

For reproducible track fixtures, use a new scratch directory. Copy at least
four different generated WAVs into the preview app's Documents directory
or pick a fixture folder through Files. Tap Rescan. A silent **Mac desktop**
smoke run can help isolate UI failures. These environment flags apply to
that command only. They disable audio output, MIDI discovery and model setup.

```sh
demo="$(mktemp -d)"
python3 fros/fixtures.py "$demo" --library
OPENDJ_MUSIC="$demo" OPENDJ_NO_AUDIO=1 FROS_TABLET_NO_MIDI=1 \
  FROS_TABLET_OFFLINE=1 cargo run --locked -p opendj-tablet
```

For physical iPad testing, choose the owner's existing development team
locally in Xcode and an available, distinct development bundle ID. Keep
credentials and signing material local. If signing, device trust or physical
hardware is unavailable, complete the Simulator and Mac work and identify
the exact remaining step. Do not publish releases or submit to the App Store.

## Acceptance checks, in order

1. **Standalone playback**. Launch in landscape with no controller or PC
   dependency. Load four different tracks. Check speaker output, pause,
   cue, seek protection, load protection, interruptions, rotation, and
   relaunch. Recheck offline with the music stored locally.
2. **Screen**. Open with two equal-height stacked channels. The 4 CH toggle
   shows four equally sized rows. Switch back without stopping hidden decks.
   Change 1, 2, 4, 8 and 16 bars without jumping the playhead. Keep the
   blue, orange and white waveform default. Confirm touch targets on a small
   and a large iPad. Compare [2 CH](docs/screenshots/tablet-12.png),
   [4 CH](docs/screenshots/tablet.png), [Mixer](docs/screenshots/tablet-mixer.png),
   [FX](docs/screenshots/tablet-fx.png) and the [PC player](docs/screenshots/player.png).
3. **Buttons and timing**. Test each visible control against engine state.
   Include hot cue banks, beat loops and jumps, sync, tempo, level, EQ,
   crossfader, FX, library search, load and rescan. Fix inactive or misleading
   controls. Record actual frame timing, audio underruns, input delay and
   memory use under four-deck playback and browsing. Label Simulator and
   device measurements separately.
4. **USB and local music**. Test Files folder selection, external storage,
   permission persistence and unplug/reconnect without writing to the source.
   The Windows client reads audio and optional legacy `export.pdb` metadata.
   Native OneLibrary `exportLibrary.db` support remains unverified. Keep
   FRipper separate. Never use private user music as a committed fixture.
5. **DDJ-FLX10**. Verify CoreMIDI discovery, deck layers, transport, jogs,
   mixer, pads, LEDs and individual audio pairs on actual hardware when
   available. Independently verify master and headphone isolation. The
   NS6II laptop test and simulated FLX10 checks do not certify iPad support.
   Track missing HID jog images, FX Part Select, Mix Point, memory cues
   and other open items in [the matrix](CONTROLLER_SUPPORT.md).

## Baseline and return handoff

The previous Linux runs covered the tablet UI, four moving waveforms and
all five zoom settings. The laptop demo received Numark NS6II input, loaded
a track from USB and opened the Realtek speaker route. The Apple targets
have **not** been built or verified by the Windows team. The inherited
GitHub Actions workflows are disabled in the private repo.

Keep file I/O, analysis and UI work off the audio callback. Preserve upstream
licenses, notices and the single shared engine. Commit fixes to your branch
in the private FR-OS repo. Leave the upstream project alone. Return the branch
and commit, launch steps, build and test results, screenshots, known blockers,
and a short prioritized device checklist. Update the tablet README and
performance notes with evidence. Separate demonstrated behavior from
remaining assumptions.

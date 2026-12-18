# FR-AZ performance evidence

## 2026-12-18 · 1.0.1 (16) release candidate

Build 16 carries forward the audio engine, synchronization and large iPad
layout tested in build 15. It changes the display name, user-facing copy
and the exported playlist filename. The registered bundle identifier,
portable library directory and saved drive format remain compatible with 1.0.

* Verified the signed arm64 iPhone and iPad archive with codesign, checked
  its identifier, name, versions, icon and privacy manifest, and compared
  both bundled controller scripts with their sources. Inspection found
  no simulator capture driver, test audio, signing keys or model weights.
* All 41 NS6II and DDJ-FLX10 JavaScript tests passed. The production
  archive and a separate arm64 iOS Simulator build passed. Two original
  review recordings played in the simulator while exercising hot cues,
  looping, Beat FX, the mixer, FX selection and browsing.
* A simulator can report landscape layout while the iPad display remains
  in portrait with a letterboxed app. Check the actual display orientation
  and inspect every exported image before delivery. Simulator recordings
  do not establish controller behavior, audio latency or stem quality on
  physical hardware.

## 2026-12-18 · 1.0.1 (15) stems and large iPad waveforms

The [listening guide](docs/stems-testflight.md) covers the two quality
profiles, playback readiness, the independent CPU check and the limits
of the five-clip comparison. A simulated empty backing estimate reproduced
the lost rhythm before the change. The new regression test rejects it before
publication. The cause on a physical M5 remains unconfirmed.

* On an arm64 M1 Mac with macOS 26.5.2, Rust 1.100.1, Xcode 26.6 and
  XcodeGen 2.49.1, 23 separation tests passed and six were ignored. Thirteen
  targeted engine tests passed, including live and cached playback at
  44.1 and 48 kHz. The profile/cache test passed separately. Separation
  and engine Clippy checks passed without default features.
* The signed arm64 archive passed signature verification. The bundle
  targets iPhone and iPad and contains the checked controller files,
  privacy manifest and icon assets. No practice audio, model weights
  or simulator test hooks were found. Export is limited to internal
  TestFlight. The iOS tests compiled to metadata only. The visual checks
  below use isolated previews and still need confirmation on an iPad.
* All 41 NS6II and DDJ-FLX10 script tests passed. An additional replay
  muted only Instruments with FX2 on both sides. Thirty-six offscreen
  Slint tests exercised the touch callbacks with a simulated control registry.
  [Instruments muted](docs/screenshots/ipad/build-15/instruments-muted.png)
  shows the expected state. The tests do not establish physical hit accuracy.
* The [tablet](docs/screenshots/ipad/build-15/stem-settings.png) and
  [compact](docs/screenshots/ipad/build-15/stem-settings-compact.png)
  settings previews use the Slint viewer. The [waveform comparison](docs/screenshots/ipad/build-15/waveform-height.png)
  uses the renderer with a test image buffer. Each pair shows the earlier
  and new heights, first three-band and then stem colors. The 13-inch test
  lane allows about 170 points of peaks instead of 232 at the same width,
  bar count and raster pixel budget. All 20 isolated waveform checks passed.
* The [13-inch layout comparison](docs/screenshots/ipad/build-15/compare.html)
  places those test waveforms in the Slint performance screen with sample
  deck data. The two 1376 × 1032 renders differ only within the scrolling
  lanes. The comparison switches correctly in local WebKit at tablet and
  phone sizes.
* The CPU reference HTDemucs model produced valid predictions for 15
  windows from the five listening clips, including centered short tails.
  The largest ratio of reconstruction error power to input power was
  0.00169. All 15 passed both validation thresholds. This exercise checks
  the thresholds against reference data. The M5 Metal backend still
  needs an on-device check.
* Increasing Metal attention batch sizes from 3/60 to 6/120 or 8/120
  produced identical samples on one M1 test input, used an additional
  63 or 83 MiB and showed no speed gain. The batch sizes remain 3/60.
  The progressive worker reuses its FFT plans and scratch space. Measure
  first cue, full song latency, sustained frame rate, memory pressure and
  output continuity on physical hardware.

## 2026-12-16 · 0.8.0 (9) DJ USB and landscape phone layout

Commit `1d6dfd5` adds [DJ USB](docs/dj-usb.md), Library Link preparation
preferences, portable metadata and an explicit native landscape orientation.
The arm64 archive passed signature verification. The bundle targets device
families 1 and 2, declares both landscape directions and contains no practice
audio or Simulator test hook. All 33 NS6II and FLX10 script checks passed
against the archived mappings. The distribution configuration restricts
this build to internal TestFlight.

- A disposable iPhone 15 Pro Max Simulator on iOS 26.5 opened a Release
  build. The export check used a generated 48-second WAV with a Unicode
  name. Both Legacy and OneLibrary reopened with one track, one playlist,
  analysis and a waveform. Portable reimport, ZIP structure, stale previews
  and destination collisions were checked.
- Final [layout previews](docs/screenshots/ipad/build-9) were rendered after
  the Simulator run. On a 932 × 430 canvas the layout uses 418 points of
  height. Previous portrait top and bottom insets had taken 93 points.
  Compact phone and tablet layouts were also rendered.
- All 32 macOS export tests passed, including independent readback,
  damaged libraries, Engine DJ, and regression checks for volume-relative
  track paths in first playlist order with missing and duplicate entries.
- After the Simulator run, three isolated host tests checked replacement
  of a same-size input, safe cleanup of a swapped staging directory,
  and portable cue and playlist ordering. Formatting passed.
- Test both rotations and return from Files on real hardware. Check
  external storage, Library Link transfers, controller input, audio and
  playback on the intended standalone equipment before a live set.

## 2026-12-16 · 0.8.0 (8) iPhone and iPad

Commit `33d1cf1` adds a landscape phone layout and paired LAN Library Link.
Catalog discovery opens official provider pages independently. Apple accepted
the universal internal-only archive at 12:56 PM Central. App Store Connect
showed Testing with the internal testers group at 1:12 PM Central.

- The signed archive targets device families 1 and 2 and excludes practice media.
- Both [Simulator launches](docs/screenshots/ipad/build-8) showed the empty library.
  The iPhone 17 Pro screen mask covered some first-deck labels.
- 17 local link and decoder tests, six provider URL tests, six Windows
  companion tests and 33 archived controller script checks passed.
- The Mac harness listed 20 existing songs on the Windows companion.
  A separate licensed 6,566,713-byte transfer matched its source hash and decoded
  to 205.14 seconds. No streaming-provider recording was extracted.
- Physical phones, iPad audio, USB, pairing and MIDI remain device tests.

## 2026-12-16 · After the build 6 archive

Two fixes in the branch postdate the signed build 6 archive.

- A rescan now keeps the open subfolder when its parent is collapsed.
  A regression reproduced the loss of the open scope on build 6. The
  patched listing passed 12 checks in the isolated host harness, including
  a new empty playlist tree receiving its first scan.
- The clock reserves space for whole seconds and milliseconds. The
  [compact layout preview](docs/screenshots/ipad/post-6/stems-compact.png)
  uses Slint Viewer 1.18.1 at 1032 × 770 with mock data. The clock also
  fit at 1194 × 834. The tablet Slint compiler and Rust formatting passed.
  These changes still require an iPad build and a physical screen check.

## 2026-12-16 · 0.8.0 (6) iPad build

Application source `bde6bce` adds independent USB libraries, grouped NS6II
stem controls, the channel fader load setting, automatic return to
Waveform, online source tests and waveform drawing changes.
Apple accepted the internal upload at 11:35 AM Central on December 16.
At 11:59 AM Central App Store Connect showed build 6 as **Internal**
and **Testing** with the testers group assigned. The version is 0.8.0.
No App Store review or external beta submission was made.

### Waveform drawing

The scrolling renderer reuses overlapping columns in both directions.
The tablet skips hidden scrolling waveforms, avoids unnecessary deck
model updates and refreshes slower-changing stem indicators separately.
The audio buffer default remains 512 frames.

| Drawing mode | Full redraw | Reuse on scroll |
| --- | ---: | ---: |
| 3-Band | 3.166 ms | 0.118 ms |
| RGB | 1.480 ms | 0.090 ms |

These are mean CPU times per waveform on an arm64 Mac. The isolated test
advanced a 2400 × 148 waveform at simulated 60 Hz over 80 frames. It used
a constant tempo, one level of waveform data and a substitute shared
pixel buffer. Twelve checks and 5,000 randomized pixel comparisons
passed. The numbers exclude screen presentation, GPU uploads and music
playback. They cannot establish an iPad frame rate.

### Verification

- The signed arm64 iPad archive passed the bundle, version, iPad family,
  signature, app assets and controller checks. It contains 117 device
  definitions and no practice music. The minimum OS is iPadOS 16.
  Rust formatting, Slint compilation and a metadata-only compilation
  of tablet test code for the iOS device target passed.
- The controller scripts packaged in the archive passed 33 simulated
  MIDI checks, 18 for NS6II and 15 for DDJ-FLX10. Four navigation tests
  passed. Ten drive and folder checks and a simulated two-drive lifecycle
  covered access and reconnect behavior. Seven listing tests and three
  isolated browser simulations exercised 100 source switch cycles,
  duplicate playlist positions, sorting, rescans and changed USB roots.
- Eight isolated checks of the browser return logic passed with simulated
  window, layer, file and loader states. They included loading a new
  song, reloading the same file, a blocked load, a slow or unreadable
  file, selecting another source, changing panels and a different file
  finishing first.
- Two isolated tests with the control registry and a simulated engine
  checked the load rule and per-deck reset. A playing deck was protected
  at one fader step above zero and with the other channel at zero. With
  the setting disabled, zero also blocked a playing deck. Stem levels,
  mutes and sends reset with EQ reset disabled. Two worker tests and
  one isolated stem playback position check passed.
- Six provider link tests, four direct audio request checks and nine
  isolated decode and streaming checks passed on the Mac. These included
  cancellation, file and frame limits, WAV and AIFF. The SoundCloud web
  search probe returned HTTP 200 and TIDAL returned HTTP 403 on this Mac.
  Verify both provider pages on iPad. See [online testing](docs/ipad-streaming.md)
  for the scope of the provider links and direct file playback.

### Priorities for the iPad

1. At low output, test LOAD with the target fader raised and at zero
   using touch and the controller. Raise it again during a slow file
   open. Check the paused replacement, active deck layer, return to Waveform
   and the **Never** option after relaunch. Verify master and cue isolation.
2. Alternate between [USB 1 and 2](docs/ipad-usb.md) with different
   playlist sorts during playback. Check that playing decks stay on the
   original source. Try reconnecting the inactive drive.
3. Use [SLIP and FX1–3](docs/ns6ii-ipad.md) on the NS6II. Compare the
   lights with the audible parts, reload the same song, then load another
   song. Check for a full mix on the new load and unchanged stems on the
   other deck. Measure model preparation time and listen for leakage.
4. Record displayed frame intervals, audio underruns, input delay, memory
   and thermal behavior with four decks, scrolling, seeking, USB scans and
   separation. Check 2 CH and 4 CH on a smaller screen.

No physical iPad or controller run, model quality measurement, full
workspace tests, Clippy or new Simulator capture was performed for this
build. [Layout previews](docs/screenshots/ipad/build-6) use Slint
Viewer 1.18.1 and simulated data. The [Simulator screenshots](docs/screenshots/ipad/build-3)
are from build 3. At 1032 × 770 the desktop viewer sometimes shortened
the time readout. The older iPad Simulator capture shows the full clock.
A rescan in build 6 can return to All Tracks when the selected folder
is hidden under a collapsed parent. Expand the parent before switching
USBs to preserve the open subfolder.

## 2026-12-16 · 0.8.0 (5) iPad build

Application source `0cc3ed9` adds USB export discovery, previews, NS6II
stem controls and loop and SYNC indicators. Production builds no longer
include practice audio. The older screenshots below show the previous
waveform palette, loop overlay and sample tracks.
Apple accepted the internal upload at 9:56 AM Central. The internal group
showed **Testing** in App Store Connect at 10:00 AM Central.

### Verification

- The arm64 iPad archive passed strict signature, bundle, version, asset
  and controller file checks. There was no Practice folder or bundled
  music. The minimum system is iPadOS 16. The build used the iOS 26.5
  SDK at optimization level 1 without debug symbols. The Slint build,
  Rust formatting and a metadata-only iOS compilation of the tablet
  test code passed. The database library links Apple CommonCrypto.
- The 13 NS6II and 10 FLX10 simulated MIDI checks passed against the
  files in the signed archive. NS6II assertions include the four deck layers, active and stored loops, the SYNC lamp,
  switching the top FX rows into stem mode, returning to effects, PC
  handoff and opening and closing the browser.
- Eight drive and folder checks and 14 isolated import and browser checks
  passed. Synthetic fixtures included an encrypted OneLibrary database
  opened with SQLCipher using Apple CommonCrypto and an Engine DJ database.
  Checks covered export discovery, read-only access, playlist order, duplicate
  members, metadata and matching audio files to their analysis paths.
- Two Rust tests for the preview parser passed with synthetic PWAV, PWV4
  and PWV6 sections, truncated input and malformed sizes. A focused alpha
  compositing check passed with the production waveform pixel math.
- A lightweight stem worker test used a simulated engine and audio to check
  waiting for decoding, starting near the play position, replacing the
  song, switching back to FX and clearing the notice. The published
  Spleeter and HTDemucs model URLs responded to HTTP HEAD. No model was
  downloaded or run in this check.
- Verify actual separation quality, heat, dropout behavior and preparation
  times on the target iPad. Test the loop overlay, physical pad and SYNC
  lights, USB authorization and reconnect, real-world database versions,
  timing, master output and headphone cue before live use. The full native
  suite, workspace Clippy and a fresh Simulator run remain outstanding.

## 2026-12-16 · 0.8.0 (4) iPad build

The signed device archive was built from `a4dc81f`. Xcode
built for arm64, iPadOS 16 and later, with the 26.5 SDK, optimization
level 1 and debug symbols disabled. The signature, app identifier, version,
iPad device family, app assets, four stereo practice tracks and bundled
controller files passed verification. There are 117 device definitions.
Apple accepted the internal upload at 9:43 AM Central. App Store Connect
showed **Testing** for the internal group at 9:49 AM Central.

- All 18 simulated MIDI checks passed against the mapping files, device
  definitions and scripts in the signed archive. The eight NS6II checks
  cover VIEW, the encoder, all four LOAD buttons, four SHIFT sort shortcuts,
  overlapping SHIFT presses and the VIEW light during a sort. The ten
  DDJ-FLX10 checks include jog, loop, stems, tempo, FX and fader start.
  These checks used Node and simulated engine controls.
- Three standalone navigation tests passed for panel state, folder focus,
  the encoder, empty lists, bounds and controller column IDs.
- Thirteen checks passed in an isolated library and mapping harness. It
  used the listing code with stand-ins for track and UI dependencies.
  The tests cover ascending and descending order, returning to the source
  order, missing fields and selection when a song appears twice.
- The Slint compiler and Rust formatting checks passed. The tablet test
  code type-checked against the iOS dependencies. The full test suite
  and workspace Clippy were not run for this build.

The Simulator screenshots below predate the SORT menu and new data
column. Validate touch targets and physical controls together on iPad.
With a repeated track selected, press SHIFT + VIEW three times to check
ascending BPM, descending BPM and original order. Turn BROWSE one click
and press LOAD on the idle deck. Its title should match the highlighted
row. Hold SHIFT with BACK, AREA or L. PREP to check title, key or artist.
Check the TIME option on the iPad and use # to reset the order.

## 2026-12-16 · 0.8.0 (3) iPad build

The application source for this build is `c238b12`. Apple accepted
the upload at 9:33 AM Central. App Store Connect showed **Testing**
for the internal group by 9:37 AM Central. The implementation
uses the supplied references for the player and track browser, with
additional touch transports, mixer, FX, source and audio settings.
The renderings use practice audio, the actual engine and simulated iPad
touch events. The artwork column shows a music note for files without
cover art.

[Waveforms](docs/screenshots/ipad/build-3/play.png) ·
[SYNC](docs/screenshots/ipad/build-3/sync.png) ·
[Loop and X-Pad](docs/screenshots/ipad/build-3/loop.png) ·
[Four decks](docs/screenshots/ipad/build-3/four.png) ·
[Browser](docs/screenshots/ipad/build-3/library.png) ·
[Related keys](docs/screenshots/ipad/build-3/keys.png) ·
[Search results](docs/screenshots/ipad/build-3/search.png) ·
[Mixer](docs/screenshots/ipad/build-3/mixer.png) ·
[FX](docs/screenshots/ipad/build-3/fx.png) ·
[Menu](docs/screenshots/ipad/build-3/settings.png)

### Simulator checks

The Release Simulator build ran on a simulated iPad Pro 13-inch (M5)
at 1376 × 1032 points. It used 48 kHz, 512 frames, no external MIDI and
no network. The four-deck run starts all four practice tracks, changes
the layout, opens the mixer and effects, searches for Relay, restores
the list, then stops all four decks. Times below measure UI updates.
They do not measure the display refresh rate or audible latency.

| Run | Four decks ready | Advance on each deck | Updates | Median / p95 | Overloads | Peak callback |
|---|---:|---:|---:|---:|---:|---:|
| First launch after install | 1.354 s | 18.005 s | 868 | 18.64 / 29.99 ms | 0 | 26% |
| Relaunch | 1.784 s | 18.016 s | 954 | 17.12 / 24.91 ms | 0 | 36% |

An earlier development build reported three overloads on one cold run.
Both runs of the revised build completed with none. Test a longer set
on an actual iPad before relying on this live.

The four-beat loop on deck 1 spanned 18.571–20.476 s. The X-Pad received
a touch on its fifth cell and set Ping Pong to 0.75 beats. The FX dial
showed 68%. Seeking outside the loop reached 60.4% of the track, left
the loop and kept playback going. Dragging the detailed waveform then
advanced about 7.7 s. The key rail reported 24 entries. The final device
source updates the dial title from the DSP name Echo visible in the
screenshot to the preset name Ping Pong.

Deck 1 played Meridian at 126 BPM. Deck 2 followed with Night Relay
(originally 128 BPM). After starting, pausing and restarting deck 2,
and sending and releasing a jog, SYNC remained enabled. Deck 1 stayed
the leader and both decks displayed 126.0 BPM. The distance between
displayed positions modulo one beat measured 0.0224 beats on start and
resume in both runs, and 0.0224 and 0.0448 beats respectively after
jog release. This corresponds to one or two 512-frame buffers, about
11–21 ms. Physical audio alignment and jog response remain unmeasured.

After the Simulator runs, the tablet began reading all playheads before
drawing any waveform. Previously it read each position after drawing the
previous deck. A focused macOS test using the engine's VisualPositions
published another 512-frame buffer between the first and second draws.
The staggered reads differed by 0.0224 beats. Reading all four positions
first gave zero difference for that case. These independent reads can
still straddle a publication. The final timing change has not been
remeasured in the Simulator or on hardware.

### Regression checks

- Eleven native engine tests passed for SYNC, master selection, drift,
  scratching, pausing, live seeks and preserving desktop behaviour.
  The unoptimized test binary used a 32 MiB test thread stack after
  a default-stack run overflowed.
- An isolated macOS harness ran 32 effects tests and six control tests.
  The 3/4-beat Echo regression checked 18,000 samples at 120 BPM and
  48 kHz, knob and step changes, Ping Pong and separate deck effects.
  The harness excluded hardware synth and spectrum tests and used stand-ins
  at unrelated FFT, resonator, hardware and plug-in boundaries.
- Four listing tests and six portable playlist tests passed in isolation
  with lightweight track and UI stand-ins. The full native tablet suite
  and workspace Clippy were not run for build 3.
- Real FLX10 and NS6II mapping coverage, USB drive reconnection, split cue
  audio, overnight stability and rendering on smaller iPads remain device
  checks. No external controller or speaker route was exercised.

## 2026-12-16 · 0.8.0 (2) iPad build

Xcode archived `2f55d1c` for internal TestFlight. The signed app passed
strict code signature verification, bundle and version checks, iPad
device family verification, controller file comparisons and the four
practice audio checks. The build targets iPadOS 16 or later with the
26.5 SDK, arm64, opt-level 1 and no debug symbols. The package includes
117 controller device definitions.

Xcode reported a successful internal-only upload at 8:53 AM Central.
At 8:58 AM Central, App Store Connect showed **Testing** for build 2
with the internal testers group assigned. Installation on a physical
iPad was not checked. The upload included a non-blocking SDK warning.
Apple will require iOS 27 SDK or newer for uploads starting in April 2027.

The follow-up UTF-16 reader refactor uses paired bytes and checks for a
trailing byte in the same operation. It retains the same decoding and
odd-length rejection as the archived source. The six playlist tests
passed on both revisions. Clippy passed with warnings denied on all
tablet, control and engine targets checked on macOS, with word timing,
Link and DVS disabled for the engine. Cargo separately flagged the
existing future compatibility warning from `block 0.1.6`. The complete
native tablet test suite was not rerun for this revision.

### Simulator evidence

[Four decks and loop feedback](docs/screenshots/ipad/build-2/loop.png) ·
[Settings](docs/screenshots/ipad/build-2/settings.png) ·
[Source](docs/screenshots/ipad/build-2/source.png) ·
[Playlist selection](docs/screenshots/ipad/build-2/playlists.png) ·
[All captures](docs/screenshots/ipad/build-2)

These are Release previews on the same 13-inch M5 Simulator and host as
build 1, with the local preview identifier. MIDI discovery and online
model setup were disabled. The first run had four practice tracks ready
1.128 s after the check started. Cached analyses loaded in 504–886 ms.
The test starts all four decks at low channel levels, switches layouts,
opens Mixer and FX, then searches and clears the library. All four tracks
advanced on each run.

| Run | Elapsed | Advance per deck | UI updates | UI timer median / p95 | Engine overloads |
|---|---:|---:|---:|---:|---:|
| First | 18.013 s | 18.016 s | 995 | 16.85 / 20.89 ms | 0 |
| Second | 18.006 s | 18.005 s | 1,034 | 16.65 / 18.00 ms | 0 |
| Third | 18.011 s | 18.005 s | 1,063 | 16.65 / 17.56 ms | 0 |

The timer measures UI work cadence. No display presentation times were
available. The peak sampled app RSS on the first run was 427 MiB. Skia
reported a shader compilation over 1,000 ms during that run's extra
control checks. The table covers the preceding playback portion only.

With `FROS_SIM_CHECK=1` and `FROS_SIM_CONTROLS=1`, deck 1 started
key-locked. The four-beat loop spanned 18.571–20.476 s at 126 BPM and
the dial showed Echo at 68%. The scrolling wave and overview both showed
the yellow loop. On two runs an overview drag moved out of the loop to
roughly 64%, and on all three a drag on the scrolling wave moved forward
with playback still on. The second run exposed an intermittent lost seek.
Screen review also showed a “No matches” placeholder obscuring a valid
search result. The captures predate both fixes.

The engine regression reproduced the race on macOS. The audio thread
published 2% over the requested 64%. The fix leaves newer input in place
until the next buffer, using a single atomic compare-and-exchange. The
same test now passes. With word timing, Link and DVS disabled, 156 deck
and instant-double tests passed. The cost benchmark remained ignored.
All six control tests passed. The drive watcher, playlist parser and
session status passed 11 standalone tests. Both controller scripts
passed their 16 Node tests. Formatting, diff checks and the Slint
compiler passed, including the empty-state change for search results.

A synthetic folder in the Simulator held two practice WAVs, a legacy
rekordbox database, an M3U and an M3U8. Browse showed two matched tracks,
two nested playlists and two local playlists. Set 2 preceded Set 10,
which retained the sequence Second, First, Second. Load 1 opened Second.
The fixture was removed after testing. See the [USB instructions](docs/ipad-usb.md).

On hardware, first check USB selection and reconnection, then speaker
and headphone routing at low volume. Confirm touch scrubbing and both
controllers' input and feedback under sustained four-deck load.
Physical routing, latency, thermal behavior and real drive detection
remain unverified.

## 2026-12-15 · Internal TestFlight 0.8.0 (1)

Xcode uploaded the signed archive from `d38afa4` for internal testing.
The arm64 iPad archive has the `FR-OS` bundle identifier, iOS 16.0
minimum, iOS 26.5 SDK, compiled app icon, four practice WAVs with
matching analyses and 117 controller device files. The build used
opt-level 1 without debug symbols. The upload completed at 11:45 PM
Central. By 11:51 PM, App Store Connect showed **Testing** for build 1
in the internal group. This verifies availability for internal testing.
Installation on a physical iPad remains unverified.

The [landscape screenshots](docs/screenshots/ipad) show the corresponding
Simulator UI from `1ccda90`, before the signing identifier change.
On the same 13-inch iPad Pro Simulator as below, the practice decks were
playable 3.924 s after the check started. The run used cached analysis,
a requested 512-frame buffer and Core Audio, with MIDI and online model
setup disabled. It switched between two and four channels, mixer, FX
and library. Searching for Relay returned one match.

| Elapsed | Advance per deck | UI updates | UI interval median / p95 | Engine overloads | Peak sampled RSS |
|---|---:|---:|---:|---:|---:|
| 18.015 s | 18.016 s | 920 | 17.56 / 22.91 ms | 0 | 370 MiB |

Skia logged a shader compilation timeout during startup. No presentation
intervals were recorded. The UI intervals measure the update timer.
Physical iPad playback, sustained thermal load, controller response and
independent headphone output still require hardware checks.

The screenshots also show a layout issue in build 1. The right side of
the waveform row extends under Beat FX. The follow-up source change
anchors each row to the left, adjusts the Quantize button, restores
numbered practice deck order and stores local cue keys relative to the
app's music folders. It recognizes build 1's absolute paths for the app's
Practice and Documents folders. These changes require another build.

The follow-up checks on macOS passed 80 tablet tests and 67 engine tests
filtered for tempo, range, crossfader and saved loops. The 16 Node tests
exercised the FLX10 and NS6II scripts. The desktop controller test target
pulled in Whisper and stopped because CMake was missing. To test the
tablet configuration, `rustc --test` linked the same `mappings.rs` against
the tablet build's controller, control and engine libraries with word
timing disabled. All 85 mapping tests passed, including seven FLX10
checks. The FLX10 test consumes relative beat jumps between simulated
audio blocks and checks that opposite jumps within one block cancel.
Two focused path tests passed after extracting the cue key helper and
adding migration for the old absolute paths. Formatting and Clippy on
all tablet targets passed with warnings denied. Cargo separately reported
the existing future compatibility warning for `block 0.1.6`. No physical
controllers were used for these tests.

## 2026-12-15 · iPad Pro 13-inch (M5) Simulator

The starting checkout was `b731a3e5a774b66d6f98fe34d1583f556cfe291b`.
The build host ran macOS 26.5.2 on arm64 with 8 GiB of memory. Xcode
26.6 (17F113) at `/Applications/Xcode.app/Contents/Developer` provided
the iOS 26.5 (23F77) runtime. Rust 1.100.1, Cargo 1.100.1 and XcodeGen
2.49.1 built the standalone tablet. Use the [preview commands](crates/tablet/README.md#simulator-and-internal-builds)
for the reduced-space Release profile, with opt-level 1 and no debug
symbols. The native macOS tablet suite passed 69 tests. Cargo reported
a future compatibility warning for `block 0.1.6`.

The preview installed with the iPad device family only and a 16.0 minimum.
All listed scripts and mappings matched the source byte for byte. The
bundle contained 116 controller device definitions directly in
`controllers/devices`. A normal launch loaded four bundled WAVs, paused.
The timed runs below used the Simulator-only check, disabled model setup
and MIDI discovery, and kept Core Audio active. They included screenshot
capture, both channel views, mixer, effects and a search for Relay that
returned one track. Each position delta is the advance of each of the four
decks, rounded to milliseconds. RSS is the largest sample from ps.

| Run and requested buffer | Elapsed | Advance per deck | UI updates | UI interval median / p95 | Engine overloads | Peak sampled RSS |
|---|---:|---:|---:|---:|---:|---:|
| Cold, portrait host with landscape app, 256 | 18.002 s | 17.440 s | 706 | 16.90 / 37.33 ms | 9 | 243 MiB |
| Cached, landscape, 256 | 18.011 s | 17.941 s | 843 | 17.33 / 24.22 ms | 3 | 305 MiB |
| Cached, landscape, 512 | 18.014 s | 18.016 s | 932 | 17.08 / 26.44 ms | 0 | 366 MiB |

The first analysis took 7.52–8.13 seconds per track. Skia reported shader
compilation timeouts on the first run. The two cached runs loaded analysis
in 125–290 ms. The second cached run requested 512 frames through the
app's audio settings. The device build now defaults to 512. These short
runs do not isolate the effect of the buffer size. UI timer intervals
do not measure frame presentation. The engine counter includes late and
over-budget callbacks. Actual speaker latency, input delay and hardware
underruns remain unmeasured.

A separate run used simulated taps. Four generated WAVs in Documents/Set
appeared after Rescan. All four Load buttons worked. A paused overview
seek landed around 0:38 and the position held through all five zoom
levels. A playing track resisted a seek and replacement, then accepted
a new file when paused. Files opened the local Set folder and restored
its four tracks on relaunch. The source WAVs still matched byte for byte.
This covers local folder access only. Verify external drive access and
reconnection, interruptions, smaller screens, the full pad and FX controls,
FLX10, cue isolation and sustained playback on hardware.

The separate device Release archive completed locally with signing
disabled. Its Mach-O build command reported platform iOS, arm64, minimum
16.0 and SDK 26.5. Version 0.8.0 build 1 contained the four matching WAVs,
compiled assets and the same controller set. It used opt-level 1 with
debug symbols disabled to fit the build host. No physical iPad was connected.
The first provisioning attempt required an updated Program License
Agreement. The signed build above supersedes this unsigned archive.

[Two decks](docs/screenshots/ipad/play.png) · [Four decks](docs/screenshots/ipad/four.png) · [Mixer](docs/screenshots/ipad/mixer.png) · [FX](docs/screenshots/ipad/fx.png) · [Library](docs/screenshots/ipad/library.png) · [Search](docs/screenshots/ipad/search.png)

**2026-12-15 · Windows laptop · engineering preview only**

In the single-display NS6II demo, the Windows receiver reported 58.7–59.9
frames per second across the first 20 seconds with a 60 Hz capture limit.
The previous two-screen bridge capped delivery at 25 Hz. These samples count
decoded frames, including repeated images. They do not measure unique scene
updates, display scanout, controller-to-sound latency or speaker audibility.
The engine reported 48 kHz with 512 frames per callback. An uncached M4A
from the USB finished analysis on deck 1 in 3.99 seconds. Windows opened
the Realtek speakers and received NS6II MIDI. The drive was mounted read-only.

## Earlier dual-display measurements

The full upstream desktop executable and the separate FR-OS client built on Ubuntu 26.04 LTS in WSL2. Tests below measure the FR-OS executable. It uses the openDJ engine with an ALSA PulseAudio bridge to WSLg. Two Xvfb windows were 1280×800 each. The Slint software renderer, selected dependencies, engine and FR-OS crate were optimized in the development build. These are neither release benchmarks nor measurements on the target AMD hardware.

## Browser update

The twelve-row browser passed multi-page navigation, cross-window session
tags, local file search, byte-preserving load, protected load, key matching,
BPM range and ordering, and played-history checks. In WSL stereo mode the
test rejected preview while decks were playing. It then measured preview
position advancement and nonzero mixed samples while all decks were paused.
Physical cue output remains unverified.

## Single-screen regression checks

The background test run used a private Xvfb display, disabled sound and
hardware discovery, and ran at low scheduling priority. The single-screen
test exercised two and four equal-height rows, a focused player, five
distinct zoom spans and a four-bar reset. It verified cue banks A–H and
I–P, five tempo ranges, the deck 4 play/pause and cue targets, waveform
movement after hiding and restoring that deck, duplicate file handling,
and a live import with spaces and a non-ASCII name. A separate surface
test decoded 84 frames in controller-wait mode and switched to four rows
through the Windows input protocol. Seven Rust tests and the original
dual-screen suite passed. These checks do not establish four-deck frame
rates under a physical controller or a latency bound.

At 48 kHz and 512 frames, a 12.010-second run recorded 576,631 stereo
frames and 623 timer updates with zero engine overloads. A 6.009-second
repeat reached four-deck readiness in 342 ms with cached analysis. It
measured 19.52 ms median and 20.57 ms p95 UI intervals, 8% peak callback
load and zero overloads. Test processes used 8.97 CPU seconds over
10.80 seconds elapsed with 314 MiB peak RSS. These tests switch between
views and do not characterize a large music library.

Two earlier browser test starts logged ALSA delay errors before the audio
stream stabilized. Increasing warmup from 100 to 300 ms did not prevent
them. The two final runs used the original 100 ms and showed no such errors.
Cold-start reliability is still open.

## Updated performance screen

The centered three-band layout passed a 10.012-second four-deck capture
run at 48 kHz and 512 frames. All four positions advanced by 10.024 seconds.
The engine produced 481,151 stereo frames with zero reported overloads and
11% peak callback load. The WSLg monitor peaked at 7,648/32,768. Time from
engine and window creation to cached track readiness was 353 ms. The test
processes used 14.03 CPU seconds over 13.66 seconds of wall time, with
314 MiB peak resident memory. The UI recorded 445 timer updates (44.4/s
including PNG captures), with a median interval of 21.45 ms and p95 of
23.95 ms. The 60 fps objective remains open.

The interaction test covered the new tool tabs and pad restoration, both
layers, resizing and independent browsing. The engine test also confirmed
a one-semitone shift, reset, and an eight-beat jump of 3.75 seconds at
128 BPM without changing the hidden deck's pitch or jump size.

The table and 40-second run below describe the earlier layout.

## Reproduction

```bash
source fros/env.sh
cargo --config fros/dev.toml build --locked -p fr-os
for n in 128 256 512; do
    FROS_BUFFER=$n FROS_SECONDS=10 bash fros/verify-audio.sh
done
FROS_BUFFER=512 FROS_CAPTURE=docs/screenshots FROS_SECONDS=40 bash fros/verify-audio.sh
```

The client loads two original 44.1 kHz stereo WAVs twice each. All four deck positions advance during the timed interval. The test changes layers using the virtual FLX10, browses on one side, opens diagnostics on the other and tries a protected seek and replacement. It checks mixed PCM and uses a dedicated per-stream Pulse monitor matched by process ID to verify that nonzero samples reached WSLg. After playback it checks a paused seek, phase view, active loop and a successful replacement while preserving the other layer.

| Requested frames at 48 kHz | Cached four-deck readiness | UI interval median / p95 | UI ticks | Engine overloads | Peak callback load | Peak Pulse sample / 32768 | CPU¹ | Max RSS |
|---|---|---|---|---|---|---|---|---|
| 128 | 348 ms | 19.06 / 21.09 ms | 526 | 0 | 23% | 4,125 | 107% | 305.7 MiB |
| 256 | 342 ms | 19.06 / 20.74 ms | 529 | 0 | 17% | 4,941 | 105% | 305.4 MiB |
| 512 | 342 ms | 19.11 / 20.72 ms | 527 | 0 | 9% | 7,395 | 104% | 306.7 MiB |

¹ CPU uses accumulated child user and system time divided by test wall time. 100% represents one logical CPU. This includes startup, monitor and teardown, excludes the display server and Windows, and is approximate. Peak resident size is the largest child RSS. Readiness starts after engine and window construction, with cached analysis. It excludes WSL boot and initial fixture generation. The original first run analyzed the two songs on four channels in roughly 1.37–1.62 seconds per job.

UI intervals are timer-to-timer elapsed time in the app, **not presented frames**. About 53 updates per second in this sample falls short of the 60 fps target. Capture runs include PNG encoding on the UI thread and are excluded from the table. The engine's overload counter includes reported xruns and late or over-budget callbacks. Downstream Windows buffering can mask or add problems. The nominal 2.7, 5.3 and 10.7 ms periods are not measured speaker latency. No microphone, analogue loopback or physical controller was used.

## Four-deck capture run

During a separate 40-second run at 512 frames, all four transports advanced
40.013 seconds. The engine delivered 1,920,512 stereo frames with zero
reported overloads and a peak callback load of 16%. The WSLg stream monitor
measured a peak sample of 7,486 out of 32,768. The UI recorded 2,034 timer
updates (50.85 per second), with a median interval of 19.21 ms and a 95th
percentile of 21.44 ms. This run includes screenshot capture.

The Windows launcher also opened both windows side by side at 1205×753 on
the laptop to fit the available desktop. The screenshots use the full
1280×800 design resolution.

## Findings and limitations

- The first software build measured roughly 52 ms median UI updates. Optimizing Slint's core, software renderer, winit backend and buffer conversion reduced that interval. Forced D3D12 with the OpenGL renderer logged a device removal. Leave software rendering enabled on this WSLg configuration.
- Some early WSLg starts logged ALSA `snd_pcm_avail_delay` I/O errors. The launcher now warms the bridge with 100 ms of digital silence and requests 512 frames by default. Earlier verification also sometimes waited indefinitely for one demo position, producing a silent test. The client now checks published positions and retries the initial demo seek for a bounded time, yielding to explicit transport input. The final three runs above showed no ALSA errors. These results cannot establish a failure rate for cold boots.
- Five client unit tests and four upstream FLX10 tests passed, including synthetic jog-display packets. The Xvfb interaction test checked distinct windows, keyboard search, a separate WAV in a folder with spaces, unchanged source bytes, side isolation, layer restoration and resizing to 960×600. The independent WAV fixture is silent and verifies loading. The two music fixtures verify actual sound output.
- AI model preparation, standalone display presentation rate, sample-accurate latency, idle usage on the mini PC, controller unplug behavior and boot time remain unmeasured. There is no evidence yet for a 15-second appliance boot or an uninterrupted professional set.

## Next qualification

Use four different long files on native Linux. Log hardware, kernel, interface firmware, negotiated rate, period count, CPU governor, renderer, thermal limits, memory and callback counters. Exercise both outputs and both touch panels while searching large catalogues, swapping USB drives, applying effects and changing layers. Repeat with prepared stems, then with background separation. Compare original audio against loopback for discontinuities and measure round-trip latency. Run for multiple hours and retain failure traces. Confirm master and headphone isolation independently at every change of configuration.

## Producer Mode and AZ display • development branch • 18 December 2026

The opt-in Producer rack shares the engine callback. A bounded command queue passes keyboard strikes, pedal changes, pitch bends and loop commands. The app thread prepares the voice and loop bank on first use. Source PCM capture and old sample destruction run off the render thread. Disabling the mode stops metering, removes the keyboard tap and disarms the isolated booth send. The tablet overview draws only two detailed waves while retaining the four overview images.

### Local validation

- Apple silicon MacBook Air, 8 GB. The arm64 iPhoneOS build passed `cargo check --locked --target aarch64-apple-ios -p opendj-tablet --all-targets -j1`. Eight desktop-only helper warnings and the existing dependency warning for block 0.1.6 remain. The strict iOS tablet Clippy pass reported existing lints in folder, dj_usb, library and thumbnails. A pass allowing those four lint classes completed. The isolated Producer rack passes Clippy with warnings denied.
- An isolated release-mode Cargo harness linked the actual Producer module and concurrent-queue. All 33 tests passed. These cover opt-in silence, note ownership, live and recorded grids, source loss under sustain, sample swaps, panic, transport, undo, synthetic pitch and carrier separation. The isolated MIDI, sampling, download-status, waveform and isolation harnesses used fixtures and stubs in place of the device drivers and some display bindings.
- Instrument-only offline benchmark at 48 kHz on the Mac took 87 ms per 15 seconds of eight polyphonic voices, five carriers and percussion. The 32-voice case took 185 ms. The pitch detector alone processed 45 seconds in 54.45 ms. Median performance on iPad has yet to be measured. Synthetic 48 kHz attack and release were about 40 and 25 ms before device and audio buffer latency. An allocation probe found no heap activity after initialization in the instrument and full-capacity looper harnesses.
- 29 isolated waveform checks passed. Slint previews at 667×375, 844×390, 1133×744, 1280×800 and 1366×1024 included development data. The screenshots use synthetic sound through the app renderer. They are layout checks and do not measure GPU frame time.
- The arm64 iOS native vocal source compiled. Fourteen isolation checks and eight injected backend cases passed. Metal failures that return control can retire the affected backing path and retry the affected segment on CPU. No timeout can be inferred for an unresponsive GPU driver. The new display distinguishes waiting, downloads, verification, model startup and separation. A physical iPad reporting zero available memory no longer qualifies for simultaneous model use.

No physical Launchkey, audio interface, powered talkbox or M5 iPad was available for this pass. The reported local-track black flash and stall still require a device retest. No archive or upload was made. See the [device checklist](docs/producer-mode.md#device-checkout-before-distribution).

# FR-OS for tablets (iPad first)

This standalone client runs openDJ on the tablet. It does not need a PC
after installation. It opens in **2 CH** with two equal-height channels
stacked vertically. Tap **4 CH** to see four equal rows in numerical order.
Switching the view keeps all four transports running.

See the [Simulator measurements](../../PERFORMANCE.md) and
[landscape screenshots](../../docs/screenshots/ipad/build-2). iPad requests
a 512-frame buffer by default. Change it in **Settings**.

## First session on iPad

For the internal demo, accept the TestFlight invitation on the iPad,
open TestFlight and tap **Install** next to **FR-OS**. The demo runs
with the iPad speakers and the bundled tracks. No computer, music
folder or controller is required.

The iPad starts on **Waveform**. The display follows the [XDJ-AZ
playback workflow](https://downloads.support.alphatheta.com/manuals/all-in-one-dj-systems/XDJ-AZ/html/en/000COV_en/Part_names/Part_names.htm).
Tap the time to change between elapsed and remaining. Tap a waveform to
select that deck for the lower player on its side. The white line is the
playhead. Drag a scrolling waveform left to move forward, or right to
rewind. Tap or drag in a whole-track overview to jump directly to that
point. Both gestures work during playback. Yellow shading marks the
active loop, and seeking outside the loop exits it. The arrows beside Jump
move by the displayed number of beats. Tap the number to change the step.
Use the two bank switches under Beat FX for hot cues A–H and I–P. The
eight pads above each title follow that player's bank.

With an empty FR-OS Documents folder and no selected music folder, the
app opens with four original practice tracks loaded and paused. Start
at low volume. Tap the first triangle, switch to **4 CH**, then try
another track. Tap **Mixer** to adjust the levels. Return to **Browse**
to search by title, artist, album or key. Pause a deck before loading a replacement.

The build synthesizes the practice WAVs from [fixtures.py](../../fros/fixtures.py).
The app bundle includes tempo and key from the synthesizer. Each rendered
WAV gets precomputed waveform data only when its SHA-256 matches the
bundled analysis. A different render uses on-device analysis. The
bundled set uses an exact grid starting at zero and skips network grid
refinement. No sample files go onto a selected drive.
**Rescan** refreshes the list without replacing the tracks on the decks.
Use **Source** to select your own local music instead. An empty external
folder stays empty.

- Tap **1** or **3** for the first row and **2** or **4** for the second
  in two-channel mode. In four-channel mode those buttons choose the pair
  for the mixer and effects. A green dot marks each playing channel.
- Choose **1, 2, 4, 8 or 16** under **BARS** to resize the waveform view
  for every channel. Each bar uses four beats of the source track. Until
  tempo is available the display assumes 120 BPM. Zoom never seeks.
- Use **Browse** to select a track and **Load** for the desired channel.
  A double tap uses the first paused channel in view. Automix uses 1 and 2.
- Tap **Waveform** for the performance screen. The whole-track strip appears when
  space allows. Tap the strip to seek. Open **Mixer** or tap a row's channel
  number to see the pads, tempo faders, EQ and crossfader. **FX** opens
  the effects. Hot cue banks A and B follow the FLX10 PAGE control.

The decks reuse the desktop's control-bound parts
(`crates/app/ui/controls.slint` and `deck.slint`): play, cue, SYNC,
headphone cue, hot cues in banks A and B, beat loop, beat jump and loop
roll pads, the loop unit, the tempo fader with key lock and the phrase
counter. Hot cues are kept between launches in `tablet-cues.json` in the
config folder; beat grids are kept with the analysis. The screen stays
awake while the app is open, and the sound comes back after a call.
The mixer shows all four channel faders, meters and headphone cue buttons
in 3, 1, 2, 4 order. The outer gain, EQ and filter columns follow
the selected left and right decks. The crossfader remains shared.
The browser has sortable headers, **Include subfolders** and a folder
and playlist tree. A third tap on a column restores the original order.
Tap **Queue** to show or hide Automix and **+ Add** to queue the selected
song. Hiding the queue keeps the mix running. FX has
each deck's three effects under it as cards, and the Beat FX and both
decks' Color FX under the mixer. A Pad FX page on the pads plays an effect
while a pad is held. A temporary dial shows the current value when you
adjust trim, EQ, Color FX, beat effects or channel effects using touch or
a mapped controller. It disappears about 1.35 seconds after a change.
On iPad, automatic stem downloads on load are disabled. **+ HQ** on
the Stems page requests high-quality separation and may download a large
model the first time. The iOS downloader uses platform TLS and verifies
the expected SHA-256. Ordinary local playback works without that model.
NI STEM files use their embedded stems.
Automix is the desktop's own (`crates/app/src/automix.rs`, shared as
it is), in the side panel. It keeps mixing while the app is in the
background.
Waveforms default to **3-Band** with blue lows, orange mids and white
highs. Open **Color** to choose either RGB palette or Mono. The tablet
remembers the selection between launches.

**Settings → Master Tempo / Key Lock** defaults to **All on**. This keeps
pitch steady while BPM changes. Tap the key in two-channel Waveform or
the padlock on a Mixer deck to change one player. Each player remembers
its setting across launches.

**Settings → Audio Output** shows the active device. **Auto** follows
iPadOS. **iPad Speakers** requests the built-in stereo output for the
master mix. The [speaker override](https://developer.apple.com/documentation/avfaudio/avaudiosession/portoverride/speaker)
is temporary and iPadOS may change the route when an accessory changes.
Check the **Active** line. Return to **Auto** to use a USB interface.
Separate headphone monitoring requires a multichannel route. FR-OS
retains USB pair assignments when the speakers are selected.

The Settings screen shows the output iPadOS plays
through and its channels, the master's and the headphones' channel pairs
(1-2 and 3-4 on a controller's own sound card, at first) and the buffer
size. High-quality stems are made only when asked for (+ HQ), on the GPU
through wgpu (Core ML is used on Macs only).

Your Mac's library comes along in its backups. The desktop app backs the
library up once a day (Settings › Library › Backups); put that backup
folder on the SD card with your music, or in iCloud Drive inside your
music folder. When the iPad reads the music folder, it looks for the
newest `.opendjbackup` in it (three folders deep) or in openDJ's own
folder, copies the library out of it (`tablet-library.sqlite` in the
config folder) and lists it: the tree gets the Mac's crates, playlists,
smart lists and imported lists above the folders, and the tracks bring
their beat grids, keys, hot cues, loops and phrases. Tracks are matched to
the iPad's files by the end of their path, so the card's `Collection`
folder can be iCloud's `DB`. The library is read-only on the iPad; hot
cues set there are kept in `tablet-cues.json` and win over the Mac's. The
refresh button by Library reads the newest backup again (`src/shared.rs`).

Bundled MIDI mappings cover the **[Numark NS6II](../../docs/ns6ii-ipad.md)**,
**[Pioneer DDJ-FLX10](../../docs/flx10-ipad.md)**, **Pioneer DDJ-FLX4**
and **Allen & Heath Xone:K2**. The FLX10's layer buttons select the same
channels as the touch selectors. Its MIDI mapping is experimental. The
tablet build does not include jog LCD image output over HID. Physical
MIDI access, cue isolation, audio routes, sustained four-deck performance
and stem throughput need validation on an actual iPad and controller.
The mappings' browse knobs
and LOAD buttons pick and load tracks. Add another by listing its files in
`controllers.txt` (the device files version 2 mappings name are all
bundled). The CONTROLLER pill opens a menu of the MIDI devices the iPad
sees, the mapping each runs (or why it doesn't), and Reload mappings.

Left out on purpose: changing the library (crates, playlists, grids)
on the iPad, history, recording, add-ons, the plugin host and HID controllers.

Keep this demo for personal use. The upstream tablet project flags
licensing concerns with App Store distribution of GPL and Mixxx code.
Retain the upstream licenses and notices. No public distribution or
external beta is part of this build.

## Try it on the desktop

```sh
OPENDJ_MUSIC=~/Music/some-folder cargo run --locked -p opendj-tablet
```

For a silent test on Linux, set `OPENDJ_NO_AUDIO=1`,
`FROS_TABLET_NO_MIDI=1` and `FROS_TABLET_OFFLINE=1` to skip the sound
device, controller discovery and stem model setup. Start two tracks in
[2 CH](../../docs/screenshots/tablet-12.png), select
[4 CH](../../docs/screenshots/tablet.png) and load two more. Check that
all meters move, then switch back while the other two continue playing.
On the Ubuntu development host, run `bash crates/tablet/test-stack.sh`
from the workspace root after building the tablet client. It uses Xvfb,
xdotool and xwd to check all five zoom levels on a paused track and
verify that all four waveforms advance when playing.

## Put it on an iPad

On a Mac with Xcode, an Apple ID (with signing access) and the iPad plugged in:

```sh
# Install Rust with rustup first. The practice synthesizer needs Python 3.9+.
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
brew install xcodegen
cd crates/tablet/ios
xcodegen
open openDJ.xcodeproj
```

In Xcode: pick the **openDJ** target › **Signing & Capabilities** › your
**Team**, choose the iPad as the run destination, and press **Run**. The
first build takes a while (Skia and the engine). On the iPad, allow the
developer in **Settings › General › VPN & Device Management** and turn on
**Settings › Privacy & Security › Developer Mode** if asked.

After pulling changes to `ios/project.yml` (or `ios/Assets.xcassets`), run
`xcodegen` again in `crates/tablet/ios`, then **Run**.

## Simulator and internal builds

Use XcodeGen after editing the project source. The app target is
**openDJ**, the display name is **FR-OS**, and the deployment target
is iPadOS 16. From the repository root, build a separate preview with

```sh
cd crates/tablet/ios
xcodegen generate
xcodebuild -project openDJ.xcodeproj -scheme openDJ -configuration Release \
  -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath "$HOME/Library/Caches/FROS-build/Preview" \
  ARCHS=arm64 ONLY_ACTIVE_ARCH=YES CODE_SIGNING_ALLOWED=NO \
  PRODUCT_BUNDLE_IDENTIFIER=local.fundravers.fros.preview \
  FROS_CARGO_DIR="$HOME/Library/Caches/FROS-build/cargo" \
  CARGO_BUILD_JOBS=4 CARGO_PROFILE_RELEASE_DEBUG=0 \
  CARGO_PROFILE_RELEASE_OPT_LEVEL=1 CARGO_PROFILE_RELEASE_LTO=off build
```

Install the resulting `Preview/Build/Products/Release-iphonesimulator/openDJ.app`
with `xcrun simctl install <iPad-UDID> <app-path>`. Launch with
`xcrun simctl launch <iPad-UDID> local.fundravers.fros.preview`.
Use an empty preview container for the practice run. Prefix the launch
command with `SIMCTL_CHILD_FROS_SIM_CHECK=1 SIMCTL_CHILD_FROS_TABLET_OFFLINE=1 SIMCTL_CHILD_FROS_TABLET_NO_MIDI=1`
and add `--console` after `launch` to run the Simulator-only check. It
starts the bundled tracks at low level and logs UI and render intervals, position
changes, and engine overloads while switching panels. Also set
`SIMCTL_CHILD_FROS_SIM_CONTROLS=1` to then exercise a live four-beat
loop, effect readout, both scrub gestures, Source and Settings on the
bundled set. This mode is compiled only into the Simulator build.

For the account owner's private TestFlight build, the iOS app record
uses the explicit Apple bundle identifier `FR-OS`. Sign in to Xcode and supply
`TEAM_ID` and a fresh numeric `BUILD_NUMBER` in the local environment.
For API authentication also set `ASC_KEY_ID` and `ASC_ISSUER_ID`.
Keep the API key outside this checkout in
`~/.appstoreconnect/private_keys/AuthKey_<key-id>.p8` or set `ASC_KEY_PATH`.
From `crates/tablet/ios`, run `./internal-testflight.bash --archive` to
produce a signed archive or `./internal-testflight.bash --upload` to archive
and upload with Apple's internal-only flag. Verify processing and internal
tester access in App Store Connect. Neither command submits for review.

Version 0.8.0 build 2 reached **Testing** in the internal group on
December 16, 2026. In TestFlight, open **FR-OS** and tap **Update**
if build 1 is installed. Use a new build number for later uploads.
If automatic distribution is off, open the
internal group's **Builds** tab and use **+** to assign the processed
build. See [Apple's internal testing instructions](https://developer.apple.com/help/app-store-connect/test-a-beta-version/add-internal-testers).

### First hardware checks

1. Start with the speakers low, play all four practice tracks and switch
   views. Check the edges of the waveforms and Quantize controls.
2. Set a hot cue, relaunch and recall it. Load a local track, then check
   that a playing deck rejects replacement.
3. Connect one powered controller at a time. Check deck layers, jogs,
   pads and LEDs. Verify master and headphone cue separately at low level
   before connecting to a PA. Repeat after reconnecting the USB cable.
4. Check the external music folder after a relaunch. Run a longer set
   while watching for audio gaps, heat and interruptions.

## Music

Tap **Source → Choose folder**, then select a folder in iCloud Drive,
On My iPad or a USB drive. For a rekordbox export choose the drive root
containing both **PIONEER** and **Contents**. See the [USB and playlist
guide](../../docs/ipad-usb.md) for supported formats and reconnect steps.
FR-OS remembers the selected folder when permitted and reads subfolders.
Tracks in iCloud Drive that aren't on the iPad yet show **iCloud** as their
length and download in the background; they load once they're here. Pick
a smaller folder if the iPad is short of space.

Or copy tracks into **Files › On My iPad › FR-OS** (from a Mac: Finder ›
the iPad › Files › FR-OS), then press **Rescan**.

## Controllers and audio

Plug the DDJ-FLX4 into the iPad's USB-C port (through a hub with power if
the iPad can't power it). It is class compliant: the iPad uses it as its
sound card, and openDJ finds its MIDI within a few seconds. With its four
output channels the master plays on 1-2 (the FLX4's master out) and the
headphones on 3-4; openDJ follows when it is plugged in or out, and the
Settings button at the top shows the routing. Without it, only the master plays
(on the iPad's speakers or whatever is connected).

For the FLX10 or NS6II, connect power and USB, then check **CONTROLLER** for the
mapping and **Settings** for the available outputs. Check the master and
headphone pairs separately at low volume before mixing. MIDI detection
alone does not confirm multichannel audio support.

The Xone:K2 is MIDI only: use it with the FLX4 or another sound card
through a USB hub. Set it to its factory settings (Latching Layers off,
MIDI channel 15). On the desktop, `OPENDJ_CHANNELS=4` tries the
four-channel routing.

## Known gaps

- The iPad target excludes iPhone.
- Android would reuse this crate; it needs Android MIDI, an APK build and
  the Storage Access Framework.

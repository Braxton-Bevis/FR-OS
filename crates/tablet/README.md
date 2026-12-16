# FR-OS on iPhone and iPad

This standalone client runs openDJ on iPhone and iPad in landscape. It does not need a PC
after installation. It opens in **2 CH** with two equal-height channels
stacked vertically. Tap **4 CH** to see four equal rows in numerical order.
Switching the view keeps all four transports running.

See the [performance notes](../../PERFORMANCE.md), [build 9 layout previews](../../docs/screenshots/ipad/build-9) and
[build 3 Simulator screenshots](../../docs/screenshots/ipad/build-3). iPad requests
a 512-frame buffer by default. Change it in **MENU → Audio Output**.

For USB preparation, open **SOURCE → DJ USB**. The [DJ USB guide](../../docs/dj-usb.md)
covers local analysis, preparing copied songs automatically, choosing a destination,
and verifying a backup or export before taking it to the booth.

## First session

Accept the internal invitation and open **TestFlight → FR-OS → Install**
or **Update** on the device. FR-OS opens without sample music. Connect
your drive, tap **SOURCE → USB 1 → Choose USB 1 in Files** and choose
its root. Repeat with **USB 2** for a second drive. You can also copy audio into **Files → On My iPhone or On My iPad → FR-OS**.

FR-OS starts on **Waveform**. The layout follows the [XDJ-RX3
display and browsing workflow](https://downloads.support.alphatheta.com/manuals/XDJ_RX3_DRI1702C_manual.pdf#page=25).
Navigation runs along the top. The touch transports sit below the two
players. Open **MENU** for audio, crossfader and tempo settings.

- Tap the elapsed or remaining time to switch modes. Drag the large
  waveform left to move forward or right to rewind. Tap or drag the small
  track overview to jump to a position. Playback continues during both
  gestures. Orange shading and markers show the active loop. Seeking outside it exits the loop.
- Tap the bar count to open Beat Jump. Tap the jump size to cycle through
  steps. The counter counts down to the next stored cue, then forward when
  there is no upcoming cue. Tap **QUANTIZE** to toggle snapping.
- Tap **ZOOM** for 1, 2, 4, 8 or 16 bars. Tap the desired waveform before
  opening **GRID**. Move the grid earlier or later, align it to the
  playhead or lock it. These adjustments do not write to the USB export.
- Tap **STATUS** to show eight cue pads per player. Tap **HOT CUE**
  to switch between A–H and I–P. The two players follow their own banks.
- Tap **BEAT FX** to bring up the four shortcuts and X-Pad. Choose the
  effect or output in the right column. Swipe the X-Pad to change timing
  or depth. With FX off, a touch applies the effect only while held.
  Echo and Ping Pong have a 3/4-beat pad. Use the bin then a shortcut to
  clear it. Tap an empty slot to store the active effect for this session.
- Tap the stopwatch for a countdown or elapsed timer. The end alert is
  visual so it stays out of the master mix. **INFO** shows the loaded
  tracks and opens the controller list, rescan and color controls.

The SYNC button lights when synchronization is active. The active
loop pad lights along with IN and OUT. **SYNC** stays paired while a deck pauses. The follower returns to the
grid on resume or after a jog, scratch or scrub. It can take a few beats
to settle. Tap SYNC off to keep a deliberate offset. The engine needs an
accurate beat grid on each track. Changing tracks can change the leader.

**SOURCE** lists both USB slots and the local iPad library. Select a row
and press **Use** or its arrow. Its name and number appear on the player.
The USB keys beside **SORT** switch libraries without replacing loaded
tracks. During a session each library retains its category, selection,
search and sort order. See [the USB guide](../../docs/ipad-usb.md).
**FOLDER** includes recognized USB playlists and physical folders.
**RESCAN** refreshes the list. The app tries to reopen the saved folders
on reconnect. To browse a paired computer, tap **SOURCE → Library Link → Computer** and enter the private LAN address and pairing code from the [Windows companion](../../tools/library-link/README.md). Select a file, tap **Copy track**, then tap a deck's **LOAD** button. The TIDAL and SoundCloud tabs open each provider's search and discovery pages. See [Library Link and catalog search](../../docs/ipad-streaming.md).

Loading into a playing deck is allowed by default only at zero on that
channel’s volume fader. To require a paused deck, set **MENU → Load on
a playing deck → Never**. The master volume and the crossfader do not
qualify. An accepted song starts paused. The browser returns to Waveform
when the replacement reaches the deck.

- Tap the lower **DECK** number to switch 1/3 or 2/4. In **4 CH**, tap
  a waveform to choose that side's active player. A green dot shows playback.
- **BROWSE** opens the full track table. Select a song to show **LOAD**
  for the two active players. A double tap prefers a paused deck. Tap
  **WAVEFORM** at the top left to return. In 4 CH, tap a deck number at
  the bottom to change which layer its LOAD button targets.
- **PLAYLIST** opens the playlist list. The rail also groups by artist,
  album, key and folder. **KEY** shows neighbouring and relative keys.
  **SEARCH** filters the current selection. Clear it with **END**.
- **MIXER** opens the faders, EQ, pads and crossfader. **FX** opens the
  per-deck effect controls. Automix uses decks 1 and 2.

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

Use **FOLDER → SUBFOLDERS** to include nested folders. In a track list,
tap **SORT** and choose **TRACK**, **ARTIST**, **BPM**, **KEY** or **TIME**.
The button shows the field and an arrow. Tap it to reopen the menu.
Choosing the same field again reverses the order. A third selection
restores the source order, as does **#** or **ORIGINAL ORDER**. Column
headings and the additional fields in **INFO** use the same ordering.
On the NS6II, **VIEW** opens or closes the list. Turn **BROWSE** to
highlight a track and press the target deck’s **LOAD** button.

**TAG LIST** shows Automix and **+ TAG** queues the selected song.
Hiding the queue keeps the mix running. FX has
each deck's three effects under it as cards, and the Beat FX and both
decks' Color FX under the mixer. A Pad FX page on the pads plays an effect
while a pad is held. A temporary dial shows the current value when you
adjust trim, EQ, Color FX, beat effects or channel effects using touch or
a mapped controller. It disappears about 1.35 seconds after a change.

Tap **SLIP** on an NS6II to enable stem controls on that side.
**FX1** switches bass and the full drum kit together. **FX2** switches
instruments and **FX3** switches vocals. **TAP** restores all parts.
A lit group means all its parts are on. **STATUS → STEMS** provides four
independent parts on the iPad. Tap **SOLO**, then a part, to isolate it.
Tap **ALL** for the original mix. Every new load clears stem mutes and
effects and restores each level to unity on that deck. Tap **SLIP** again to
restore the FX controls. Use **SHIFT + SLIP** for ordinary Slip and hold
that combination for Quantize. SLIP with a jog still adjusts the grid.
Fast separation uses Spleeter on the iPad, with a model download the
first time. It starts at the play position and runs one track at a time.
Changing songs while this mode is active prepares the new song.
**MIXER → Stems → + HQ** after the initial separation requests HTDemucs separately and may
download a large model the first time. The iOS downloader uses platform TLS and verifies
the expected SHA-256. Ordinary local playback works without that model.
NI STEM files use their embedded stems.
Automix is the desktop's own (`crates/app/src/automix.rs`, shared as
it is), in the side panel. It keeps mixing while the app is in the
background.
Waveforms default to **3-Band** with blue lows, orange mids and white
highs. Open **INFO → COLOR** to choose either RGB palette or Mono. The tablet
remembers the selection between launches.

**MENU → Master Tempo / Key Lock** defaults to **All on**. This keeps
pitch steady while BPM changes. Tap the key in two-channel Waveform or
the padlock on a Mixer deck to change one player. Each player remembers
its setting across launches.

**MENU → Audio Output** shows the active device. **Auto** follows
iPadOS. **iPad Speakers** requests the built-in stereo output for the
master mix. The [speaker override](https://developer.apple.com/documentation/avfaudio/avaudiosession/portoverride/speaker)
is temporary and iPadOS may change the route when an accessory changes.
Check the **Active** line. Return to **Auto** to use a USB interface.
Separate headphone monitoring requires a multichannel route. FR-OS
retains USB pair assignments when the speakers are selected.

The Settings screen shows the output iPadOS plays
through and its channels, the master's and the headphones' channel pairs
(1-2 and 3-4 on a controller's own sound card, at first) and the buffer
size. High-quality separation runs only on request.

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
bundled). **INFO → CONTROLLER** opens a menu of the MIDI devices the iPad
sees, the mapping each runs (or why it doesn't), and Reload mappings.

The iPad keeps imported crates and playlists read-only. The build omits
history, recording, add-ons, the plugin host and HID controllers.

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
For the optional practice run, add `FROS_PRACTICE_FIXTURES=1` to the
Simulator build command and use an empty preview container. Device
archives reject a Practice folder. Prefix the launch
command with `SIMCTL_CHILD_FROS_SIM_CHECK=1 SIMCTL_CHILD_FROS_TABLET_OFFLINE=1 SIMCTL_CHILD_FROS_TABLET_NO_MIDI=1`
and add `--console` after `launch` to run the Simulator-only check. It
starts the bundled tracks at low level and logs UI and render intervals, position
changes, and engine overloads while switching panels. Also set
`SIMCTL_CHILD_FROS_SIM_CONTROLS=1` to then exercise a live four-beat
loop, X-Pad, effect readout, both scrub gestures, Source, Key, SYNC
and Settings on the bundled set. This mode is compiled only into the Simulator build.

See the [public release assessment](../../docs/ios-public-release.md) for the separate licensing and distribution considerations.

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

Version 0.8.0 build 8 reached **Testing** in the internal group on
December 16, 2026. In TestFlight, open **FR-OS** and tap **Update**
if an older build is installed. Use a new build number for later uploads.
If automatic distribution is off, open the
internal group's **Builds** tab and use **+** to assign the processed
build. See [Apple's internal testing instructions](https://developer.apple.com/help/app-store-connect/test-a-beta-version/add-internal-testers).

### First hardware checks

1. Start with the speakers low, load your own tracks and switch between
   two and four channels. Check the edges of the waveforms and Quantize controls.
2. Set a hot cue, relaunch and recall it. Try replacing a playing track
   with the channel fader raised, then at zero. Only the second load
   should succeed and return to Waveform with the new track paused.
   Set **MENU → Load on a playing deck → Never** and retry at zero.
   The track should keep playing and the browser should stay open.
3. Connect one powered controller at a time. Check deck layers, jogs,
   pads and LEDs. Verify master and headphone cue separately at low level
   before connecting to a PA. Repeat after reconnecting the USB cable.
4. Check the external music folder after a relaunch. Run a longer set
   while watching for audio gaps, heat and interruptions.

## Music

Open **SOURCE**, select an empty USB slot and tap **Choose USB 1 in Files**
or **Choose USB 2 in Files**. Pick a folder in iCloud Drive, On My iPad
or a USB drive. For a rekordbox export choose the drive root
containing both **PIONEER** and **Contents**. See the [USB and playlist
guide](../../docs/ipad-usb.md) for supported formats and reconnect steps.
FR-OS remembers both selected folders when permitted and reads subfolders.
Tracks in iCloud Drive that aren't on the iPad yet show **iCloud** as their
length and download in the background. Try loading again once the file arrives. Pick
a smaller folder if the iPad is short of space.

Or copy tracks into **Files › On My iPad › FR-OS** (from a Mac: Finder ›
the iPad › Files › FR-OS), then press **Rescan**.

## Controllers and audio

Plug the DDJ-FLX4 into the iPad's USB-C port (through a hub with power if
the iPad can't power it). It is class compliant: the iPad uses it as its
sound card, and openDJ finds its MIDI within a few seconds. With its four
output channels the master plays on 1-2 (the FLX4's master out) and the
headphones on 3-4; openDJ follows when it is plugged in or out, and the
**MENU → Audio Output** panel shows the routing. Without it, only the master plays
(on the iPad's speakers or whatever is connected).

For the FLX10 or NS6II, connect power and USB, then check **INFO → CONTROLLER** for the
mapping and **MENU** for the available outputs. Check the master and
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

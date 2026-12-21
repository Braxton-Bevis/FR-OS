# FR-AZ on iPhone and iPad

## FR-AZ 1.1 • build 17

[Producer Mode](../../docs/producer-mode.md) is off by default. Choose **Menu → Producer → On** to try the keyboard, live loops, sampler and dedicated talkbox send. See the [Launchkey mappings](../../docs/producer-midi.md) and [loop guide](../../docs/producer-looper.md). The development version also adds per-deck stem diagnostics, a selectable playhead and a four-deck overview. On iPad, **Menu → Waveform → 4 Deck → Stack** restores the four scrolling rows. The on-screen piano is hidden by default. Open Setup → Playing to show it. The private [Windows laptop build](windows/README.txt) shares the deck UI and Producer engine. The single FR-AZ.exe embeds the controller files listed in `controllers.txt` and writes a copy of its notices and licenses to `%APPDATA%\FR-AZ\Notices`. No adjacent controller directory is required. For custom mappings point `OPENDJ_CONTROLLERS` at a trusted folder.

## Build 16 baseline

FR-AZ 1.0.1 (16) runs openDJ on iPhone and iPad in landscape. Local playback
works without a PC. The **2 CH** view opens with two equal-height channels
stacked vertically. Tap **4 CH** to see four equal rows in numerical order.
Switching the view keeps all four transports running.

See the [performance notes](../../PERFORMANCE.md), [build 9 layout previews](../../docs/screenshots/ipad/build-9) and
[build 3 Simulator screenshots](../../docs/screenshots/ipad/build-3). iPad requests
a 512-frame buffer by default. Change it in **MENU → Audio & decks → Audio Output**.

For USB preparation, open **SOURCE → DJ USB**. The [DJ USB guide](../../docs/dj-usb.md)
covers local analysis, preparing copied songs automatically, choosing a destination,
and verifying a backup or export before taking it to the booth.

Version 1.0 used the name FR-OS. The app keeps the same bundle ID, existing
documents, drive bookmarks and the portable USB path `FR-OS/library.json`.
The new name appears on the Home Screen and in exported playlist names.

## First session

Open FR-AZ once so its folder appears in Files. The installed app
starts without sample music. Bring your own audio in either of these ways.

- In Files, open **On My iPhone** or **On My iPad** and copy tracks into **FR-AZ**.
  Tap the local library in **SOURCE**, then **INFO → RESCAN** if needed.
- Connect a drive and tap an empty **USB 1** or **USB 2** row in **SOURCE**.
  If a drive notice appears first, tap **Connect USB 1** or **Connect USB 2**.
  Choose the top folder in Files. For a rekordbox export, include both
  **PIONEER** and **Contents**. Wait for the scan, then tap a track in
  **BROWSE** and choose the destination **LOAD** button.

FR-AZ starts on **Waveform**. The layout follows the [XDJ-RX3
display and browsing workflow](https://downloads.support.alphatheta.com/manuals/XDJ_RX3_DRI1702C_manual.pdf#page=25).
Navigation runs along the top. The touch transports sit below the two
players. **MENU → Audio & decks** contains output routing, crossfader,
tempo and loading settings. **MENU → Waveform** controls display colors.
**MENU → Privacy** explains local files, network access and data removal.

- Tap the elapsed or remaining time to switch modes. Drag the large
  waveform left to move forward or right to rewind. Tap or drag the small
  track overview to jump to a position. Playback continues during both
  gestures. Orange shading and markers show the active loop. Seeking outside
  it exits the loop. On the NS6II, the strip above the jog also searches during
  playback without Shift. Stop moving for about 100 ms to play from that point.
  Searching on a paused deck leaves it paused.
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
- Enable **Settings → Waveform → Set timer → Show** and tap the clock for a countdown or stopwatch. The end alert is
  visual so it stays out of the master mix. **INFO** shows the loaded
  tracks and opens the controller list, rescan and color controls.

The SYNC button lights when synchronization is active. **SYNC** stays paired
while a deck pauses. The follower returns to the grid on resume or after a jog,
scratch or scrub. It can take a few beats to settle. Press a lit SYNC key
on the screen, NS6II or DDJ-FLX10 to switch it off. If both decks were
linked together, switching either off releases the pair. The matched tempo
can remain until you move a tempo fader. The engine needs an accurate beat grid on each track.
Changing tracks can change the leader.

On the NS6II, the first two **LOOP** pages and the default **AUTO** page
use pads 7 and 8 for 4 and 8 beats. Hold **Shift** for 16 and 32 beats.
The active pad lights green, including after Shift is released. Tap the
same length again to exit. In LOOP, pads 5 and 6 set in and out points.
**Shift + 5** toggles reloop and **Shift + 6** retriggers the loop.
Parameter changes the range in AUTO. Return to the 1/16-beat starting
size for the shifted shortcuts. See the [NS6II guide](../../docs/ns6ii-ipad.md)
for saved loops, rolls and other pages.

## Sources and loading

**SOURCE** lists two USB slots and the local library. Tap a USB slot
to browse. Tap **Info** on its right to inspect the song and playlist counts
without switching, then use **Change USB** to assign another folder.
**Selected** marks the active browser source. **Ready** means an available
alternative. The USB keys beside **SORT** switch libraries without replacing
loaded tracks. Each source keeps its category, selection, search and sort
order during the session.

The slots show generic USB numbers. Only Files can grant
folder access. When available, FR-AZ remembers the folder and drive identity.
**Temporary access** means you will need to choose the folder again next time.
An **Offline** slot remains assigned. Reconnecting the active drive triggers
a rescan in place. For another saved drive, choose **Use USB** or dismiss
the notice to keep the current library. Use **Retry USB** if a saved folder
is temporarily unavailable. If the system omits a drive notice, open **SOURCE**
manually. Keep a drive connected while using its tracks or writing an export.

**FOLDER** shows modern and legacy rekordbox playlists and physical folders with matching songs. **Show empty** reveals empty branches. Turn on **Load MP3s** at the top of SOURCE or Browse to include loose MP3 files for that slot. Use
**RESCAN** after adding music. The [USB guide](../../docs/ipad-usb.md)
covers database formats and playlist order. Use the build 11 buttons above
when older screenshots or instructions differ.

To browse a paired computer, tap **SOURCE → Library Link → Computer** and
enter the private LAN address and pairing code from the
[Windows companion](../../tools/library-link/README.md). Select an existing
file, tap **Copy track**, then tap a deck's **LOAD** button. Pause all decks
before opening TIDAL or SoundCloud. These tabs open provider websites for
discovery and listening. They cannot send catalog tracks to a deck. Use
**My audio** for a direct HTTPS file link you have permission to play.
See [Library Link and catalog search](../../docs/ipad-streaming.md).

Loading into a playing deck is allowed by default only at zero on that
channel’s volume fader. To require a paused deck, set **Never** under **MENU →
Audio & decks → Load on a playing deck**. On small screens the label reads
**Load during play / Channel fader**. Only the channel fader qualifies. An accepted song starts paused. The browser returns to Waveform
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

On **Waveform → Status**, show the deck’s **Hot Cue** pads and tap **Smart Cues**.
You can tap as soon as a file loads. The button waits for waveform analysis.
Tap again during analysis to cancel. Suggestions snap to bars and use A for
the start, B for the end of the intro, C for the first full section, D for
the build, E for the drop, F for the break, G for a second drop and H for
the outro. Missing or duplicate sections can leave pads empty. Placement
depends on the beat grid and the structure the app can detect.

**Cues Exist** means the entire track was skipped. A single hot cue or saved
pad loop in either bank protects it. Memory points stay intact. **Check USB**
means the exported cue data could not be verified. **Clear Smart** removes
only the suggestions. Unloading the track also clears them. Smart Cues never
writes to the drive, changes the export, or saves suggestions to the app.

Manual hot cues persist between launches in the config folder’s `tablet-cues.json`.
The app keeps beat grids with the analysis. Both the touch controls and
MIDI mappings use the same transport, headphone cue, beat jump, loop and
key lock controls. The mixer shows all four channel
faders, meters and headphone cue buttons in 3, 1, 2, 4 order. The outer gain,
EQ and filter columns follow the selected left and right decks. The crossfader
remains shared.

Use **FOLDER → SUBFOLDERS** to include nested folders. In a track list,
tap **SORT** and choose **TRACK**, **ARTIST**, **BPM**, **KEY** or **TIME**.
The button shows the field and an arrow. Tap it to reopen the menu.
Choosing the same field again reverses the order. A third selection
restores the source order, as does **#** or **ORIGINAL ORDER**. Column
headings and the additional fields in **INFO** use the same ordering.
On the NS6II, **VIEW** opens or closes the list. Turn **BROWSE** to
highlight a track and press the target deck’s **LOAD** button.

**TAG LIST** shows Automix and **+ TAG** queues the selected song.
Hiding the queue keeps the mix running. Automix shares the desktop
implementation in `crates/app/src/automix.rs` and can run in the background.

## Effects, stems and waveforms

Open **FX** and tap a slot name to open **Choose Effect**. The centered
picker highlights the current selection. Choose an effect, **Clear slot**
or **Cancel**. The side arrows step through choices. On phones the deck
cards follow the active deck. The middle section has Beat FX and Color FX.
Tap a Color FX name to choose from eight options. FR-AZ remembers the
three slot selections for each deck, including empty slots. The live on/off
state and knob positions reset on relaunch. Hold a pad on the Pad FX page
for a temporary effect.

**Phaser** starts in FX1 with a 16-beat cycle, **Reverb** in FX2 and **Gate** in FX3. They start switched off. Tap a slot name to choose a different effect, including Sweep. The Sweep knob leaves the
signal dry at center. Turning left gates quieter sounds and turning right
narrows the frequency band. **Level** sets the effect strength. The live
dial shows **Gate**, **Dry** or **Band** as you turn the knob. It also
appears for changes to trim, EQ, Color FX, beat effects and deck effects
from touch or a mapped controller.

On an NS6II the three FX buttons control stems directly. The capacitive knobs still operate effects in Touch FX or Touch All mode.
**FX1** switches bass and the full drum kit together. **FX2** switches
instruments and **FX3** switches vocals. **TAP** restores all parts.
A lit group means all its parts are ready at the current position and on.
**STATUS → STEMS** provides four independent parts on screen. Tap **SOLO**, then a part, to isolate it.
Tap **ALL** for the original mix. Every new load clears stem mutes and
effects and restores each level to unity on that deck. Tap **SLIP** to prepare a track or alternate between the colored stems and original mix display. Use **SHIFT + SLIP** for Quantize and hold that combination for Slip. SLIP with a jog still adjusts the grid.

As you mute, isolate or change the level of a part, the scrolling waveform
and deck overview redraw for the selected mix, including while paused.
The waveform draws the area near the playhead first once stem audio is ready. Muting all parts gives a flat display. When ready, drums are blue, bass magenta, instruments red and vocals green. Use the per-deck view switch to see the original waveform without changing audio. Library previews
represent the track, independent of the deck’s stem mix.

On iPhone, iPad and Windows, press **SLIP** on the NS6II, open **STATUS →
STEMS** or select a deck's **Vox** or **Mids** in Talkbox. Choose
**DOWNLOAD** on Wi-Fi if prompted. Cancel leaves the song untouched.
Tap the waiting area to try again.

**Fast** is the default, including after upgrading from an HQ-only build.
It uses Spleeter to separate drums, bass, instruments and vocals locally,
starting near the playhead. Windows downloads the CPU model (79 MB).
iPhone and iPad use Core ML (73 MB) and may need the CPU model as a
fallback. The model stays on the device. Each newly loaded track gets
fresh Fast stems when requested. Seeking beyond the prepared section
can bring back the full mix while preparation catches up.

To try **HQ**, open **MENU → Stems**, change the profile and reload the
track. Select **DOWNLOAD + HQ** on first use. Both players use HTDemucs
(84 MB). iOS also uses a separate vocal model (456 MB). On iOS, **Auto** selects **Studio**
on devices with at least 10 GiB of physical memory and **HQ** elsewhere.
Studio adds vocal cleanup while preserving the two rhythm estimates.
Select **CPU** for the backing if you want to compare a problematic song
with the automatic Metal result. Changes apply on the next track load.
Each deck keeps the method it loaded with. Fast bypasses saved HQ audio
without deleting it.

In HQ, select **Whole track** to wait until the entire song is ready before the
stem buttons light. In the default **Cue first** mode, keep the app open
and leave the deck paused at the cue while FR-AZ prepares
that section first. As soon as the controls light, use the stem buttons to
mute or solo parts. **HQ 12s** means twelve seconds are prepared ahead.
Amber warns that fewer than four seconds remain. If you seek or play past
the prepared section, the original mix can return until the new section
is ready. Muting all parts keeps the deck silent. The first request
doesn't schedule a delayed mute.

Wait for **READY** on the player before relying on isolation throughout a set.
Short clips and songs with limited memory can still require full-track prep.
**SLIP** toggles the display while preserving the mix. A new track starts unmuted.
Completed HQ separations load from the cache. NI STEM files keep their
embedded parts. A failed job offers a retry and leaves the mix intact.

The app downloads Kim Vocal 2 from Hugging Face, and Spleeter, HTDemucs and optional
Beat This! analysis models from openDJ releases on GitHub. Downloads are
checked against pinned SHA-256 digests. Music stays on device during
analysis. Ordinary local playback works without these models.
Large iPads use shorter waveform peaks in two-deck view. Waveforms span
the same width and the zoom controls still set the number of bars shown.
See [the isolation test notes](../../docs/stems-testflight.md).

Use **MENU → Waveform** or **INFO → COLOR** to apply one of nine looks to
decks, overviews and track previews. The selection persists between launches.

| Style | Palettes |
| --- | --- |
| RGB | Warm, Spectrum, Neon |
| 3-BAND | Classic (default), RGB bands, Glacier |
| MONO | Lilac, Blue, Silver |

## Audio and controls

**MENU → Audio & decks → Master Tempo / Key Lock** defaults to **All on**. This keeps
pitch steady while BPM changes. Tap the key in two-channel Waveform or
the padlock on a Mixer deck to change one player. Each player remembers
its setting across launches.

**MENU → Audio & decks → Audio Output** shows the active device. **Auto** follows
the system audio route. **iPad Speakers** or **Device speaker** requests the
built-in stereo output for the master mix. The [speaker override](https://developer.apple.com/documentation/avfaudio/avaudiosession/portoverride/speaker)
is temporary and iPadOS may change the route when an accessory changes.
Check the **Active** line. Return to **Auto** to use a USB interface.
Separate headphone monitoring requires a multichannel route. FR-AZ
retains USB pair assignments when the speakers are selected.

The same screen lets you set the master and headphone channel pairs,
buffer size, crossfader behavior, tempo slider direction and pitch range.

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
Retain the upstream licenses and notices. A private TestFlight build is separate
from any App Store submission.

## Try it on the desktop

```sh
OPENDJ_MUSIC=~/Music/some-folder cargo run --locked -p opendj-tablet
```

For a silent test on Linux, set `OPENDJ_NO_AUDIO=1`,
`FROS_TABLET_NO_MIDI=1` and `FROS_TABLET_OFFLINE=1` to skip the sound
device, controller discovery and model downloads. Start two tracks in
[2 CH](../../docs/screenshots/tablet-12.png), select
[4 CH](../../docs/screenshots/tablet.png) and load two more. Check that
all meters move, then switch back while the other two continue playing.
On the Ubuntu development host, run `bash crates/tablet/test-stack.sh`
from the workspace root after building the tablet client. It uses Xvfb,
xdotool and xwd to check all five zoom levels on a paused track and
verify that all four waveforms advance when playing.

## Put it on an iPhone or iPad

On a Mac with Xcode, an Apple ID (with signing access) and the device plugged in.

```sh
# Install Rust with rustup first. The practice synthesizer needs Python 3.9+.
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
brew install xcodegen
cd crates/tablet/ios
xcodegen
open openDJ.xcodeproj
```

In Xcode: pick the **openDJ** target › **Signing & Capabilities** › your
**Team**, choose the connected device as the run destination, and press **Run**. The
first build takes a while (Skia and the engine). On the device, allow the
developer in **Settings › General › VPN & Device Management** and turn on
**Settings › Privacy & Security › Developer Mode** if asked.

After pulling changes to `ios/project.yml` (or `ios/Assets.xcassets`), run
`xcodegen` again in `crates/tablet/ios`, then **Run**.

## Simulator and internal builds

Use XcodeGen after editing the project source. The app target is
**openDJ**, the display name is **FR-AZ**, and the deployment target
is iOS and iPadOS 16. From the repository root, build a separate preview with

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

In TestFlight, open **FR-AZ**, check the build number and tap **Update**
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
   Set **MENU → Audio & decks → Load on a playing deck → Never** and retry at zero.
   The track should keep playing and the browser should stay open.
3. Connect one powered controller at a time. Check deck layers, jogs,
   pads and LEDs. Verify master and headphone cue separately at low level
   before connecting to a PA. Repeat after reconnecting the USB cable.
4. Reconnect each of two drives separately after relaunch. Check the label
   and playlists of each, then verify each keeps its own sort during the session. Try a fresh
   folder grant and an unavailable drive with the other library active.
5. Scrub a synced track with touch and the NS6II strip, then check release,
   pause and cue. Try all four LOOP lengths. Isolate vocals while paused and
   during playback. Check the scrolling and overview waveforms, restore the
   full mix, then load another track and check for stale parts or colors.
6. Change a bottom-row effect on iPhone and iPad, then reopen the app and
   check that the selection persisted. Verify the Sweep center and both
   directions. Run a longer set while watching for gaps, heat and interruptions.

## External devices and limitations

For USB, iCloud Drive or a folder under **On My iPhone** or **On My iPad**,
follow [Sources and loading](#sources-and-loading). Tracks still in iCloud Drive
show **iCloud** as their length. Let the download finish before retrying.
Select a smaller folder if free space is limited.

With a DDJ-FLX4, DDJ-FLX10 or NS6II, connect power and a USB data cable.
Use a powered hub if needed. Check **INFO → CONTROLLER** for MIDI and
**MENU → Audio & decks → Audio Output** for the available outputs.
If four channels are available, start with master on 1–2 and headphones
on 3–4. Check both pairs separately at low volume. MIDI detection alone
does not confirm multichannel audio support.

For the Xone:K2 mapping, start with Latching Layers off and MIDI channel
15. Check the available system audio routes separately. On the desktop,
`OPENDJ_CHANNELS=4` requests four-channel routing.

Simulator and message replay checks cannot verify physical controller
lamps, strip timing, USB reconnection, audio isolation or sustained
performance. Validate these on the exact phone or tablet, controller
firmware, hub and storage media before a live set. Android would require
its own MIDI, storage and packaging integrations.

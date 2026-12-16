# FR-OS for tablets (iPad first)

This standalone client runs openDJ on the tablet. It does not need a PC
after installation. It opens in **2 CH** with two equal-height channels
stacked vertically. Tap **4 CH** to see four equal rows in numerical order.
Switching the view keeps all four transports running.

- Tap **1** or **3** for the first row and **2** or **4** for the second
  in two-channel mode. In four-channel mode those buttons choose the pair
  for the mixer and effects. A green dot marks each playing channel.
- Choose **1, 2, 4, 8 or 16** under **BARS** to resize the waveform view
  for every channel. Each bar uses four beats of the source track. Until
  tempo is available the display assumes 120 BPM. Zoom never seeks.
- Use **Library** to select a track and **Load** for the desired channel.
  A double tap uses the first paused channel in view. Automix uses 1 and 2.
- Tap **Expand** for taller waveforms. The whole-track strip appears when
  space allows. Tap it to seek. Open **Mixer** or tap a row's channel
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
The library includes the desktop's rail,
a tree of All Tracks and the music folder's folders, the track list, and
the side panel with Automix. A double tap loads a track on a deck that
isn't playing; + Automix puts the picked track on Automix's list. FX has
each deck's three effects under it as cards, and the Beat FX and both
decks' Color FX under the mixer. A Pad FX page on the pads plays an effect
while a pad is held.
Stems: a track has instant stems a moment after it loads, and
high-quality stems made on the iPad's GPU (or asked for with + HQ beside
the Stems pad page); NI STEM files play their own. The models are
downloaded the first time a deck needs them (`src/models.rs`). The
Stems page on the pads mutes stems, as the desktop's stem pads do.
Automix is the desktop's own (`crates/app/src/automix.rs`, shared as
it is), in the side panel. It keeps mixing while the app is in the
background.
Waveforms default to **3-Band** with blue lows, orange mids and white
highs. Open **Wave** to choose either RGB palette or Mono. The tablet
remembers the selection between launches.

The AUDIO pill opens where the sound goes: the output iPadOS plays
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

Bundled MIDI mappings cover the **Pioneer DDJ-FLX10**, **Pioneer DDJ-FLX4**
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

This build is for personal use, installed from Xcode. It is not for the
App Store: openDJ is GPL and contains Mixxx code, and the App Store's terms
conflict with the GPL.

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

On a Mac with Xcode, an Apple ID (a free one installs for 7 days, a paid
developer account for a year) and the iPad plugged in:

```sh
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

## Music

Tap **Folder** and pick the folder your music is in: in iCloud Drive, On
My iPad, or a USB drive. openDJ remembers it. Subfolders are read too.
Tracks in iCloud Drive that aren't on the iPad yet show **iCloud** as their
length and download in the background; they load once they're here. Pick
a smaller folder if the iPad is short of space.

Or copy tracks into **Files › On My iPad › openDJ** (from a Mac: Finder ›
the iPad › Files › openDJ), then press **Rescan**.

## Controllers and audio

Plug the DDJ-FLX4 into the iPad's USB-C port (through a hub with power if
the iPad can't power it). It is class compliant: the iPad uses it as its
sound card, and openDJ finds its MIDI within a few seconds. With its four
output channels the master plays on 1-2 (the FLX4's master out) and the
headphones on 3-4; openDJ follows when it is plugged in or out, and the
AUDIO pill at the top shows the routing. Without it, only the master plays
(on the iPad's speakers or whatever is connected).

For the FLX10, connect power and USB, then check **CONTROLLER** for the
mapping and **AUDIO** for the available outputs. Check the master and
headphone pairs separately at low volume before mixing. MIDI detection
alone does not confirm multichannel audio support.

The Xone:K2 is MIDI only: use it with the FLX4 or another sound card
through a USB hub. Set it to its factory settings (Latching Layers off,
MIDI channel 15). On the desktop, `OPENDJ_CHANNELS=4` tries the
four-channel routing.

## Known gaps

- No layout for iPhone yet; it runs there, cramped.
- Android would reuse this crate; it needs Android MIDI, an APK build and
  the Storage Access Framework.

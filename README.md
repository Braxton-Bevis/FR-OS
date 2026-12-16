# FR-OS · Fundravers

**Working on the iPad app from a Mac?** Start with the
[Mac agent prompt and build checklist](MAC_AGENT_PROMPT.md).
The native client lives in [crates/tablet](crates/tablet).

The Windows demo runs **four decks in one window**. The openDJ engine
runs in Ubuntu under WSL. Start in **2 CH** with two equal waveform rows.
Tap **4 CH** for all four. Select a row or use the numbered buttons above
the screen to target its deck. Each row also has its own Cue and Play controls.
When returning to two channels, decks 3 and 4 continue playing in the background.
A highlighted 4 CH label warns of hidden playback.
A separate Linux mode still supports two independent 1280×800 displays.
Keep it off a live PA until [hardware](HARDWARE.md) and
[performance](PERFORMANCE.md) qualification are complete.

**Double-click [FR-OS-NS6II.cmd](FR-OS-NS6II.cmd)** for Numark input.
Use [FR-OS-FLX10.cmd](FR-OS-FLX10.cmd) for DDJ input and short MIDI
feedback, or [FR-OS.cmd](FR-OS.cmd) for mouse and keyboard. The Windows
demo targets the laptop's Realtek speakers without changing system volume.
Use **Add USB** for a removable drive, **Choose folder** to scan a music
folder, or **Add files** to select individual songs. You can also drop
files onto the open app. **Files** hides the generated practice tracks.
Recognized removable Pioneer exports are scanned automatically at startup.

[FR-OS-Tablet.cmd](FR-OS-Tablet.cmd) previews the separate landscape
[iPad interface](crates/tablet/README.md) with practice music. This preview
uses its own controls and does not connect to the Windows controller bridge.
An iPad installation still requires a signed Xcode build.

On this laptop the project
is at `%USERPROFILE%\dev\FR-OS`. For a new installation follow
[DEVELOPMENT.md](DEVELOPMENT.md).

| [Two channels](docs/screenshots/stack-2.png) | [Four channels](docs/screenshots/stack-4.png) |
|---|---|
| [![Two rows](docs/screenshots/stack-2.png)](docs/screenshots/stack-2.png) | [![Four rows](docs/screenshots/stack-4.png)](docs/screenshots/stack-4.png) |

These screenshots show the development recordings. A normal launch
starts paused. The labeled demo material is generated locally from original
synthesis code. Both banks start with the same pair of songs. Each deck
has its own transport, cues, loops and level.

## Try a mix

1. Select **1** and press **PLAY** or Space. Select **2**, press **BROWSE**,
   select a row, then **LOAD**. Deck 1 keeps playing. Seeking on
   the overview and loading a new file are blocked on a playing deck.
2. Tap **PLAYER** below the waveforms for a [larger player view](docs/screenshots/player.png).
   Tap a channel count to return to the stack. The top-left source tile and L
   switch between 1 and 2 in two-channel mode or between layers in four-channel mode.
   Press F11 for a fullscreen deck without the file toolbar. Press Escape
   or F11 to show it again.
3. Tap the title or BPM for channel level, tempo, PFL and slip. Tap the time
   to change elapsed/remaining. Tap the tempo range to cycle through ±6,
   ±8, ±10, ±16 and Wide. The engine limits speed to the new range.
   In Player, tap the upper strip for opposite deck, master reference or phase.
   Use the wheel over a waveform or **− / +** to show 1, 2, 4, 8 or 16 bars.
   Tap the bar count to reset to four bars. Variable-tempo tracks use the
   beat length at the current playhead to estimate the visible span.
4. Tap **CUES A–H** to switch between A–H and I–P. Use a pad to set or
   recall a hot cue. **SETUP → CLEAR PAD** arms one
   deletion. CUE returns to the main cue and stops. **BEAT LOOP**,
   **KEY SHIFT** and **BEAT JUMP** replace the pads with controls for
   that tool. Tap the active tab again to restore the pads. Jumps start at
   four beats. Use ½ or 2× to adjust the size. Key shift changes pitch
   in semitones. The header retains the original key and the lower right
   shows the playing key calculated from pitch, tempo and key lock.
   TRACK is the source order in this session.
5. **SETUP** shows the audio route, overload counter, monitor and
   [virtual FLX10](CONTROLLER_SUPPORT.md). Display cycles the current
   window between monitors in borderless fullscreen. Use Fullscreen to
   return to a window. Press B to browse and Escape to go back when the
   search field does not have focus. Monitor selection is for the two-display
   Linux mode. Close the Windows player when finished.

## Browse tracks

[![Track browser](docs/screenshots/library.png)](docs/screenshots/library.png)

Press **BROWSE** or B. Tap a title to select it, then **LOAD** to replace
the paused deck. Tap the back arrow to return to performance. The bottom
strip follows the loaded deck. Use the arrow keys, wheel over a title,
side buttons or mapped encoder to navigate. Search matches titles and
artists, comments and imported legacy playlist names. Press Enter in the
search box to return focus to navigation.

- Tap **#**, **Track**, **BPM** or **Key** to sort. Tap again to reverse.
- **+ TAG** adds the selection to the [session tag list](docs/screenshots/tag-list.png)
  on both displays. **− TAG** removes it. Green titles have played.
- Green key cells indicate a harmonic match. **KEY FIT** and
  [±4 BPM](docs/screenshots/tempo-filter.png) compare against the indicated
  reference deck. Missing metadata may appear after analysis.
- Tap **PREVIEW** to audition a selection, or tap a waveform to start at
  that position. **STOP** or leaving the browser ends that side's preview.
  Both windows share one preview player. On the WSL laptop, **Stereo**
  sends preview audio to the main stereo output while all four decks are
  paused. Keep the laptop away from a live PA. A configured headphone
  route uses **Cue** instead. Physical isolation has not been verified.

This laptop has twelve original practice recordings for the demo browser.
Dropping a folder onto the launcher keeps the two startup recordings and
adds your files in place of the ten extra demos.

The browser reads audio files from folders. It does not write back to a DJ
library. Edits and history are session-only. The normal WSLg preview uses
stereo output. Isolated headphones, physical MIDI/HID, jog screens, USB
library formats, independent touch calibration, separation throughput and
appliance boot remain unverified or unfinished.

[Library screenshot](docs/screenshots/library.png) ·
[Track controls](docs/screenshots/track-info.png) ·
[Phase view](docs/screenshots/phase.png) ·
[Key shift](docs/screenshots/key-shift.png) ·
[Beat jump](docs/screenshots/beat-jump.png) ·
[Diagnostics screenshot](docs/screenshots/diagnostics.png) ·
[Architecture](ARCHITECTURE.md) · [Research](docs/fros-research.md) ·
[Library compatibility](LIBRARY_COMPATIBILITY.md) · [Roadmap](ROADMAP.md)

## Upstream openDJ

The original project description follows for attribution and reference.
Features described below pertain to the upstream application. FR-OS adds
the client in [fros](fros/), the launcher, build settings and documentation.
Preserve [LICENSE](LICENSE) and [NOTICE](NOTICE). In particular, upstream
documents additional AGPLv3 terms for builds containing mpump patterns.
Review [distribution notes](docs/fros-research.md#distribution-review)
before sharing binaries.

---

# openDJ

**Free, open-source DJ software for macOS, Linux and Windows.** Fast, easy to pick up, and built to be taken apart: add-ons, plugins, skins and scripts let you shape it into your own setup.

**[Download](https://opendj.app/download/)** · [Nightly build](https://github.com/openwave-studio/opendj/releases/tag/nightly) · [Website](https://opendj.app) · [User guide](https://opendj.app/docs/) · [Discord](https://discord.gg/Q628RYTCy) · [Discussions](https://github.com/openwave-studio/opendj/discussions)

![openDJ](docs/screenshot.jpg)

openDJ is in beta. The latest release is **v0.9.7**; v0.9.8 is next, and a nightly build comes out of `main` every night. Windows is a preview.

## What's in it

- **Decks and mixer**: two or four decks, sync, loops, pads and effects, with smooth waveforms and your own plugins.
- **Stems** on every track, ready as soon as it loads.
- **Automix** that mixes through a list for you.
- **Library** that keeps your music tidy, with Library Health to fix missing files, duplicates and tags.
- **Imports** from the DJ apps you already use, keeping your cues, grids and lists, and exports to USB for club gear.
- **Record and stream** your mixes.
- **Make it yours** with add-ons, skins, scripts and an accent color.

## Jam: play live over your mix

Any deck can become an instrument. Jam brings live music into a DJ set:

- **Instruments**: your CLAP, VST3 and Audio Unit synths, or hardware synths over MIDI, with presets, scales, chords, an arpeggiator and a step sequencer.
- **Groove Box**: a drum machine with classic kits, fills and pad controller support.
- **Sampler and looper**: trigger samples and record loops that stay in time with the mix.
- **Pure Data** patches as instruments and effects.
- Everything stays in time with the mix and plays from a keyboard, pads or your DJ controller.

See every feature on [opendj.app/features](https://opendj.app/features/), or
[make your own](https://opendj.app/make/) add-on, skin or DJ app on openDJ.

## Controllers

Over 200 controllers work as soon as they're plugged in, about 60 of them
from Pioneer DJ and AlphaTheta, plus Hercules, Numark, Reloop, Native
Instruments Traktor Kontrol, Denon DJ, Behringer, Novation, Akai and more.
Anything else can be mapped in the Controller Editor.
See the full list on [opendj.app/gear](https://opendj.app/gear/).

## Coming next

- **openDJ Studio**: a DJ-oriented DAW for making tracks, edits and sets. It opens and edits Ableton Live sets, and your recorded mixes open in it as arrangements. An early version is in the downloads.
- **openDJ Lite** for the Mac App Store.
- Skins you can share, and an iPad app.

See the [roadmap](openspec/roadmap.md) toward 1.0.

## Beta testing

openDJ is in beta, and feedback of any kind helps: bugs, ideas, or just how
it felt to use. In the app, **Settings › Help** has links to report a
problem or suggest a feature, with your version already filled in, and opens
the folder with your logs to attach. You can also
[open an issue](https://github.com/openwave-studio/opendj/issues/new/choose)
directly, or come chat on [Discord](https://discord.gg/Q628RYTCy).

What testers get:

- **Credit.** Everyone whose report or idea makes it into a release is thanked
  by name in its release notes and listed below.
- **A vote.** Give a 👍 to the
  [feature requests](https://github.com/openwave-studio/opendj/issues?q=is%3Aissue+is%3Aopen+label%3Aenhancement+sort%3Areactions-%2B1-desc)
  you want most; the most wanted are built first.
- **Your controller first.** If your controller doesn't work right,
  [tell us which one](https://github.com/openwave-studio/opendj/issues/new?template=controller.yml)
  and testers' controllers are fixed before anything else.
- **Early builds.** Test builds come out as
  [pre-releases](https://github.com/openwave-studio/opendj/releases) before
  each version. Watch the repository (Watch → Custom → Releases) to hear
  about them.

### Beta testers

Thank you to everyone who has helped test openDJ:

- *Your name here: send a report or an idea.*

## Building from source

Needs a recent stable Rust, CMake and a C++ compiler. On Linux you also need:

```sh
sudo apt install cmake libfontconfig-dev libxkbcommon-dev libasound2-dev libudev-dev libclang-dev libpipewire-0.3-dev libspa-0.2-dev libdbus-1-dev
```

Then:

```sh
cargo run --release
```

Working on openDJ? `cargo run --profile fast --bin opendj` rebuilds much faster after a change and still plays smoothly; see [CONTRIBUTING.md](CONTRIBUTING.md#building-while-you-work).

openDJ reads your `~/Music` folder. Set `OPENDJ_MUSIC=/path/to/music` to use another one.

## Thanks to Mixxx

openDJ draws on [Mixxx](https://mixxx.org) for controller compatibility and much
of its inspiration. It is a separate project, not affiliated with or endorsed by
Mixxx.

## Licence

openDJ's source is GPL-2.0-or-later. Built copies are distributed under GPL-3.0,
because the app uses [Slint](https://slint.dev). An additional permission
lets builds go out through app stores, such as openDJ Lite on the Mac App
Store, while the source stays GPL. See [LICENSE](LICENSE) and
[NOTICE](NOTICE). To report a security problem, see [SECURITY.md](SECURITY.md).

---

Built with love in Oakland, CA by [DJ Nahuel](https://opendj.app/about/).

# Choosing an engine for FR-OS

**Decision.** Use the openDJ Rust engine in a dedicated Slint application.
The most important result of this review is that both displays can bind to
the same four-deck engine without changes to its audio callback. The
[architecture decision](../ARCHITECTURE.md) describes that boundary.
Keep Mixxx as the fallback if native Linux testing exposes unacceptable
audio or controller behavior.

This review distinguishes source inspection from tests executed on the
target. See [performance](../PERFORMANCE.md) and [controller support](../CONTROLLER_SUPPORT.md)
for measured results and remaining work.

## openDJ at [b55bc7d](https://github.com/openwave-studio/opendj/tree/b55bc7db744ccd533a7cef9b8c9d5534cd45f127)

The [project site](https://opendj.app/) describes four decks, stems and
controller discovery. The checked-out [manifest](../Cargo.toml) identifies
0.9.9-dev. The upstream README cautions that the software is beta and the
Windows release is a preview. Use the Git revision to reproduce this review.

| Question | Evidence in the checkout | Consequence for FR-OS |
| --- | --- | --- |
| Can windows share playback? | [AudioEngine](../crates/engine/src/lib.rs) exposes loaded track handles, a visual position publisher and one beat clock. [Controls](../crates/engine/src/controls.rs) define four decks. [Atomic handles](../crates/control/src/lib.rs) are addressable per channel. | Keep a single owner alive even when one display changes layer. Give each display separate state for selection, browsing and scale. |
| Is a new native client feasible? | [Tablet](../crates/tablet/src/main.rs) starts the engine separately from the desktop app. The [mini player](../crates/app/src/mini_player.rs) registers a second Slint window and switches visibility. | Both precedents help. Neither already delivers two simultaneous independent performance windows. A single UI event loop still shares failure and scheduling risk. |
| How are tracks loaded? | [Loader](../crates/engine/src/loader.rs) starts playback before analysis completes, checks generation and caches results. [Engine](../crates/engine/src/engine.rs) uses bounded command and return rings. [Background jobs](../crates/engine/src/background.rs) can slow during playback. | Keep parsing, disk access and inference off the callback. Audit allocation, contention and page faults under load before booking a performance. |
| What is available for audio? | [CPAL routes and health](../crates/engine/src/output.rs) cover master, cue, booth and deck sends. A watchdog tracks overloads and lost devices. [Engine dependencies](../crates/engine/Cargo.toml) include PipeWire and ALSA on Linux, Signalsmith Stretch, Symphonia and Lofty. | Preserve EQ, effects, transport, sync and routing. Test actual device channels, effective latency, overruns and reconnects independently. A WSL audio bridge only exercises a desktop path. |
| Can two views draw accurately? | [VisualPositions](../crates/engine/src/visual.rs) extrapolates timestamped positions up to 100 ms. [Waveform](../crates/engine/src/track.rs) stores multiresolution band peaks and RMS. The [desktop renderer](../crates/waveform/src/lib.rs) shares per-track GPU data between textures. The [tablet renderer](../crates/tablet/src/wave.rs) uses CPU images. | Draw both heads at a common instant. Benchmark CPU rendering on the target before choosing the more complex wgpu interop path. |
| What can be reused on the FLX10? | [Mapping script](../res/controllers/Pioneer-DDJ-FLX10-script.js) selects deck banks and groups stems. [MIDI tests](../crates/controllers/tests/mappings.rs#L2298-L2558) check events and outputs. [HID tests](../crates/controllers/tests/hid.rs#L324-L414) synthesize jog screen data. | Keep the mapping. Explicitly route shared browser controls. A captured output packet does not demonstrate that a physical screen renders correctly. |
| Can we import a player's USB? | [openDJ's USB code](../crates/export/src/lib.rs#L618-L621) compiles its verification readers only for tests. [Desktop import](../crates/plugins/src/rekordbox/mod.rs) uses XML or a desktop database. | Start with files and retain an isolated, read-only import boundary. See [format support and FRipper v1](../LIBRARY_COMPATIBILITY.md). |

### Analysis and separation

[Baseline analysis](../crates/engine/src/analysis.rs) combines three-band
summaries, tempo estimation and adaptive beat tracking. [Beat This!](../crates/engine/src/beatthis.rs)
can refine the grid with two external model files. The DSP grid remains
available without those weights. Preserve user-edited grids.

[Separation](../crates/engine/src/separation.rs) uses the CPU for Spleeter
on Linux and Windows. [HTDemucs](../crates/separation/Cargo.toml) can use
Burn via wgpu/Vulkan or CPU. Native Windows defaults away from HTDemucs GPU
on integrated-only systems. That guard is conditional on the Rust target,
so a Linux build under WSL follows Linux behavior. AMD, Intel and NVIDIA
devices all need adapter identification and direct timing. There is no
basis here to assume CUDA, ROCm, an NPU or acceleration on a Pi. Apple Core ML
paths do not establish performance on other ARM platforms.

[The loader](../crates/engine/src/loader.rs#L620-L685) serializes fast
separation jobs on worker threads and checks whether the deck changed.
[Stem mixing](../crates/engine/src/stems.rs#L344-L437) starts with the
original audio for separated material, subtracting available muted parts.
Prepared mastered stems have a different mixing path. Four logical parts
may occupy five engine channels because drums split into kick and highs.
Combine both drum controls. Instrumental grouping on the controller must
also handle bass and other together.

Test prepared material first. For live mode, require local, verified weights
and measure first usable segment, completion time, CPU/GPU load, RAM and
dropouts. For hybrid mode, admit optional work only after measuring headroom.
Exercise rapid reloads, a seek beyond prepared data and GPU failure. No
model throughput claim follows from the existence of these backends.

### Tests inspected

- The [engine suite](../crates/engine/src/engine/tests.rs) checks post-fader
  taps against master samples, channel isolation, cueing, tempo and phase.
  [Loader tests](../crates/engine/src/loader.rs#L1191-L1286) check early
  loading, BPM recovery and cached waveform equality on a generated track.
- The [PipeWire test](../crates/engine/tests/pipewire.rs) needs a configured
  test sink and is ignored by default. The [Spleeter and HTDemucs tests](../crates/engine/src/separation.rs#L913-L1020)
  require model files and are also ignored by default.
- [Export tests](../crates/export/src/tests.rs) generate media in temporary
  directories, read it back and exercise broken inputs. Cross-checks against
  genuine exported drives and players remain necessary.

## Other candidates

| Revision | Findings | Decision |
| --- | --- | --- |
| [Mixxx 2.7-alpha, 9110e86](https://github.com/mixxxdj/mixxx/tree/9110e86d240396345ea7cd842597c1e84e6a8b18) | C++/Qt, Linux and Windows. [Startup](https://github.com/mixxxdj/mixxx/blob/9110e86d240396345ea7cd842597c1e84e6a8b18/src/main.cpp#L56-L121) injects shared services into QML or a widget main window. PortAudio, OpenGL waveforms, mixer/sync, [mixer tests](https://github.com/mixxxdj/mixxx/blob/9110e86d240396345ea7cd842597c1e84e6a8b18/src/test/enginemixertest.cpp) and [legacy rekordbox ingestion](https://github.com/mixxxdj/mixxx/blob/9110e86d240396345ea7cd842597c1e84e6a8b18/src/library/rekordbox/rekordboxfeature.cpp) are strong assets. [Stem tests](https://github.com/mixxxdj/mixxx/blob/9110e86d240396345ea7cd842597c1e84e6a8b18/src/test/stemtest.cpp) exercise prepared multistream files. | Strongest fallback for a mature native audio application. No bundled FLX10 map or live Demucs implementation identified in the reviewed tree. Splitting the skin and adding these capabilities would increase the initial work. GPL-2.0-or-later. |
| [BiteDJ 1.0-6, 336dbcb](https://github.com/TeamDeckshark/bitedj/tree/336dbcb02ba09a2cdc73dcd35cf9059aa241436c) | Linux appliance fork of Mixxx with a single Qt shell, inherited mixer, OpenGL rendering and legacy export readers. [Layer tests](https://github.com/TeamDeckshark/bitedj/blob/336dbcb02ba09a2cdc73dcd35cf9059aa241436c/src/test/decklayer_test.cpp) cover side mapping and held controls. [CMake](https://github.com/TeamDeckshark/bitedj/blob/336dbcb02ba09a2cdc73dcd35cf9059aa241436c/CMakeLists.txt#L60-L66) rejects WSL. | Use the layer tests and appliance workflow as references. Windows development constraints and no identified native FLX10 or live separation path weigh against adopting it here. GPL-2.0-or-later. |
| [libdjinterop 0.28.0, d61727c](https://github.com/xsco/libdjinterop/tree/d61727c5a3369f79d11b70afba6c925ddeb7f54c) | C++ library for DJ databases, including Engine DJ. [Experimental OneLibrary reading](https://github.com/xsco/libdjinterop/blob/d61727c5a3369f79d11b70afba6c925ddeb7f54c/include/djinterop/onelibrary/onelibrary.hpp) requires SQLCipher and an authorized passphrase. No legacy DeviceSQL/ANLZ path identified. | Consider an optional import helper later. It provides no audio engine, display, stem separator or controller mapping. LGPL-3.0-or-later. |

## Interface research

The [CDJ-3000](https://www.pioneerdj.com/product-images/1987/fd3058e7-9696-46c0-b0b2-1eb7306111c2/CDJ-3000_top.webp),
[CDJ-3000X](https://assets.alphatheta.com/page-assets/cdj-3000x/assets/img/display/img_display_dark.png),
[XDJ-AZ playback](https://assets.alphatheta.com/wp-content/uploads/2024/09/XDJ-AZ_GUI_Main-screen_WAVEFORM_1280x800.jpg),
[XDJ-AZ browser](https://assets.alphatheta.com/wp-content/uploads/2024/09/XDJ-AZ_GUI_Main-screen_BROWSE_1280x800.jpg)
and [SC6000](https://www.denondj.com/assets/images/pdp/sc6000/engine-2-0-update/022021-16-R6K.png)
show the value of a persistent deck identifier, time, BPM and an overview
separate from the zoomed waveform. Oblique views in the
[CDJ-3000X video](https://assets.alphatheta.com/page-assets/cdj-3000x/assets/video/wt/wt_01.mp4)
and [XDJ-AZ footage](https://assets.alphatheta.com/wp-content/uploads/2024/10/Key-Feature-1-1.mp4)
favor clear type, stable digit positions and controls usable at arm's length.
At eight inches and 1280×800, a 60-pixel target is about 8 mm. Keep the
hardware mixer accessible and use original graphics.

## Distribution review

Keep [LICENSE](../LICENSE), [NOTICE](../NOTICE), per-file credits,
[mapping notices](../res/controllers/README.md), font licenses and
vendored dependency notices. The Rust workspace declares GPL-2.0-or-later.
Upstream uses GPLv3 for Slint and Windows ASIO, and identifies additional
GPLv3-only components such as DVS and the USB writer. The exact binary
depends on the enabled features.

In particular, [engine patterns](../crates/engine/src/patterns.rs#L101-L105)
include mpump grooves under AGPL-3.0. Upstream NOTICE specifies AGPL-3.0
distribution for builds including them. Treat this as the release baseline
until the linked artifact has been audited. Before redistribution, inventory
the actual dependency graph, model weights, fonts and mappings, include
applicable license texts and provide matching source and build instructions.
For network interaction with a modified AGPL program, review the source
offer in [section 13](https://opensource.org/license/agpl-3.0). Recheck
installation information obligations before distributing a hardware image.
No product logos or manufacturer photos are needed in an FR-OS package.

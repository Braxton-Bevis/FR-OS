# Developing FR-OS

## Windows development laptop

Launch **FR-OS-NS6II.cmd**, **FR-OS-FLX10.cmd** or **FR-OS.cmd** from Explorer.
These launchers compile a Windows Forms host with the .NET Framework 4 compiler
and run one private Xvfb screen in Ubuntu. Close the host to end the session.
On a fresh Ubuntu installation, install Xvfb, xdotool, libxtst6, liblz4-1,
pulseaudio-utils and x11-apps alongside the dependencies below. Run
`bash fros/speaker.sh --prepare` in Ubuntu to cache the private audio server.
The Windows preview requires Realtek speakers. Rust build products and
audio caches live in the existing Ubuntu instance on D. Rebuild after source
changes with `source fros/env.sh && cargo --config fros/dev.toml build --locked -p fr-os`.
Run `bash fros/single-test.sh` for isolated one-screen tests and
`bash fros/ui-test.sh` for the original two-screen layout.
Use `FROS_TEST_PNG=1 bash fros/single-test.sh` to refresh the two-channel,
four-channel and player screenshots. The tablet equivalent is
`bash crates/tablet/test-stack.sh` after building opendj-tablet.

Drop music onto the running player or pass one folder to **FR-OS.cmd** from PowerShell

```powershell
.\FR-OS.cmd "D:\Music"
```

The two included recordings load paused on both banks. Browse to select a different track. The first run on a new install generates the development WAVs. A cold start of WSLg may take several seconds. Software rendering is deliberate on this machine. The forced D3D12 test lost its graphics device. We use a small silent PulseAudio write before opening ALSA to let the WSLg sink attach.

## Practice library

To recreate the twelve-track browser on a new installation, run

```bash
source fros/env.sh
python3 fros/fixtures.py "$XDG_CACHE_HOME/demo" --library
bash fros/run.sh
```

The normal launcher generates the two startup tracks and discovers any
additional practice recordings already present when no folder is supplied.
The optional set is synthesized from the arrangements in `fros/fixtures.py`
and `fros/practice.tsv`. A first pass builds analysis caches in the background.

## Reproducing the build

Use the branch containing the FR-OS changes, with LF shell scripts. This checkout started at openDJ commit `b55bc7db744ccd533a7cef9b8c9d5534cd45f127`. Keep Cargo.lock. Start in the checkout root in x86-64 Ubuntu. The tested distribution is Ubuntu 26.04 LTS under WSL2. On Windows the path is `/mnt/c/Users/37bra/dev/FR-OS` inside Ubuntu.

```bash
# A fresh Ubuntu environment only. Installs packages through apt.
bash fros/bootstrap.sh
# Each development shell
source fros/env.sh
rustc -V
cargo --config fros/dev.toml build --locked -p fr-os
bash fros/run.sh
```

Rust 1.100.1, Cargo, rustfmt and Clippy are installed in the user account under `~/.local/share/fr-os`, without shell profile changes. Build cache lives at `~/.cache/fr-os/target`, demo audio at `~/.cache/fr-os/demo`, analysis and models under `~/.cache/fr-os/opendj` and preferences under `~/.config/fr-os`. Changing FROS_TARGET selects a new build directory. Supply FROS_CARGO_HOME and FROS_RUSTUP_HOME to reuse a different installation. The launcher reuses a compiled binary. Set FROS_BUILD=1 to rebuild after editing. All shell settings are process-local. Outside WSL the host's audio default applies.

For the original desktop application run the following separately. This is a large optional build. Its generated UI can exceed 19 GiB of RAM. Keep swap available and avoid concurrent large builds.

```bash
source fros/env.sh
cargo build --locked --bin opendj --no-default-features -j 3
"$CARGO_TARGET_DIR/debug/opendj"
```

The desktop build omits usage reporting by disabling default features. The FR-OS binary depends directly on the engine, with its optional Link, timecode and Whisper features disabled. Neither the desktop editor nor its network services start with the FR-OS client.

## Checks

```bash
source fros/env.sh
cargo fmt -p fr-os --check
cargo --config fros/dev.toml clippy --locked -p fr-os --all-targets -- -D warnings
cargo --config fros/dev.toml test --locked -p fr-os
cargo test --locked -p opendj-controllers --test mappings --test hid ddj_flx10
bash fros/ui-test.sh
# Brief low-level playback on the default output. Requires PulseAudio.
FROS_CAPTURE=docs/screenshots bash fros/verify-audio.sh
```

The window test uses Xvfb, clicks actual controls and compares the rendered deck and navigation areas before and after changes. The audio validation runs the same executable, uses openDJ's output tap and measures only its own PulseAudio stream by process ID. PNGs are actual Slint snapshots. Normal launches leave the test driver disabled. Omit FROS_CAPTURE for timing runs. FROS_SECONDS selects 5–45 seconds for the four-deck section.

## Environment controls

| Variable | Behavior |
|---|---|
| FROS_NATIVE=1 | Request two full 1280×800 windows regardless of monitor size. Otherwise fit a pair side by side. |
| FROS_HARDWARE=1 | Opt in to upstream device discovery and mapping traffic. Leave unset for the simulator alone. |
| FROS_OUTPUT | openDJ output device name. The launcher defaults to the host's audio device. |
| FROS_BUFFER | Request 64, 128, 256, 512, 1024 or 2048 frames. WSL defaults to 512. Check the actual result in Setup. |
| FROS_PHONES=1 | Add pair 3–4 for headphones on a verified four-channel device. WSLg's normal stereo sink cannot prove isolation. |
| FROS_SEPARATE=1 | Request upstream on-load separation using previously installed local models. Experimental. No download callback is registered. |
| FROS_TRACE=1 | Log control actions with side and deck. |

**Cleanup**. Exit the app first. FR-OS files and its user-local Rust installation, caches and preferences are isolated in the paths above. Preserve any valuable prepared data before removing those folders. Ubuntu packages are shared. Review the apt history before reverting only packages no longer needed by other programs. No login, boot, system mixer, global ALSA or desktop policy changes are needed.

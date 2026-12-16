#!/usr/bin/env bash
# Ubuntu x86-64 development environment. Run once as your normal account.
set -euo pipefail
cd "$(dirname "$0")/.."
source fros/env.sh
sudo apt-get update
sudo apt-get install --no-install-recommends -y build-essential curl ca-certificates git pkg-config cmake libclang-dev \
  libfontconfig-dev libxkbcommon-dev libxkbcommon-x11-0 libx11-xcb1 libxrandr2 libxcursor1 libxi6 libxinerama1 libxrender1 \
  libasound2-dev libudev-dev libpipewire-0.3-dev libspa-0.2-dev libdbus-1-dev mesa-vulkan-drivers libgl1 \
  libasound2-plugins alsa-utils pulseaudio-utils xvfb xauth xdotool libxtst6 liblz4-1 x11-apps fonts-dejavu-core fonts-liberation python3
if [[ -n "${WSL_DISTRO_NAME:-}" ]]; then bash fros/speaker.sh --prepare; fi
if [[ ! -x "$CARGO_HOME/bin/rustup" ]]; then
    mkdir -p "$XDG_CACHE_HOME"
    (
        cd "$XDG_CACHE_HOME"
        base=https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu
        curl -fsSL "$base/rustup-init" -o rustup-init
        curl -fsSL "$base/rustup-init.sha256" | sha256sum -c -
        chmod +x rustup-init
        ./rustup-init -y --no-modify-path --profile minimal --component rustfmt,clippy --default-toolchain 1.100.1
    )
fi
cargo --config fros/dev.toml build --locked -p fr-os
python3 fros/fixtures.py "$XDG_CACHE_HOME/demo"

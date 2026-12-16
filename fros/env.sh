# Sourced by the launcher and development scripts. All paths are process-local.
export CARGO_HOME="${FROS_CARGO_HOME:-$HOME/.local/share/fr-os/cargo}"
export RUSTUP_HOME="${FROS_RUSTUP_HOME:-$HOME/.local/share/fr-os/rustup}"
export CARGO_TARGET_DIR="${FROS_TARGET:-$HOME/.cache/fr-os/target}"
export PATH="$CARGO_HOME/bin:$PATH" CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=10
export XDG_CONFIG_HOME="$HOME/.config/fr-os" XDG_CACHE_HOME="$HOME/.cache/fr-os"
export RUST_MIN_STACK=33554432
if [[ -n "${WSL_DISTRO_NAME:-}" ]]; then
    export WINIT_UNIX_BACKEND=x11 SLINT_BACKEND="${SLINT_BACKEND:-winit-software}"
    unset WAYLAND_DISPLAY
    export ALSA_CONFIG_PATH="$PWD/fros/wsl-alsa.conf"
fi
export OPENDJ_CACHE="$XDG_CACHE_HOME/opendj" CARGO_INCREMENTAL=0

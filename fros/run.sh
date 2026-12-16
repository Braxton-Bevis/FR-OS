#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source fros/env.sh
mkdir -p "$XDG_CACHE_HOME" "$XDG_CONFIG_HOME"
if [[ ! -x "$CARGO_TARGET_DIR/debug/fr-os" || "${FROS_BUILD:-0}" == 1 ]]; then
    cargo --config fros/dev.toml build --locked -p fr-os
fi
demo="$XDG_CACHE_HOME/demo"
python3 fros/fixtures.py "$demo"
library=()
for folder in "$@"; do
    if [[ -n "${WSL_DISTRO_NAME:-}" && "$folder" =~ ^[A-Za-z]: ]]; then
        folder="$(wslpath -u "$folder")"
    fi
    library+=("$folder")
done
ulimit -s 65536 || true
if [[ -n "${WSL_DISTRO_NAME:-}" && -z "${OPENDJ_NO_AUDIO:-}" ]]; then
    # Give WSLg's sink time to attach before ALSA starts its first callback.
    export FROS_BUFFER="${FROS_BUFFER:-512}"
    head -c 19200 /dev/zero | timeout 5 pacat --playback --raw --rate=48000 --channels=2 --format=s16le --latency-msec=50 ||
        echo "FR-OS could not prepare the WSLg sound bridge." >&2
fi
if [[ -n "${WSL_DISTRO_NAME:-}" ]]; then
    # Some WSLg audio failures repeat the same ALSA error thousands of
    # times per second. Keep diagnostics useful even when redirected to disk.
    exec 2> >(awk '
        /^audio output error:/ {
            if (++errors > 4) {
                if (errors == 5 || errors == next_report) {
                    print "FR-OS: " errors " audio errors, last: " $0
                    next_report = 2 * errors
                    fflush()
                }
                next
            }
        }
        { print; fflush() }
    ' >&2)
fi
if [[ "${FROS_TABLET:-0}" == 1 ]]; then
    export OPENDJ_MUSIC="${FROS_SOURCE:-$demo}"
    if [[ ! -x "$CARGO_TARGET_DIR/debug/opendj-tablet" ]]; then
        cargo --config fros/dev.toml build --locked -p opendj-tablet
    fi
    exec "$CARGO_TARGET_DIR/debug/opendj-tablet"
fi
exec "$CARGO_TARGET_DIR/debug/fr-os" --demo "$demo" "${library[@]}"

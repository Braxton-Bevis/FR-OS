#!/usr/bin/env bash
# /tmp is private to Ubuntu. This server exposes one monitor only, on a
# per-launch Unix socket under a 0700 directory. Never load hardware modules.
set -euo pipefail
umask 077
cache="$HOME/.cache/fr-os/speaker"
lib="$cache/usr/lib/x86_64-linux-gnu"
if [[ "${1:-}" == --prepare ]]; then
    mkdir -p "$cache"
    cd "$cache"
    apt-get download pulseaudio libltdl7 libtdb1 liborc-0.4-0t64 libwrap0
    for package in *.deb; do dpkg-deb -x "$package" .; done
    exit 0
fi
[[ "$1" =~ ^[a-f0-9]{32}$ ]] || exit 2
run="/tmp/fros-$1"
mkdir -m 700 "$run"
cleanup() {
    if [[ -n "${monitor:-}" ]]; then kill "$monitor" 2>/dev/null || true; wait "$monitor" || true; fi
    if [[ -n "${server:-}" ]]; then kill "$server" 2>/dev/null || true; wait "$server" || true; fi
    rm -f -- "$run/native" "$run/cookie"
    rmdir "$run" || true
}
trap cleanup EXIT
export PULSE_RUNTIME_PATH="$run" PULSE_SERVER="unix:$run/native" PULSE_COOKIE="$run/cookie"
export PULSE_STATE_PATH="$run" DBUS_SESSION_BUS_ADDRESS=disabled:
pa=pulseaudio
if [[ -x "$cache/usr/bin/pulseaudio" ]]; then
    pa="$cache/usr/bin/pulseaudio"
    modules=("$cache"/usr/lib/pulse-*/modules)
    export LD_LIBRARY_PATH="$lib:$lib/pulseaudio:${modules[0]}"
    opts=(--dl-search-path="${modules[0]}")
else
    opts=()
    command -v pulseaudio >/dev/null || { echo "Run bash fros/speaker.sh --prepare in Ubuntu." >&2; exit 1; }
fi
"$pa" -n "${opts[@]}" --use-pid-file=no --exit-idle-time=-1 --disable-shm --log-target=stderr --log-level=error \
    -L 'module-null-sink sink_name=fros rate=48000 channels=2 format=s16le' \
    -L "module-native-protocol-unix socket=$run/native auth-cookie=$run/cookie" >&2 &
server=$!
for i in {1..100}; do
    kill -0 "$server" || exit 1
    [[ ! -S "$run/native" ]] || break
    sleep .025
done
[[ -S "$run/native" ]] || exit 1
parec --device=fros.monitor --raw --rate=48000 --format=s16le --channels=2 --latency-msec=10 --process-time-msec=5 &
monitor=$!
# The Windows app closes stdin to stop this instance only.
while kill -0 "$monitor" && kill -0 "$server"; do
    read -r -t 1 && break || [[ $? -gt 128 ]] || break
done

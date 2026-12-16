#!/usr/bin/env bash
# A short real playback test. Only FR-OS's own Pulse stream is measured.
set -euo pipefail
cd "$(dirname "$0")/.."
source fros/env.sh
export FROS_SMOKE=1 FROS_NATIVE=1 SLINT_SCALE_FACTOR=1
unset FROS_HARDWARE OPENDJ_VIRTUAL_MIDI
export SLINT_BACKEND=winit-software
unset WAYLAND_DISPLAY OPENDJ_NO_AUDIO
xvfb-run -a -s "-screen 0 2700x960x24 -nolisten tcp" python3 - <<'PY'
from array import array
import json, subprocess as sp, time, resource

def stream_for(pid):
    data = sp.check_output(["pactl", "-f", "json", "list", "sink-inputs"],timeout=3)
    for entry in json.loads(data):
        p = entry["properties"]
        if p.get("application.process.binary") == "fr-os" and p.get("application.process.id") == str(pid):
            return entry["index"]
    return None

app = sp.Popen(["bash","fros/run.sh"])
tap = None
start = time.monotonic()
try:
    while time.monotonic()-start < 25 and app.poll() is None:
        stream = stream_for(app.pid)
        if stream is not None:
            break
        time.sleep(0.15)
    else:
        raise RuntimeError("No FR-OS PulseAudio stream")
    tap = sp.Popen(["parec","--device=@DEFAULT_MONITOR@",f"--monitor-stream={stream}",
                    "--format=s16le","--rate=48000","--channels=2","--raw","--latency-msec=40"],
                    stdout=sp.PIPE,stderr=sp.PIPE)
    try:
        raw,err=tap.communicate(timeout=4)
    except sp.TimeoutExpired:
        tap.terminate()
        raw,err=tap.communicate(timeout=3)
    pcm=array("h",raw)
    peak=max(map(abs,pcm),default=0)
    print(f"FR-OS Pulse stream {stream} • {len(pcm)//2} frames • peak {peak}/32768",flush=True)
    if len(pcm)<48000 or peak<10:
        app.wait(timeout=10)
        raise RuntimeError(f"FR-OS output did not reach PulseAudio. {err.decode()}")
    if app.wait(timeout=95)!=0:
        raise RuntimeError("FR-OS engine checks failed")
    stats=resource.getrusage(resource.RUSAGE_CHILDREN)
    print(f"Test processes • max RSS {stats.ru_maxrss} KiB • user {stats.ru_utime:.2f}s • system {stats.ru_stime:.2f}s • wall {time.monotonic()-start:.2f}s")
finally:
    for child in [tap,app]:
        if child and child.poll() is None:
            child.terminate()
            child.wait(timeout=5)
PY

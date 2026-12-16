#!/usr/bin/env bash
# After a desktop build of opendj-tablet, verify the touch layout and zoom.
set -euo pipefail
cd "$(dirname "$0")/../.."
source fros/env.sh
export OPENDJ_MUSIC="$XDG_CACHE_HOME/demo" FROS_TABLET_OFFLINE=1 OPENDJ_NO_AUDIO=1
export FROS_TABLET_NO_MIDI=1 RAYON_NUM_THREADS=1 WINIT_UNIX_BACKEND=x11
export SLINT_BACKEND=winit-software SLINT_SCALE_FACTOR=1
unset WAYLAND_DISPLAY
python3 fros/fixtures.py "$OPENDJ_MUSIC"
xvfb-run -a -s "-screen 0 1350x900x24 -nolisten tcp" python3 - <<'PY'
from pathlib import Path
import os
import struct
import subprocess as sp
import tempfile
import time


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], text=True, timeout=16).strip()


def click(xpos, ypos):
    x("mousemove", "--window", win, xpos, ypos, "click", 1, "mousemove", "--window", win, 10, 12)
    time.sleep(.25)


def waveform(y=162):
    # Only the interior of this app's waveform, excluding all moving labels.
    data = sp.check_output(["xwd", "-silent", "-id", win], timeout=16)
    h = struct.unpack_from(">25I", data)
    assert h[4:6] == (1194, 834) and h[11] == 32
    offset = h[0] + h[19] * 12
    return b"".join(data[start+80:start+4696]
                    for start in range(offset+y*h[12], offset+(y+30)*h[12], h[12]))


with tempfile.TemporaryDirectory() as config:
    binary = Path(os.environ["CARGO_TARGET_DIR"]) / "debug/opendj-tablet"
    p = sp.Popen([binary], env=dict(os.environ, XDG_CONFIG_HOME=config))
    try:
        for attempt in range(100):
            if p.poll() is not None:
                raise RuntimeError("Tablet exited before initialization")
            try:
                win = x("search", "--onlyvisible", "--name", "^FR-OS Tablet").splitlines()[0]
                break
            except sp.CalledProcessError:
                time.sleep(.2)
        else:
            raise TimeoutError("Tablet window not found")
        time.sleep(1)
        click(1048, 552)
        click(450, 700)
        click(1135, 552)
        time.sleep(1.5)
        views = []
        for pos in [960, 1008, 1056, 1104, 1154]:
            click(pos, 68)
            views.append(waveform())
        assert len(set(views)) == 5, "Zoom should change waveform scale at every setting"
        # Little-endian Xvfb pixels are BGRA. The default low band is blue.
        assert sum(b > 95 and b > 2 * r for b, r in zip(views[2][::4], views[2][2::4])) > 100, \
            "Fresh configurations should draw 3-Band waveforms"
        click(1056, 68)
        assert views[2] == waveform(), "Restoring 4 bars must not move the playhead"
        click(596, 116)
        click(596, 334)
        click(116, 70)
        click(446, 730)
        click(1040, 550)
        click(440, 762)
        click(1140, 550)
        time.sleep(1.5)
        click(596, 331)
        click(596, 442)
        time.sleep(.5)
        rows = (160, 268, 376, 484)
        before = [waveform(y) for y in rows]
        time.sleep(.23)
        assert all(a != waveform(y) for a, y in zip(before, rows)), "Each row must advance"
        print("PASS: 3-Band default, 5 bar scales and 4 moving waveforms")
    finally:
        if p.poll() is None:
            p.terminate()
        p.wait(timeout=6)
PY

#!/usr/bin/env bash
# Run after cargo build --locked -p fr-os. No real screen or MIDI access.
set -euo pipefail
cd "$(dirname "$0")/.."
source fros/env.sh
[[ -x "$CARGO_TARGET_DIR/debug/fr-os" ]] || { echo "Build fr-os first." >&2; exit 1; }
unset WAYLAND_DISPLAY FROS_CAPTURE FROS_SMOKE OPENDJ_VIRTUAL_MIDI
export FROS_HARDWARE=0 FROS_BUILD=0 FROS_NATIVE=1 FROS_TRACE=1
export WINIT_UNIX_BACKEND=x11 SLINT_BACKEND=winit-software SLINT_SCALE_FACTOR=1

# The private X server contains only this test's two windows. Read individual
# XWD dumps in memory so a desktop screenshot never enters the test output.
xvfb-run -a -s "-screen 0 2700x960x24 -nolisten tcp" python3 - <<'PY'
import struct
import subprocess as sp
import tempfile
import time
import hashlib
import pathlib
import wave


def x(*args):
    return sp.check_output(["xdotool", *map(str, args)], text=True, timeout=4).strip()


def until(predicate, label, timeout=5):
    start = time.monotonic()
    while time.monotonic() - start < timeout:
        if app.poll() is not None:
            raise RuntimeError(f"FR-OS exited with {app.returncode} during {label}")
        result = predicate()
        if result:
            return result
        time.sleep(0.08)
    raise TimeoutError(label)


def windows():
    try:
        ids = x("search", "--onlyvisible", "--name", "^FR-OS +/").splitlines()
    except sp.CalledProcessError:
        return None
    if len(ids) != 2:
        return None
    by_side = {x("getwindowname", i).split("/")[-1].strip().upper(): i for i in ids}
    if by_side.keys() == {"LEFT", "RIGHT"}:
        return by_side["LEFT"], by_side["RIGHT"]


def sample(win, size=(1280, 800), source=False, area=None):
    data = sp.check_output(["xwd", "-silent", "-id", win], timeout=4)
    header = struct.unpack_from(">25I", data)
    if header[4:6] != size:
        return None
    offset, stride, bpp = header[0] + header[19] * 12, header[12], header[11] // 8

    def crop(x, y, width, height):
        # Only stable elements, excluding animated waveforms, clocks and meters.
        scale = size[0] / 1280
        start = offset + round(y * scale) * stride + round(x * scale) * bpp
        return b"".join(data[i:i + round(width * scale) * bpp]
                        for i in range(start, start + round(height * scale) * stride, stride))

    if source:
        return crop(1, 62, 104, 21)
    if area:
        return crop(*area)
    deck, page = crop(9, 25, 44, 36), crop(1085, 724, 175, 64)
    # A uniformly filled window can arrive before the first frame.
    if len(set(deck)) < 6 or len(set(page)) < 6:
        return None
    return deck, page


def click(win, x_pos, y_pos):
    x("mousemove", "--window", win, x_pos, y_pos, "click", "1",
      "mousemove", "--window", win, 48, 400)
    # Let the release and hover repaint complete before comparing stable pixels.
    time.sleep(0.18)


def check():
    left, right = until(windows, "two visible FR-OS windows", 45)
    for win, xpos in [(left, 20), (right, 1360)]:
        x("windowmove", win, xpos, 36)
    ld, lp = until(lambda: sample(left), "left 1280×800")
    rd, rp = until(lambda: sample(right), "right 1280×800")
    assert ld != rd, "both windows show the same deck"
    print("PASS two distinct 1280×800 decks")

    click(left, 1160, 760)  # Browse
    until(lambda: (s := sample(left)) and s[1] != lp, "left browser")
    browser = sample(left)
    assert sample(right) == (rd, rp), "left browser affected right window"
    click(right, 62, 36)  # Deck 2 -> 4
    until(lambda: (s := sample(right)) and s[0] != rd and s[1] == rp, "right layer")
    assert sample(left) == browser, "right layer affected left browser"
    click(right, 62, 36)
    until(lambda: sample(right) == (rd, rp), "right layer restored")
    click(left, 135, 40)
    until(lambda: sample(left) == (ld, lp), "left performance screen restored")
    print("PASS independent browser and layer switching")

    x("windowsize", left, 960, 600)
    small = until(lambda: sample(left, (960, 600)), "resizable left display")
    click(left, 46, 27)  # Scaled deck 1 -> 3
    until(lambda: (s := sample(left, (960, 600))) and s[0] != small[0], "scaled layer button")
    assert sample(right) == (rd, rp), "resizing left affected right window"
    x("windowsize", left, 1280, 800)
    until(lambda: sample(left), "restore native resolution")
    click(left, 62, 36)
    until(lambda: sample(left) == (ld, lp), "left layer restored")
    print("PASS resize, scaled touch targets and native restoration")
    key = (1160,625,110,76)
    jump = (9,628,100,73)
    tools = (299,722,753,68)
    pads = sample(left,area=tools)
    other = sample(right,area=tools)
    for tab,field,up,down in [(931,key,770,565),(1048,jump,970,360)]:
        baseline = sample(left,area=field)
        click(left,tab,40)
        assert sample(left,area=tools) != pads
        click(left,up,754)
        until(lambda: sample(left,area=field) != baseline, "tool changed readout")
        click(left,down,754)
        until(lambda: sample(left,area=field) == baseline, "tool readout restored")
        click(left,tab,40)
        until(lambda: sample(left,area=tools) == pads, "pads restored")
        assert sample(right,area=tools) == other
    click(left,820,40)
    click(left,562,750)
    active_loop = sample(left,area=tools)
    click(left,562,750)
    until(lambda: sample(left,area=tools) != active_loop, "loop exit")
    click(left,970,750)
    assert sample(left,area=tools) == pads
    print("PASS key shift, jump size, loop, pads and opposite side isolation")
    # Only the left source should change when selecting a scanned file.
    before = sample(left, source=True)
    click(left,1160,760)
    x("windowfocus", "--sync", left)  # bare Xvfb has no click-to-focus window manager
    first = sample(left,area=(360,142,70,42))
    x("key","--delay",75,*["Down"]*12)
    until(lambda: sample(left,area=(360,142,70,42)) != first, "scroll beyond first browser page")
    click(left,880,40)
    click(left,42,185)
    tagged = sample(left,area=(360,142,70,42))
    click(right,1160,760)
    click(right,42,185)
    assert sample(right,area=(360,142,70,42)) == tagged, "session tag mismatch"
    click(right,135,40)
    click(left,42,120)
    print("PASS multi-page keyboard navigation and shared tag list")
    click(left,537,40)
    x("type","--delay",40,"sidelight")
    time.sleep(0.35)
    click(left,570,167)
    click(left,1190,40)
    until(lambda: sample(left) == (ld,lp) and sample(left,source=True) != before, "load from search results",10)
    assert sample(right,source=True)==before, "search changed opposite source"
    assert hashlib.sha256(track.read_bytes()).digest()==digest
    print("PASS folder scan, search, local WAV load, unchanged source bytes")


with tempfile.TemporaryDirectory(prefix="FR test ") as folder, tempfile.TemporaryFile() as log:
    track=pathlib.Path(folder)/"Sidelight.wav"
    with wave.open(str(track),"wb") as file:
        file.setparams((2,2,44100,0,"NONE","not compressed"))
        file.writeframes(bytes(44100*4*10))
    digest=hashlib.sha256(track.read_bytes()).digest()
    for i in range(13):
        with wave.open(str(pathlib.Path(folder)/f"Fixture {i:02}.wav"),"wb") as clip:
            clip.setparams((2,2,44100,0,"NONE","not compressed"))
            clip.writeframes(bytes(44100*4))
    app = sp.Popen(["bash", "fros/run.sh", folder], stdout=log, stderr=sp.STDOUT)
    try:
        check()
    except Exception:
        log.seek(0)
        print(log.read().decode(errors="replace")[-4000:])
        raise
    finally:
        if app.poll() is None:
            app.terminate()
            try:
                app.wait(timeout=5)
            except sp.TimeoutExpired:
                app.kill()
                app.wait()
PY

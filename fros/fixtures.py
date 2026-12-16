"""Generate original FR-OS practice recordings with no sample packs.

Run with the dedicated demo cache directory as the only argument. Each file
begins on beat one. Pass --library to also render the browser practice set.
"""

from array import array
from functools import lru_cache
from math import exp, sin, tanh, tau
from pathlib import Path
from random import Random
import os
import sys
import tempfile
import wave


RATE = 44100
TRACKS = [
    ("01 - Meridian.wav", 126, 33, (0, -4, 3, -2)),  # Am, F, C, G
    ("02 - Night Relay.wav", 128, 38, (0, -4, -2, -5)),  # Dm, Bb, C, Am
]


def voice(seconds, fn):
    return [fn(i / RATE) for i in range(round(RATE * seconds))]


@lru_cache(maxsize=None)
def drum(kind):
    rng = Random(kind)
    if kind == "kick":
        # A falling pitch with a short beater transient.
        return voice(0.42, lambda t: (
            0.88 * exp(-12 * t) * sin(tau * (49*t + 2.4*(1 - exp(-60*t))))
            + 0.19 * exp(-550 * t) * rng.uniform(-1, 1)
        ))
    if kind == "clap":
        return voice(0.24, lambda t: (
            0.30 * rng.uniform(-1, 1) * exp(-21*t)
            * (0.25 if t < 0.036 and t % 0.012 > 0.007 else 1)
            + 0.08 * exp(-36*t) * sin(tau*198*t)
        ))
    # High-pass noise for closed and open hats, with a faint metallic ring.
    prev = 0.0

    def hat(t):
        nonlocal prev
        value = rng.uniform(-1, 1)
        y = value - prev + 0.3*sin(tau*6917*t)
        prev = value
        return 0.105*y*exp((-24 if kind == "open" else -115)*t)

    return voice(0.21 if kind == "open" else 0.05, hat)


@lru_cache(maxsize=None)
def note(midi, kind):
    w = tau * 440 * 2 ** ((midi - 69) / 12)
    if kind == "bass":
        return voice(0.205, lambda t: (
            min(1, 250*t, (0.205-t)*80)*exp(-5*t)
            * (0.44*sin(w*t) + 0.115*sin(2*w*t) + 0.05*sin(3*w*t))
        ))
    if kind == "stab":
        return voice(0.45, lambda t: (
            0.092*min(1, 160*t)*exp(-11*t)
            * (sin(w*t) + 0.7*sin(w*1.007*t) + 0.36*sin(2*w*t))
        ))
    return voice(0.29, lambda t: (
        0.143*min(1, 380*t)*exp(-16*t)
        * sin(w*t + 1.25*exp(-24*t)*sin(2*w*t))
    ))


def render(bpm, tonic, progression, part, chord, fill):
    # At 128 BPM a single bar is 82687.5 samples. Render pairs of bars so
    # rounding an odd bar can never cause cumulative drift against the grid.
    beat = RATE*60/bpm
    frames = round(8*beat)
    left, right = [0.0]*frames, [0.0]*frames

    def hit(at, sound, gain=1.0, pan=0.0):
        start = round(at*beat)
        l, r = gain*(1-pan), gain*(1+pan)
        for i, sample in enumerate(sound, start):
            if i >= frames:
                break
            left[i] += sample*l
            right[i] += sample*r

    root = tonic + progression[chord]
    for n in range(8):
        if part not in ("break", "build") or (part == "build" and n < 4):
            if not fill or n != 7:
                hit(n, drum("kick"))
        if part != "break":
            hit(n+0.5, drum("open"), 0.9, -0.23)
            if n % 2:
                hit(n, drum("clap"), 0.95, 0.09)
        if part in ("lift", "drop", "peak", "build"):
            hit(n+0.27, drum("closed"), 0.62, 0.48)
            hit(n+0.77, drum("closed"), 0.4, -0.34)
        if part in ("lift", "drop", "peak"):
            hit(n+0.5, note(root, "bass"))
            if n % 2 == (tonic % 2):
                hit(n+0.25, note(root+12, "bass"), 0.44)
        if part == "build":
            for step in range(4 if n >= 6 else 2):
                hit(n+step*0.25, drum("clap"), 0.15 + 0.09*n)

    if part != "intro":
        third = 3 if chord == 0 or (tonic == 38 and chord == 3) else 4
        for at in (0, 1.5, 3.5, 4.75, 6.5):
            for interval, pan in ((0, -0.36), (third, 0.35), (7, 0.10), (14, -0.14)):
                sound = note(root+24+interval, "stab")
                hit(at, sound, 0.8, pan)
                hit(at+0.75, sound, 0.26, -pan)
        if part in ("drop", "peak", "break"):
            melody = ((7, 12, 15, 14, 7, 5, 3, 0) if tonic == 33
                      else (12, 7, 10, 12, 15, 17, 14, 10))
            for i, offset in enumerate(melody):
                at = i + (0.75 if i % 2 else 0.25)
                sound = note(tonic+24+offset, "lead")
                hit(at, sound, 1.0, 0.26)
                hit(at+0.75, sound, 0.43, -0.6)
                if part == "peak":
                    hit(at+0.5, note(tonic+36+offset, "lead"), 0.46, -0.16)
    if fill:
        for j in range(8):
            hit(7+j/8, drum("closed"), 0.28+j/10, (j-4)/8)

    stereo = array("h")
    for i, (l, r) in enumerate(zip(left, right)):
        gain = min(1, (frames-i)/150)  # suppress discontinuities at joins
        stereo.append(round(27500*tanh(l*1.3)*gain))
        stereo.append(round(27500*tanh(r*1.3)*gain))
    if sys.byteorder == "big":
        stereo.byteswap()
    return stereo.tobytes()


def prepare(folder, name, bpm, tonic, progression):
    path = folder / name
    sections = ["intro"]*4 + ["lift"]*4 + ["drop"]*4 + ["break"]*2 + ["build"]*2
    sections += ["peak"]*8 + ["drop"]*4 + ["intro"]*4
    if tonic not in (33, 38):
        parts = ["intro", "lift", "break", "build", "drop", "peak"]
        rng = Random(tonic)
        sections = ["intro"] * 2
        for part in rng.sample(parts[1:], 5):
            sections += [part] * rng.randint(2, 4)
        sections += ["intro"] * 2
    if path.exists():
        with wave.open(str(path), "rb") as wav:
            if wav.getparams()[:4] == (2, 2, RATE, round(8*RATE*60/bpm)*len(sections)):
                return
        raise ValueError(f"Unexpected file in demo cache: {path}")

    print(f"Rendering FR-OS demo track • {name}", flush=True)
    cache = {}
    with tempfile.NamedTemporaryFile(dir=folder, delete=False) as tmp:
        temporary = Path(tmp.name)
    try:
        with wave.open(str(temporary), "wb") as wav:
            wav.setparams((2, 2, RATE, 0, "NONE", "not compressed"))
            for pair, part in enumerate(sections):
                key = (part, 0 if part == "intro" else pair % 4, pair % 4 == 3)
                if key not in cache:
                    cache[key] = render(bpm, tonic, progression, *key)
                wav.writeframesraw(cache[key])
        os.replace(temporary, path)
    finally:
        temporary.unlink(missing_ok=True)


if __name__ == "__main__":
    if len(sys.argv) not in (2,3):
        sys.exit("Usage: python3 fros/fixtures.py DEMO_CACHE_DIRECTORY [--library]")
    target = Path(sys.argv[1]).expanduser()
    target.mkdir(parents=True, exist_ok=True)
    for track in TRACKS:
        prepare(target, *track)
    if "--library" in sys.argv:
        for index, line in enumerate(Path(__file__).with_name("practice.tsv").read_text().splitlines(),3):
            title, bpm, tonic, _ = line.split("\t")
            changes = [(0,-4,-2,3), (0,3,-4,-2), (0,-2,3,-4)]
            prepare(target, f"{index:02} - {title}.wav", int(bpm), int(tonic), changes[index%3])

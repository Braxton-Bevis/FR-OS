"""Synthesize two original instrumental sets for FR-OS reviewer access and screenshots.

Run with a destination directory and the same NumPy and Mutagen used by the
Mac preparation companion. No recorded music, external samples or network.
The resulting files are separate test assets and never go in the application.
"""
from __future__ import annotations

import argparse
from pathlib import Path
import wave

import numpy as np
from mutagen.id3 import TALB, TBPM, TCON, TIT2, TKEY, TPE1, TRCK
from mutagen.wave import WAVE

RATE = 44_100
TAU = 2*np.pi
TITLES = ("Amber Transit", "Night Crossing")
BPM = (124, 128)
KEYS = ("Am", "Dm")

# Each chord lasts two bars. Bass notes are MIDI numbers, followed by the voicing.
PROGRESSIONS = (
    ((33, (57, 60, 64, 67, 71)), (29, (53, 57, 60, 64, 67)),
     (36, (55, 59, 60, 64, 67)), (31, (55, 59, 62, 64, 67))),
    ((38, (53, 57, 60, 62, 65)), (31, (55, 58, 62, 65, 69)),
     (34, (53, 58, 62, 65, 69)), (33, (55, 57, 60, 64, 67))),
)

# Sparse question/answer motifs. Times are beats in the two-bar harmony.
HOOKS = (
    ((.5, 76), (1.25, 79), (2., 81), (3.5, 83), (4., 81), (5.75, 76), (6.5, 72)),
    ((0., 74), (.75, 77), (1.5, 81), (2.75, 79), (3.5, 77),
     (4.5, 74), (5., 72), (5.75, 69), (6.75, 72), (7.5, 76)),
)


def timebase(seconds):
    return np.arange(round(seconds*RATE), dtype=np.float32)/RATE


def edge(t, attack=.002, release=.008):
    return np.minimum(1., t/attack)*np.minimum(1., (t[-1]-t)/release)


def key_note(n, duration, tone, pan=0.):
    """Additive saw bass, struck electric keys, soft pad or glassy pluck."""
    t = timebase(duration)
    freq = 440 * 2**((n-69)/12)
    phase = TAU * freq * t
    if tone == "bass":
        brightness = np.exp(-t*11)
        x = (.84*np.sin(phase) + .25*np.sin(phase*2)
             + (.13 + .23*brightness)*np.sin(phase*3) + .11*brightness*np.sin(phase*5))
        return np.tanh(x*1.35)*edge(t, .007, .03)*(.76+.24*np.exp(-8*t))
    if tone == "pad":
        x = np.sin(phase*(1+pan*.004)) + .73*np.sin(phase*(1-pan*.006))
        x += .38*np.sin(phase*2+.35*np.sin(23*t))
        return x*edge(t, .22, .45)*(.7+.19*np.sin(3.1*t+.4*n))
    ring = 4.8 if tone == "keys" else 7.2
    brightness = np.exp(-ring*t)
    x = np.sin(phase + brightness*np.sin(phase*2)*(.55 if tone == "keys" else .85))
    x += .44*np.sin(phase*(1+pan*.007)) + .19*brightness*np.sin(phase*3.003)
    x += .12*brightness**2*np.sin(phase*5.016)
    return x*brightness*edge(t, .005, .025)


def ambience(signal, rng):
    """Short stereo room rendered with bounded, overlapping convolution blocks."""
    block = 65536
    t = timebase(1.12)
    for ch in range(2):
        ir = rng.standard_normal(len(t)).astype("f")
        ir = np.convolve(ir, np.hanning(10).astype("f")/4.5, "same")
        ir *= np.exp(-6*t)*np.minimum(1., t*19)*.036
        ir[:round(.021*RATE)] = 0
        for delay, gain in ((31, .23), (51, -.16), (87, .12)):
            ir[round((delay + 5*ch)*RATE/1000)] += gain
        spec = np.fft.rfft(ir, 2*block)
        track = signal[:, ch]
        carry = np.zeros(block, dtype="f")
        for i in range(0, len(track), block):
            segment = track[i:i+block]
            wet = np.fft.irfft(np.fft.rfft(segment, 2*block)*spec, 2*block)
            segment[:] = wet[:len(segment)] + carry[:len(segment)]
            carry = wet[block:]


def compose(style):
    beat = 60/BPM[style]
    rng = np.random.default_rng(2241 + style)
    mix, music, room = [np.zeros((round((128*beat+1.8)*RATE), 2), dtype="f") for _ in range(3)]

    def add(bus, when, sound, gain, pan=0., send=0.):
        pos = round(when*beat*RATE)
        x = gain*sound[:len(bus)-pos]
        for ch, weight in enumerate((np.sqrt(1-pan), np.sqrt(1+pan))):
            bus[pos:pos+len(x), ch] += x*weight
            if send:
                room[pos:pos+len(x), ch] += x*weight*send

    def noise(seconds):
        t = timebase(seconds)
        white = rng.standard_normal(len(t)+1).astype("f")
        return t, white[:-1], np.diff(white)*.7

    t, _, bright = noise(.44)
    phase = TAU*((48+style*5)*t + 3.3*(1-np.exp(-52*t)) + .27*(1-np.exp(-440*t)))
    kick = np.tanh(1.6*np.sin(phase))*np.exp(-7.9*t) + bright*.2*np.exp(-750*t)
    kick *= edge(t, .00045, .035)
    t, mid, bright = noise(.29)
    hat = (bright*.38 + .1*np.sin(TAU*9214*t))*edge(t, .0006, .025)
    open_hat, closed_hat = hat*np.exp(-18*t), hat*np.exp(-70*t)
    clap = np.diff(np.convolve(mid, np.ones(7, dtype="f")*.19, "same"), prepend=0)
    clap *= sum(np.where(t >= d, np.exp(-65*(t-d)), 0.) for d in (0., .011, .024))
    clap += mid*.08*np.exp(-17*t)
    clap *= edge(t, .0007, .016)
    t = timebase(.14)
    rim = (.6*np.sin(1440*TAU*t)+.35*np.sin(953*TAU*t))*np.exp(-45*t)*edge(t)
    for bar in range(32):
        start = 4*bar
        root, chord = PROGRESSIONS[style][bar//2 % 4]
        bridge = 16 <= bar < 20
        main = 8 <= bar < 16 or 20 <= bar < 28
        pickup = bar in (7, 15, 19, 27, 31)
        for b in range(4):
            p = start+b
            cut = pickup and b == 3
            if not bridge and not cut:
                add(mix, p, kick, .85 if b == 0 else .68)
            if b % 2 and 2 <= bar < 31 and not bridge and not cut:
                add(mix, p+.007, clap, .49, pan=-.04, send=.26)
            if not bridge and not cut:
                add(mix, p+.5, open_hat, .22 if main else .145, pan=.18, send=.065)
                if main or style and 4 <= bar < 28:
                    add(mix, p+.269, closed_hat, .09, pan=-.43)
                    add(mix, p+.769, closed_hat, .12, pan=.42)
            if b in (1, 3) and bar % 4 in (1, 3) and not cut:
                add(mix, p+.274, rim, .095, pan=-.32, send=.28)
            if 3 < bar < 30 and not bridge and not cut:
                note = root + (12 if b == 3 and bar % 2 else 0)
                shift = .5 if not style else (.50, .25, .5, .50)[b]
                add(music, p+shift, key_note(note, beat*.43, "bass"), .34 if main else .26)
                if b in (1, 2) and main:
                    add(music, p+.776, key_note(root+7, beat*.192, "bass"), .16)
            if bar == 19 or bar == 7 and style:
                for rep in range(4 if b > 1 else 2):
                    add(mix, p+rep/(4 if b > 1 else 2), clap, .075+b*.035, send=.14)
        if bar % 2 == 0 and bar < 30:
            for j, n in enumerate(chord):
                pan = (-.55, .42, -.24, .65, -.05)[j]
                add(music, start, key_note(n, 8*beat, "pad", pan),
                    .041 if bridge else .022, pan, send=.30)
            if main or bridge:
                for pos, n in HOOKS[style]:
                    if pickup and pos >= 7:
                        continue
                    # Change the response at the end of each eight bars.
                    if bar % 8 == 6 and pos >= 5:
                        n = chord[round(pos*2) % len(chord)] + 12
                    pan = .28*np.sin(pos*3)
                    phrase = key_note(n, .68, "pluck", pan)
                    gain = .116 if not bridge else .086
                    add(music, start+pos, phrase, gain, pan, send=.4)
                    add(music, start+pos+.75, phrase, gain*.29, -.65, send=.11)
                    add(music, start+pos+1.5, phrase, gain*.12, .65)
        if 1 < bar < 31 and not bridge:
            for pos in ((.75, 2.5) if not style else (.5, 1.75, 3.25)):
                if pickup and pos >= 3:
                    continue
                for n, pan in zip(chord[1:4], (-.42, .3, .05)):
                    add(music, start+pos, key_note(n, .5, "keys", pan), .057, pan, send=.25)
        if bar in (8, 20):
            t, _, hiss = noise(3*beat)
            add(mix, start-3, hiss*(t/t[-1])**3*edge(t, .04, .025), .056, .13, .2)
            add(mix, start, hiss*np.exp(-3*t)*edge(t), .065, -.17, .22)
    ambience(room, rng)
    music += room
    times = np.arange(len(mix), dtype="f")/RATE
    pump = np.where((times >= 64*beat) & (times < 80*beat), 1., 1-.45*np.exp(-14*(times % beat)))
    mix += music*pump[:, None]
    mix *= edge(times, .0002, 1.8)[:, None]
    mix = np.tanh(1.55*mix)
    mix *= .86/np.max(abs(mix))
    return np.rint(mix*32767).astype("<i2")


def write(directory):
    directory.mkdir(exist_ok=True, parents=True)
    for style, title in enumerate(TITLES):
        path = directory/f"{title}.wav"
        frames = compose(style)
        with path.open("xb") as stream, wave.open(stream, "wb") as target:
            target.setparams((2, 2, RATE, 0, "NONE", "PCM"))
            target.writeframes(frames.tobytes())
        song = WAVE(path)
        song.add_tags()
        for tag, value in ((TIT2, title), (TPE1, "FR-OS Sessions"), (TALB, "Line Check"),
                           (TBPM, str(BPM[style])), (TKEY, KEYS[style]), (TCON, "House"),
                           (TRCK, str(style+1))):
            song.tags.add(tag(encoding=3, text=value))
        song.save()
        print(f"{title} · {BPM[style]} BPM · {len(frames)/RATE:.2f}s")


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("directory", type=Path)
    write(args.parse_args().directory)

#!/usr/bin/env bash
# Exercise live imports and all four channels on an isolated screen without audio or MIDI devices.
set -euo pipefail
cd "$(dirname "$0")/.."
source fros/env.sh
unset FROS_CAPTURE FROS_SMOKE WAYLAND_DISPLAY OPENDJ_VIRTUAL_MIDI
export FROS_SINGLE=1 FROS_PRIVATE_X=1 FROS_NATIVE=1 SLINT_SCALE_FACTOR=1 FROS_TRACE=1
export FROS_HARDWARE=0 FROS_NS6II=0 FROS_FLX10=0 OPENDJ_NO_AUDIO=1 SLINT_BACKEND=winit-software
xvfb-run -a -s "-screen 0 1280x800x24 -nolisten tcp" python3 - <<'PY'
import os, pathlib, struct, subprocess as sp, tempfile, time, wave, zlib

def x(*args):
    return sp.check_output(["xdotool",*args],text=True,timeout=5).strip()

with tempfile.TemporaryDirectory(prefix="FR local ") as folder, tempfile.TemporaryFile() as log:
    track=pathlib.Path(folder)/"Sample à 120.wav"
    with wave.open(str(track),"wb") as wav:
        wav.setparams((2,2,44100,0,"NONE","not compressed"))
        wav.writeframes(bytes(44100*4*6))
    app=sp.Popen(["bash","fros/run.sh"],stdin=sp.PIPE,stdout=log,stderr=sp.STDOUT,text=True)
    def send(cmd):
        print(cmd,file=app.stdin,flush=True)
    def output():
        # Preserve the shared file position of the child process.
        return pathlib.Path(f"/proc/self/fd/{log.fileno()}").read_text(errors="replace")
    def expect(text,count=1):
        for _ in range(200):
            if output().count(text)>=count:return
            if app.poll() is not None:break
            time.sleep(.075)
        raise AssertionError((text,output()[-1400:]))
    def click(px,py):
        x("mousemove",str(px),str(py),"click","1","mousemove","640","481")
        time.sleep(.18)
    def snapshot(name=None,region=(0,133,1280,132)):
        # Only the private 24-bit Xvfb window for this test.
        data=sp.check_output(["xwd","-silent","-id",win],timeout=5)
        h=struct.unpack_from(">25I",data)
        assert h[4:6]==(1280,800) and h[11:13]==(32,5120)
        raw=data[h[0]+h[19]*12:]
        if name and os.environ.get("FROS_TEST_PNG")=="1":
            def chunk(tag,payload):
                return struct.pack(">I",len(payload))+tag+payload+struct.pack(">I",zlib.crc32(tag+payload))
            rgb=bytearray(1280*800*3)
            for i in range(3): rgb[i::3]=raw[2-i::4]
            scanlines=b"".join(b"\0"+rgb[p:p+3840] for p in range(0,len(rgb),3840))
            png=b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">2I5B",1280,800,8,2,0,0,0))
            (pathlib.Path("docs/screenshots")/(name+".png")).write_bytes(png+chunk(b"IDAT",zlib.compress(scanlines,2))+chunk(b"IEND",b""))
        left,top,width,height=region
        return b"".join(raw[offset:offset+width*4] for offset in range(top*5120+4*left,(top+height)*5120+4*left,5120))
    try:
        expect("DECK 0")
        win=x("search","--onlyvisible","--name","^FR-OS +/")
        assert win.isdigit(),win
        x("windowmove",win,"0","0","windowfocus",win)
        expect("MODE 2")
        expect("on deck 4")
        time.sleep(1.3)
        normal=snapshot("stack-2")
        zooms={normal}
        for px in (1245,1245,1145,1045,1045):
            click(px,486)
            zooms.add(snapshot())
        expect("cmd=in deck=1")
        assert len(zooms)==5,"Expected five distinct zoom levels"
        del zooms
        click(1145,486)
        assert normal==snapshot(),"Zoom reset did not restore waveform"
        bank=(286,722,778,71)
        pads=snapshot(region=bank)
        click(661,487)
        assert snapshot(region=bank)!=pads,"Hot cue bank did not change"
        click(661,487)
        assert snapshot(region=bank)==pads,"Hot cue bank A-H not restored"
        rg=(957,524,60,20)
        ranges=set()
        for _ in range(5):
            ranges.add(snapshot(region=rg))
            click(975,535)
        assert len(ranges)==5,"Tempo range selector failed"
        print("PASS five waveform spans, hot cue banks and tempo range changes")
        click(407,486)
        expect("MODE 4")
        snapshot("stack-4")
        click(505,485)
        snapshot("player")
        click(406,485)
        for d in [1,2,3]:
            click(310,99+96*d)
            expect(f"DECK {d}")
        click(1225,386)
        expect("cmd=play deck=4")
        click(306,484)
        expect("MODE 2",2)
        time.sleep(1.9)
        click(410,484)
        expect("MODE 4",2)
        running=snapshot(region=(60,423,1140,34))
        time.sleep(.18)
        assert running!=snapshot(region=(60,423,1140,34)),"Hidden deck stopped"
        click(1225,386)
        expect("cmd=play deck=4",2)
        click(1125,386)
        expect("cmd=cue deck=4")
        print("PASS 2/4 equal rows, zoom/reset, row focus, play/pause and cue")
        send(f"SOURCE {folder}")
        expect("SOURCE 1 files in library")
        send(f"SOURCE {track}")
        expect("SOURCE 1 files in library",2)
        time.sleep(.35)
        x("mousemove","570","166","click","1","mousemove","1185","36","click","1")
        expect("cmd=load deck=4")
        expect("Sample à 120.wav on deck 4")
        send("DECK 0")
        expect("DECK 0",2)
        x("key","l")
        expect("DECK 2",2)
        click(301,486)
        expect("MODE 2",3)
        expect("DECK 0",3)
        send("SOURCE /does-not-exist")
        expect("SOURCE No playable files found")
        print("PASS one display, four deck selectors, live folder and file imports, duplicate suppression, deck 4 load and empty source")
    finally:
        if app.poll() is None: app.terminate()
        app.wait(timeout=6)
PY

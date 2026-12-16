"""Only the private Xvfb screens owned by this launcher are read."""
import ctypes as c
import base64, os, struct, subprocess, sys, threading, time

if os.environ.get("FROS_PRIVATE_X") != "1" or not os.environ["DISPLAY"].startswith(":"):
    raise RuntimeError("Private Xvfb required")
x=c.CDLL("libX11.so.6")
xt=c.CDLL("libXtst.so.6")
x.XInitThreads()
x.XOpenDisplay.restype=c.c_void_p
display=c.c_void_p(x.XOpenDisplay(None))
x.XDefaultRootWindow.restype=c.c_ulong
root=c.c_ulong(x.XDefaultRootWindow(display))
class Frame(c.Structure):
    _fields_=[("width",c.c_int),("height",c.c_int),("offset",c.c_int),("format",c.c_int),
              ("data",c.c_void_p),("byte_order",c.c_int),("bitmap_unit",c.c_int),
              ("bit_order",c.c_int),("pad",c.c_int),("depth",c.c_int),("stride",c.c_int),("bits",c.c_int)]
x.XGetImage.restype=c.POINTER(Frame)
tablet = os.environ.get("FROS_TABLET") == "1"
single = os.environ.get("FROS_SINGLE") == "1"
width,height = (1194,834) if tablet else (1280 if single else 2560,800)
sources=[os.environ["FROS_SOURCE"]] if os.environ.get("FROS_SOURCE") else []
app=subprocess.Popen(["bash","fros/run.sh",*sources,*sys.argv[1:]],stdin=subprocess.PIPE,stdout=subprocess.PIPE)
def feedback():
    for line in app.stdout:
        if line.startswith((b'MIDI', b'SOURCE', b'DECK', b'MODE ', b'FULLSCREEN')):
            sys.stderr.buffer.write(line)
            sys.stderr.buffer.flush()
threading.Thread(target=feedback,daemon=True).start()
def send():
    try:
        for line in sys.stdin.buffer:
            parts=line.split()
            if not parts: continue
            if parts[0]==b'M':
                px,py,button,down=map(int,parts[1:])
                xt.XTestFakeMotionEvent(display,0,px,py,0)
                if button:
                    if down and button==1 and windows:
                        x.XSetInputFocus(display,c.c_ulong(windows[int(px>=1280 and not tablet)]),1,0)
                    xt.XTestFakeButtonEvent(display,button,down,0)
                x.XFlush(display)
            elif parts[0]==b'K':
                code=x.XKeysymToKeycode(display,int(parts[1]))
                if code:
                    xt.XTestFakeKeyEvent(display,code,int(parts[2]),0)
                    x.XFlush(display)
            elif parts[0]==b'PATH':
                path=base64.b64decode(parts[1]).decode("utf8")
                # Windows host sends only paths picked in Explorer.
                if len(path)>2 and path[1]==":" and path[0].isalpha():
                    folder="/mnt/"+path[0].lower()+"/"+path[3:].replace(chr(92),"/")
                    app.stdin.write(("SOURCE "+folder+"\n").encode("utf8"))
                    app.stdin.flush()
            elif parts[0]==b'QUIT':
                break
            else:
                app.stdin.write(line)
                app.stdin.flush()
    finally:
        if app.poll() is None: app.terminate()
windows=[]
threading.Thread(target=send,daemon=True).start()
try:
    for attempt in range(180):
        if app.poll() is not None: raise RuntimeError("FR-OS exited before display")
        ids=[]
        for title in (["^FR-OS Tablet"] if tablet else ["^FR-OS +/ +LEFT"] if single else ["^FR-OS +/ +LEFT","^FR-OS +/ +RIGHT"]):
            match=subprocess.run(["xdotool","search","--onlyvisible","--name",title],capture_output=True)
            if match.returncode==0: ids.append(int(match.stdout.split()[0]))
        if len(ids)==(1 if tablet or single else 2):
            windows=ids
            break
        time.sleep(.1)
    if not windows: raise RuntimeError("Deck display timeout")
    for index,win in enumerate(windows):
        x.XMoveResizeWindow(display,c.c_ulong(win),1280*index,0,min(width,1280),height)
    x.XSetInputFocus(display,c.c_ulong(windows[0]),1,0)
    x.XSync(display,0)
    print("FR-OS Windows surface ready",file=sys.stderr,flush=True)
    # Compress directly from the XImage. A reusable LZ4 destination avoids
    # a second 8-MB raw allocation and a zlib pass for every refresh.
    lib=c.CDLL("liblz4.so.1")
    size=width*height*4
    bound=lib.LZ4_compressBound(size)
    packed=c.create_string_buffer(bound)
    lib.LZ4_compress_fast.argtypes=[c.c_void_p,c.c_void_p,c.c_int,c.c_int,c.c_int]
    while app.poll() is None:
        start=time.monotonic()
        img=x.XGetImage(display,root,0,0,width,height,c.c_ulong(-1),2)
        if not img or img.contents.bits!=32 or img.contents.stride!=width*4:
            raise RuntimeError("Invalid surface")
        n=lib.LZ4_compress_fast(img.contents.data,packed,size,bound,2)
        x.XDestroyImage(img)
        if n<=0: raise RuntimeError("LZ4 frame error")
        sys.stdout.buffer.write(struct.pack("<I",n))
        sys.stdout.buffer.write(memoryview(packed)[:n])
        sys.stdout.buffer.flush()
        time.sleep(max(0,1/60-(time.monotonic()-start)))
finally:
    if app.poll() is None: app.terminate()
    app.wait()
    x.XCloseDisplay(display)

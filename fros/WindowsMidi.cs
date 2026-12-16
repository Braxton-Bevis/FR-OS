// NS6II input or FLX10 input and short-message feedback. Only the requested
// controller is opened. Audio stays on the PC.
using System;
using System.Collections.Concurrent;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using System.IO;

public static class FrOsMidi {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Caps {
        public ushort manufacturer, product;
        public uint version;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string name;
        public uint support;
    }

    delegate void MidiProc(IntPtr device, uint message, UIntPtr user, UIntPtr data, UIntPtr time);
    [DllImport("winmm.dll")] static extern uint midiInGetNumDevs();
    [DllImport("winmm.dll")] static extern uint midiInGetDevCapsW(UIntPtr id, out Caps caps, uint size);
    [DllImport("winmm.dll")] static extern uint midiInOpen(out IntPtr handle, uint id, MidiProc proc, UIntPtr user, uint flags);
    [DllImport("winmm.dll")] static extern uint midiInStart(IntPtr handle);
    [DllImport("winmm.dll")] static extern uint midiInStop(IntPtr handle);
    [DllImport("winmm.dll")] static extern uint midiInClose(IntPtr handle);

    static readonly ConcurrentQueue<uint> queue = new ConcurrentQueue<uint>();
    static readonly AutoResetEvent pending = new AutoResetEvent(false);
    static readonly MidiProc callback = Receive;
    static void Receive(IntPtr device, uint message, UIntPtr user, UIntPtr data, UIntPtr time) {
        if (message == 0x3C3) {
            queue.Enqueue((uint)(data.ToUInt64() & 0xFFFFFF));
            pending.Set();
        }
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct OutCaps {
        public ushort manufacturer, product;
        public uint version;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string name;
        public ushort technology, voices, notes, channelMask;
        public uint support;
    }
    [DllImport("winmm.dll")] static extern uint midiOutGetNumDevs();
    [DllImport("winmm.dll")] static extern uint midiOutGetDevCapsW(UIntPtr id, out OutCaps caps, uint size);
    [DllImport("winmm.dll")] static extern uint midiOutOpen(out IntPtr handle, uint id, IntPtr cb, UIntPtr user, uint flags);
    [DllImport("winmm.dll")] static extern uint midiOutShortMsg(IntPtr handle, uint packed);
    [DllImport("winmm.dll")] static extern uint midiOutClose(IntPtr handle);
    static readonly object gate = new object();
    static IntPtr output;
    static bool Matches(string port, bool flx) {
        string name = port.Replace(" ", "").Replace("-", "").ToUpperInvariant();
        return flx ? name.Contains("DDJFLX10") :
            name.Contains("NS6II") || name.Contains("NS6MK2") || name.EndsWith("NS62");
    }
    static void OpenLeds() {
        lock (gate) {
            for (uint i=0; i<midiOutGetNumDevs(); ++i) {
                OutCaps c;
                if (midiOutGetDevCapsW((UIntPtr)i, out c, (uint)Marshal.SizeOf(typeof(OutCaps))) != 0 || !Matches(c.name,true)) continue;
                IntPtr dest;
                if (midiOutOpen(out dest, i, IntPtr.Zero, UIntPtr.Zero, 0)==0) { output = dest; return; }
            }
        }
    }
    public static void Feedback(object sender, DataReceivedEventArgs e) {
        uint msg;
        if (e.Data == null || e.Data.Length != 10 || !e.Data.StartsWith("MIDI", StringComparison.Ordinal) ||
            !uint.TryParse(e.Data.Substring(4), System.Globalization.NumberStyles.HexNumber,
                 System.Globalization.CultureInfo.InvariantCulture, out msg)) return;
        if ((msg & 0x808000) != 0 || (msg & 255) < 128 || (msg & 255) >= 240) return;
        lock (gate) {
            if (output != IntPtr.Zero) midiOutShortMsg(output, msg);
        }
    }
    static int Port(bool flx) {
        for (uint i=0; i<midiInGetNumDevs(); ++i) {
            Caps c;
            if (midiInGetDevCapsW((UIntPtr)i, out c, (uint)Marshal.SizeOf(typeof(Caps))) != 0) continue;
            if (Matches(c.name,flx)) return (int)i;
        }
        return -1;
    }

    public static bool Present(bool flx) { return Port(flx) != -1; }

    static void Close(ref IntPtr handle) {
        lock (gate) {
            if (output != IntPtr.Zero) { midiOutClose(output); output = IntPtr.Zero; }
        }
        if (handle == IntPtr.Zero) return;
        midiInStop(handle);
        midiInClose(handle);
        handle = IntPtr.Zero;
        uint ignored;
        while (queue.TryDequeue(out ignored)) {}
    }

    public static void Pump(Process child, bool flx, object sync) {
        IntPtr handle = IntPtr.Zero;
        int opened = -1;
        string state = "";
        var writer = child.StandardInput;
            writer.AutoFlush = true;
            var timer = Stopwatch.StartNew();
            long poll = 0;
            try {
                while (!child.HasExited) {
                    if (timer.ElapsedMilliseconds >= poll) {
                        poll = timer.ElapsedMilliseconds + 1000;
                        int port = Port(flx);
                        if (opened != port) {
                            Close(ref handle);
                            opened = -1;
                            if (port >= 0) {
                                IntPtr candidate;
                                if (midiInOpen(out candidate, (uint)port, callback, UIntPtr.Zero, 0x30000) == 0) {
                                    handle = candidate;
                                    if (midiInStart(handle) == 0) { opened = port; if (flx) OpenLeds(); }
                                    else Close(ref handle);
                                }
                            }
                        }
                        string next = opened >= 0 ? (output == IntPtr.Zero ? "OPEN" : "DUPLEX") : port < 0 ? "WAIT" : "BUSY";
                        if (next != state) {
                            lock(sync) writer.WriteLine(next);
                            Console.Error.WriteLine((flx ? "Windows FLX10: " : "Windows NS6II: ") + next);
                            state = next;
                        }
                    }
                    uint data;
                    while (queue.TryDequeue(out data)) lock(sync) writer.WriteLine(data.ToString("X6"));
                    pending.WaitOne(150);
                }
            } catch (IOException) {
                if (!child.WaitForExit(1500)) throw;
            } finally {
                Close(ref handle);
            }
    }
}

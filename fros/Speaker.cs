using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;

// Runs one private WSL sound server per demo and opens only Realtek speakers.
// No device, endpoint or session volume changes. No default-output fallback.
public sealed class FrSpeaker : IDisposable {
    public string Device { get; private set; }
    public string Environment { get; private set; }
    public int Blocks { get { return blocks; } }
    private volatile int blocks;
    private volatile bool stopped;
    private Exception failure;
    private Process bridge;
    private Thread worker;
    private IntPtr output;
    private readonly ManualResetEvent ready = new ManualResetEvent(false);
    private readonly AutoResetEvent done = new AutoResetEvent(false);
    private const int Count=5, Size=1920; // 10 ms per stereo buffer

    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    struct Caps {
        public ushort mid,pid;
        public uint version;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)] public string name;
        public uint formats;
        public ushort channels,reserved;
        public uint support;
    }
    [StructLayout(LayoutKind.Sequential,Pack=2)]
    struct Format {
        public ushort tag,channels;
        public uint rate,bytes;
        public ushort align,bits,extra;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Header {
        public IntPtr data;
        public uint length,recorded;
        public IntPtr user;
        public uint flags,loops;
        public IntPtr next,reserved;
    }
    [DllImport("winmm.dll")] static extern uint waveOutGetNumDevs();
    [DllImport("winmm.dll")] static extern uint waveOutGetDevCapsW(UIntPtr id,out Caps caps,int size);
    [DllImport("winmm.dll")] static extern uint waveOutOpen(out IntPtr h,uint id,ref Format f,IntPtr cb,IntPtr arg,uint flags);
    [DllImport("winmm.dll")] static extern uint waveOutPrepareHeader(IntPtr h,IntPtr header,int size);
    [DllImport("winmm.dll")] static extern uint waveOutUnprepareHeader(IntPtr h,IntPtr header,int size);
    [DllImport("winmm.dll")] static extern uint waveOutWrite(IntPtr h,IntPtr header,int size);
    [DllImport("winmm.dll")] static extern uint waveOutReset(IntPtr h);
    [DllImport("winmm.dll")] static extern uint waveOutClose(IntPtr h);
    static void Check(uint code) {
        if(code!=0) throw new IOException("Realtek waveOut error "+code);
    }
    private FrSpeaker() {}
    public static FrSpeaker Start() {
        var s=new FrSpeaker();
        try { s.Open(); return s; }
        catch { s.Dispose(); throw; }
    }
    void Open() {
        for(uint i=0;i<waveOutGetNumDevs();i++) {
            Caps c;
            if(waveOutGetDevCapsW((UIntPtr)i,out c,Marshal.SizeOf(typeof(Caps)))!=0)continue;
            Console.Error.WriteLine("Audio endpoint "+i+": "+c.name);
            if(!c.name.StartsWith("Speakers",StringComparison.OrdinalIgnoreCase) ||
               c.name.IndexOf("Realtek",StringComparison.OrdinalIgnoreCase)<0)continue;
            var format=new Format{tag=1,channels=2,rate=48000,bytes=192000,align=4,bits=16};
            Check(waveOutOpen(out output,i,ref format,done.SafeWaitHandle.DangerousGetHandle(),IntPtr.Zero,0x50000));
            Device=c.name;
            break;
        }
        if(output==IntPtr.Zero)throw new IOException("No Realtek Speakers output available");
        string key=Guid.NewGuid().ToString("N");
        Environment="PULSE_SERVER=unix:/tmp/fros-"+key+"/native PULSE_SINK=fros PULSE_COOKIE=/tmp/fros-"+key+"/cookie";
        var p=new ProcessStartInfo("wsl.exe","-d Ubuntu -- bash fros/speaker.sh "+key);
        p.CreateNoWindow=true;
        p.UseShellExecute=false;
        p.RedirectStandardInput=p.RedirectStandardOutput=p.RedirectStandardError=true;
        bridge=Process.Start(p);
        bridge.ErrorDataReceived+=(s,e)=>{if(e.Data!=null)Console.Error.WriteLine(e.Data);};
        bridge.BeginErrorReadLine();
        worker=new Thread(Pump){IsBackground=true};
        worker.Start();
        if(!ready.WaitOne(12000))throw new IOException("Timed out starting the FR-OS speaker bridge");
        if(failure!=null)throw new IOException("Speaker bridge failed",failure);
        Console.Error.WriteLine("Audio ready on "+Device);
    }
    void Pump() {
        var input=bridge.StandardOutput.BaseStream;
        int size=Marshal.SizeOf(typeof(Header));
        int flags=Marshal.OffsetOf(typeof(Header),"flags").ToInt32();
        IntPtr[] slots=new IntPtr[Count];
        var pcm=new byte[Size];
        try {
            for(int i=0;i<Count;i++) {
                var h=slots[i]=Marshal.AllocHGlobal(size+Size);
                Marshal.StructureToPtr(new Header{data=IntPtr.Add(h,size),length=Size},h,false);
                Check(waveOutPrepareHeader(output,h,size));
            }
            while(!stopped) {
                for(int n=0;n<Size;) {
                    int k=input.Read(pcm,n,Size-n);
                    if(k==0)throw new EndOfStreamException("Audio bridge closed");
                    n+=k;
                }
                var h=slots[blocks%Count];
                while(!stopped && (Marshal.ReadInt32(h,flags)&16)!=0)done.WaitOne(100); // WHDR_INQUEUE
                if(stopped)break;
                Marshal.Copy(pcm,0,IntPtr.Add(h,size),Size);
                Check(waveOutWrite(output,h,size));
                if(++blocks==1)ready.Set();
            }
        } catch(Exception ex) {
            if(!stopped) {
                failure=ex;
                Console.Error.WriteLine(ex);
                ready.Set();
            }
        } finally {
            waveOutReset(output);
            foreach(var h in slots)if(h!=IntPtr.Zero) {
                waveOutUnprepareHeader(output,h,size);
                Marshal.FreeHGlobal(h);
            }
            waveOutClose(output);
            output=IntPtr.Zero;
        }
    }
    public void Dispose() {
        if(stopped)return;
        stopped=true;
        done.Set();
        if(bridge!=null) {
            try {bridge.StandardInput.Close();} catch(IOException){}
            if(!bridge.WaitForExit(2000)) {
                try {bridge.Kill();} catch(InvalidOperationException){}
            }
        }
        if(worker!=null && worker.IsAlive && !worker.Join(1500))return;
        if(output!=IntPtr.Zero)waveOutClose(output);
        if(bridge!=null)bridge.Dispose();
        ready.Dispose();
        done.Dispose();
    }
}

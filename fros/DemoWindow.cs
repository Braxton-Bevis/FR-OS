using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;
using System.Threading;
using System.Diagnostics;
using System.Runtime.InteropServices;

public class DemoWindow : Form {
    private Process child;
    private readonly object gate = new object();
    private byte[] current;
    private FrSpeaker speaker;
    private Rectangle area;
    private string model;
    private int frames;
    private readonly int frameW,frameH;
    [DllImport("user32.dll")] static extern bool SetProcessDPIAware();

    [STAThread]
    public static void Main(string[] args) {
        SetProcessDPIAware();
        Application.EnableVisualStyles();
        Application.Run(new DemoWindow(args.Length==0?"NS6II":args[0]));
    }
    public DemoWindow(string controller) {
        model=controller;
        frameW=model=="TABLET"?1194:1280;
        frameH=model=="TABLET"?834:800;
        Text="FR-OS   /   "+model+"   /   Starting";
        BackColor=Color.Black;
        DoubleBuffered=true;
        KeyPreview=true;
        StartPosition=FormStartPosition.CenterScreen;
        var screen=Screen.PrimaryScreen.WorkingArea;
        int width=Math.Min(frameW,Math.Min(screen.Width-96,(screen.Height-120)*frameW/frameH));
        ClientSize=new Size(width,top+width*frameH/frameW);
        Toolbar();
        MinimumSize=new Size(740,300);
        Shown+=(s,e)=>{
            Activate();
            new Thread(Run){IsBackground=true}.Start();
        };
        FormClosing+=(s,e)=>{closing=true;Send("QUIT");};
        FormClosed+=(s,e)=>{if(child!=null && !child.HasExited)child.WaitForExit(1200);if(speaker!=null)speaker.Dispose();};
    }
    void Send(string line) {
        if(child==null || child.HasExited)return;
        try {lock(gate) child.StandardInput.WriteLine(line);} catch(IOException){}
    }
    void Run() {
        try {
            speaker=FrSpeaker.Start();
            Status(model+"   /   "+speaker.Device);
            var p = new ProcessStartInfo("wsl.exe","-d Ubuntu -- env "+speaker.Environment+" FROS_TABLET="+(model=="TABLET"?"1":"0")+" FROS_SINGLE=1 FROS_HARDWARE=0 FROS_NS6II="+(model=="NS6II"?"1":"0")+" FROS_FLX10="+(model=="FLX10"?"1":"0")+" FROS_NATIVE=1 FROS_PRIVATE_X=1 SLINT_SCALE_FACTOR=1 xvfb-run -a -s \"-screen 0 "+frameW+"x"+frameH+"x24 -nolisten tcp\" python3 fros/surface.py");
            p.CreateNoWindow=true;
            p.UseShellExecute=false;
            p.RedirectStandardInput=p.RedirectStandardOutput=p.RedirectStandardError=true;
            child=Process.Start(p);
            child.StandardInput.AutoFlush=true;
            child.ErrorDataReceived+=(s,e)=>{
                if(e.Data==null)return;
                if(e.Data.StartsWith("MIDI")) FrOsMidi.Feedback(s,e);
                else if(e.Data.StartsWith("SOURCE ")) {
                    Console.Error.WriteLine(e.Data);
                    Status(e.Data.Substring(7)+"   /   "+speaker.Device);
                } else if(e.Data=="FULLSCREEN" && !closing) {
                    BeginInvoke(new Action(ToggleFullscreen));
                } else if(e.Data.StartsWith("MODE ") && !closing) {
                    bool four=e.Data=="MODE 4";
                    BeginInvoke(new Action(()=>{
                        decks[2].Visible=decks[3].Visible=four;
                        Text="FR-OS   /   "+model+(four?"   /   4 CH":"   /   2 CH");
                    }));
                } else if(e.Data.StartsWith("DECK ") && !closing){
                    int d;
                    if(Int32.TryParse(e.Data.Substring(5),out d))BeginInvoke(new Action(()=>{
                        for(int i=0;i<4;i++) decks[i].BackColor=i==d?Color.FromArgb(10,112,224):Color.FromArgb(35,51,68);
                    }));
                }
                else Console.Error.WriteLine(e.Data);
            };
            child.BeginErrorReadLine();
            if(model=="NS6II" || model=="FLX10")new Thread(()=>FrOsMidi.Pump(child,model=="FLX10",gate)){IsBackground=true}.Start();
            var reader = new BinaryReader(child.StandardOutput.BaseStream);
            var raw=new byte[frameW*frameH*4];
            var bytes=new byte[raw.Length+raw.Length/255+32];
            var stats=Stopwatch.StartNew();
            int recent=0;
            while(!child.HasExited && !IsDisposed) {
                int n=reader.ReadInt32();
                if(n<8||n>bytes.Length)throw new IOException("Unexpected frame size "+n);
                int have=0;
                while(have<n) {
                    int read=reader.Read(bytes,have,n-have);
                    if(read==0)throw new EndOfStreamException();
                    have+=read;
                }
                Decode(bytes,n,raw);
                lock(frameLock) {
                    var old=current;
                    current=raw;
                    raw=old??new byte[frameW*frameH*4];
                }
                if(++frames==1) {
                    Console.Error.WriteLine("First frame received");
                    BeginInvoke(new Action(()=>{
                        Text="FR-OS   /   "+model+(model=="TABLET"?"":"   /   2 CH");
                        Activate();
                    }));
                    stats.Restart();
                    if(model!="TABLET" && String.IsNullOrEmpty(Environment.GetEnvironmentVariable("FROS_SOURCE"))) {
                        ThreadPool.QueueUserWorkItem(delegate{
                            foreach(var drive in DriveInfo.GetDrives()) {
                                try {
                                    if(drive.DriveType==DriveType.Removable && drive.IsReady &&
                                        Directory.Exists(Path.Combine(drive.Name,"PIONEER","rekordbox"))){
                                        AddPath(drive.Name);
                                    }
                                }catch(IOException){}
                            }
                        });
                    }
                }
                if(Interlocked.Exchange(ref invalidated,1)==0)BeginInvoke(new Action(()=>{Invalidate();Interlocked.Exchange(ref invalidated,0);}));
                ++recent;
                if(stats.ElapsedMilliseconds>=3000) {
                    double rate=recent*1000.0/stats.ElapsedMilliseconds;
                    if(frames<2000 || rate<50)
                        Console.Error.WriteLine("Frames received per second: "+rate.ToString("F1"));
                    recent=0;stats.Restart();
                }
            }
            if (!IsDisposed) BeginInvoke(new Action(Close));
        } catch(Exception e) {
            if(closing)return;
            Status(e.Message);
            Console.Error.WriteLine(e);
            if(!IsDisposed && IsHandleCreated) BeginInvoke(new Action(()=>Text="FR-OS   /   Display stopped"));
        } finally {if(child!=null && !IsDisposed) Send("QUIT");}
    }
    protected override void OnPaint(PaintEventArgs e){
        if(current==null) {
            using(var font=new Font("Segoe UI",18)) TextRenderer.DrawText(e.Graphics,Text.Contains("stopped")?"FR-OS     /     Display stopped. Check the WSL build.":"FR-OS     /     Opening decks...",font,ClientRectangle,Color.White,TextFormatFlags.HorizontalCenter|TextFormatFlags.VerticalCenter);
            return;
        }
        int w=Math.Min(ClientSize.Width,(ClientSize.Height-top)*frameW/frameH);
        int h=w*frameH/frameW;
        area=new Rectangle((ClientSize.Width-w)/2,top+(ClientSize.Height-top-h)/2,w,h);
        BitmapInfo info=new BitmapInfo{size=40,w=frameW,h=-frameH,planes=1,bpp=32};
        IntPtr dc=e.Graphics.GetHdc();
        try {lock(frameLock) StretchDIBits(dc,area.X,area.Y,area.Width,area.Height,0,0,frameW,frameH,current,ref info,0,0x00CC0020);}
        finally { e.Graphics.ReleaseHdc(dc); }
    }
    // Local LZ4 block reader. Bounds are checked before every copy and
    // match references may only point into already decoded pixels.
    static unsafe int Length(ref byte* src,byte* end,int len){
        if(len==15) {
            byte part;
            do {
                if(src>=end) throw new InvalidDataException();
                part=*src++; len=checked(len+part);
            } while(part==255);
        }
        return len;
    }
    static unsafe void Decode(byte[] bytes,int size,byte[] raw){
        fixed(byte* source=bytes,target=raw) {
            byte* src=source; byte* dst=target;
            byte* end=source+size; byte* limit=target+raw.Length;
            while(src<end) {
                byte token=*src++;
                int count=Length(ref src,end,token>>4);
                if(src+count>end || dst+count>limit)throw new InvalidDataException();
                while(count>=8){*(ulong*)dst=*(ulong*)src;dst+=8;src+=8;count-=8;}
                while(count-->0)*dst++=*src++;
                if(src==end)break;
                if(src+2>end)throw new InvalidDataException();
                int distance=*src++ | (*src++ << 8);
                count=checked(Length(ref src,end,token&15)+4);
                if(distance==0 || dst-target<distance || dst+count>limit)throw new InvalidDataException();
                byte* back=dst-distance;
                if(distance>=8) {
                    while(count>=8){*(ulong*)dst=*(ulong*)back;dst+=8;back+=8;count-=8;}
                } else if(distance==4 && count>=4) {
                    uint pixel=*(uint*)back;
                    while(count>=4){*(uint*)dst=pixel;dst+=4;back+=4;count-=4;}
                }
                while(count-->0)*dst++=*back++;
            }
            if(dst!=limit)throw new InvalidDataException();
        }
    }
    [StructLayout(LayoutKind.Sequential)]
    struct BitmapInfo {
        public int size,w,h;
        public short planes,bpp;
        public int compress,bytes,xppm,yppm,palette,important;
    }
    [DllImport("gdi32.dll")]
    static extern int StretchDIBits(IntPtr dc,int dx,int dy,int dw,int dh,int sx,int sy,int sw,int sh,byte[] pixels,ref BitmapInfo info,uint usage,uint op);
    readonly object frameLock = new object();
    volatile bool closing;
    FormWindowState priorState;
    Rectangle priorBounds;
    void ToggleFullscreen(){
        if(FormBorderStyle==FormBorderStyle.None){
            bar.Visible=true;
            WindowState=FormWindowState.Normal;
            FormBorderStyle=FormBorderStyle.Sizable;
            Bounds=priorBounds;
            WindowState=priorState;
        }else{
            bar.Visible=false;
            priorState=WindowState;
            priorBounds=priorState==FormWindowState.Normal?Bounds:RestoreBounds;
            WindowState=FormWindowState.Normal;
            FormBorderStyle=FormBorderStyle.None;
            Bounds=Screen.FromControl(this).Bounds;
        }
        Invalidate();
    }
    int invalidated;
    readonly Panel bar=new Panel{Dock=DockStyle.Top,Height=48,BackColor=Color.FromArgb(22,26,34)};
    int top {get {return FormBorderStyle==FormBorderStyle.None?0:bar.Height;}}
    readonly Button[] decks = new Button[4];
    readonly Label status=new Label();
    void Status(string text) {
        if(IsDisposed || !IsHandleCreated)return;
        BeginInvoke(new Action(()=>status.Text=text));
    }
    void Toolbar() {
        Controls.Add(bar);
        int left=6;
        Action<string,int,Action> add=(caption,width,action)=>{
            var b=new Button{Left=left,Top=4,Width=width,Height=40,Text=caption,ForeColor=Color.White,BackColor=Color.FromArgb(35,51,68),FlatStyle=FlatStyle.Flat,TabStop=false,Font=new Font("Segoe UI",10,FontStyle.Bold)};
            b.FlatAppearance.BorderSize=0;
            b.Click+=(s,e)=>{action();ActiveControl=null;};
            bar.Controls.Add(b); left+=width+6;
            if(caption.Length==1)decks[Int32.Parse(caption)-1]=b;
        };
        if(model!="TABLET") {
            for(int i=0;i<4;i++){int deck=i; add((i+1).ToString(),44,()=>Send("DECK "+deck));}
            // Keep the USB and file buttons in a fixed position across mode changes.
            decks[2].Visible=decks[3].Visible=false;
            var enter=new Button{Left=106,Top=4,Width=94,Height=40,Text="F11",TabStop=false,
                BackColor=Color.FromArgb(35,51,68),ForeColor=Color.White,FlatStyle=FlatStyle.Flat};
            enter.FlatAppearance.BorderSize=0;
            enter.Click+=(s,e)=>{ActiveControl=null;ToggleFullscreen();};
            bar.Controls.Add(enter);
            decks[2].VisibleChanged+=(s,e)=>{enter.Visible=!decks[2].Visible;};
            add("Choose folder",135,()=>{
                using(var f=new FolderBrowserDialog{Description="Choose a local music folder or a USB drive",ShowNewFolderButton=false}){
                    if(f.ShowDialog(this)==DialogResult.OK) AddPath(f.SelectedPath);
                }
            });
            add("Add files",96,()=>{
                using(var f=new OpenFileDialog{Multiselect=true,Filter="Music|*.wav;*.flac;*.aiff;*.aif;*.mp3;*.aac;*.alac;*.m4a;*.mp4|All files|*.*"}) {
                    if(f.ShowDialog(this)==DialogResult.OK)foreach(string file in f.FileNames)AddPath(file);
                }
            });
            add("Add USB",98,()=>{
                var menu=new ContextMenuStrip();
                foreach(var d in DriveInfo.GetDrives()) {
                    if(d.DriveType!=DriveType.Removable || !d.IsReady)continue;
                    string path=d.Name;
                    menu.Items.Add(path+"   "+d.VolumeLabel,null,(s,e)=>AddPath(path));
                }
                if(menu.Items.Count==0)menu.Items.Add("No USB detected. Use Choose folder.");
                menu.Show(this,new Point(450,top));
            });
        }
        bar.Width=ClientSize.Width;
        status.SetBounds(left+10,4,Math.Max(100,ClientSize.Width-left-25),40);
        status.Anchor=AnchorStyles.Left|AnchorStyles.Right|AnchorStyles.Top;
        status.ForeColor=Color.FromArgb(121,219,241);status.TextAlign=ContentAlignment.MiddleLeft;
        status.Font=new Font("Segoe UI",9,FontStyle.Bold);
        status.Text=model+"   /   Opening decks";
        bar.Controls.Add(status);
        AllowDrop=model!="TABLET";
        DragEnter+=(s,e)=>{if(e.Data.GetDataPresent(DataFormats.FileDrop))e.Effect=DragDropEffects.Copy;};
        DragDrop+=(s,e)=>{foreach(var path in (string[])e.Data.GetData(DataFormats.FileDrop))AddPath(path);};
    }
    void AddPath(string path) {
        if(!Path.IsPathRooted(path) || path.Length<3 || path[1]!=':'){Status("Select a local drive or USB folder.");return;}
        if(child==null || frames==0){Status("Wait for the deck to open, then choose your music.");return;}
        Status("Reading  "+path);
        ThreadPool.QueueUserWorkItem(delegate{
            try{
                string drive=Path.GetPathRoot(path);
                if(new DriveInfo(drive).DriveType==DriveType.Removable){
                    char letter=Char.ToLowerInvariant(drive[0]);
                    if(letter<'a'||letter>'z')return;

                    var cfg=new ProcessStartInfo("wsl.exe","-d Ubuntu -u root -- bash fros/mount-usb.sh "+letter);
                    cfg.CreateNoWindow=true;cfg.UseShellExecute=false;
                    using(var mount=Process.Start(cfg)){
                        if(!mount.WaitForExit(12000)||mount.ExitCode!=0){Status("Could not read "+drive+"  •  reconnect and retry");return;}
                    }
                }
                Send("PATH "+Convert.ToBase64String(System.Text.Encoding.UTF8.GetBytes(path)));
            }catch(Exception e){Status(e.Message);}
        });
    }
    void MouseMsg(MouseEventArgs e,int button,int down){
        if(area.Width<=0)return;
        int x=Math.Max(0,Math.Min(frameW-1,(e.X-area.X)*frameW/area.Width));
        int y=Math.Max(0,Math.Min(frameH-1,(e.Y-area.Y)*frameH/area.Height));
        Send("M "+x+" "+y+" "+button+" "+down);
    }
    protected override void OnMouseDown(MouseEventArgs e){if(area.Contains(e.Location)){Capture=true;MouseMsg(e,1,1);}}
    protected override void OnMouseUp(MouseEventArgs e){MouseMsg(e,1,0);Capture=false;}
    protected override void OnMouseMove(MouseEventArgs e){if(e.Button==MouseButtons.Left)MouseMsg(e,0,0);}
    protected override void OnMouseWheel(MouseEventArgs e){int b=e.Delta>0?4:5;MouseMsg(e,b,1);MouseMsg(e,b,0);}
    static int Symbol(Keys k) {
        int code=(int)k;
        if(code>=65&&code<=90)return code+32;
        if(code>=48&&code<=57 || code==32)return code;
        switch(k){case Keys.Oemplus:case Keys.Add:return 0x3d;case Keys.OemMinus:case Keys.Subtract:return 0x2d;
            case Keys.Escape:return 0xff1b;case Keys.Enter:return 0xff0d;case Keys.Back:return 0xff08;
            case Keys.Up:return 0xff52;case Keys.Down:return 0xff54;case Keys.Left:return 0xff51;case Keys.Right:return 0xff53;}
        return 0;
    }
    protected override void OnKeyDown(KeyEventArgs e){
        if(e.KeyCode==Keys.F11 || (e.KeyCode==Keys.Escape && FormBorderStyle==FormBorderStyle.None)){ToggleFullscreen();return;}
        int k=Symbol(e.KeyCode);if(k!=0)Send("K "+k+" 1");
    }
    protected override void OnKeyUp(KeyEventArgs e){int k=Symbol(e.KeyCode);if(k!=0)Send("K "+k+" 0");}
}

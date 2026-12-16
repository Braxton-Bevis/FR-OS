"""Foreground Windows launcher. Only the pairing window displays the code."""
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import threading
import tkinter as tk
from tkinter import filedialog, messagebox, ttk

import server


def addresses():
    """Offer only private IPv4 addresses belonging to this computer."""
    found = set()
    try:
        for row in socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET,
                                      socket.SOCK_STREAM):
            try:
                found.add(server.local_ip(row[4][0]))
            except ValueError:
                pass
    except OSError:
        pass
    return [str(ip) for ip in sorted(found)]


def pairing_code(base):
    pair = base / "pair.txt"
    server.regular(pair, 64)
    value = pair.read_text("ascii").strip()
    if not re.fullmatch("[a-f0-9]{16}", value):
        raise ValueError("Invalid pairing data")
    return " ".join(value[i:i + 4].upper() for i in range(0, 16, 4))


def wait_ready(process, ready):
    # Only read the readiness marker. Never pass the pairing code via a pipe.
    with process.stdout as stream:
        if stream.readline(32).strip() == b"READY":
            ready.set()


class Window:
    def __init__(self, root, base):
        self.root, self.base, self.process = root, base, None
        root.title("FR-OS Library Link")
        root.resizable(False, False)
        frame = ttk.Frame(root, padding=22)
        frame.grid()
        frame.columnconfigure(0, weight=1)
        self.folder = tk.StringVar()
        self.address = tk.StringVar()
        self.status = tk.StringVar()
        self.pair = tk.StringVar()
        self.label(frame, 0, "FR-OS   /   Library Link", font=("Segoe UI", 17, "bold"))
        self.label(frame, 1, "Choose a folder of music you have permission to copy to your iPhone or iPad.")
        ttk.Entry(frame, width=49, state="readonly", textvariable=self.folder).grid(
            row=2, column=0, sticky="ew", padx=(0, 10))
        self.browse = ttk.Button(frame, text="Choose folder", command=self.choose)
        self.browse.grid(row=2, column=1, sticky="ew")
        self.label(frame, 3, "PC address on your Wi-Fi network")
        self.combo = ttk.Combobox(frame, state="readonly", textvariable=self.address)
        self.combo.grid(row=4, column=0, sticky="ew", padx=(0, 10))
        self.refresh = ttk.Button(frame, text="Refresh", command=self.addresses)
        self.refresh.grid(row=4, column=1, sticky="ew")
        self.label(frame, 5, "Use a trusted network. If Windows asks, allow Private networks only.")
        self.start_button = ttk.Button(frame, text="Start Library Link", command=self.start)
        self.start_button.grid(row=6, column=0, sticky="ew", padx=(0, 10), pady=9)
        self.stop_button = ttk.Button(frame, text="Stop", command=self.stop, state="disabled")
        self.stop_button.grid(row=6, column=1, sticky="ew", pady=9)
        ttk.Separator(frame).grid(row=7, columnspan=2, sticky="ew", pady=6)
        self.label(frame, 8, "", textvariable=self.status, wraplength=445)
        self.label(frame, 9, "", textvariable=self.pair, font=("Consolas", 19, "bold"))
        self.label(frame, 10, "Keep your code private. Closing this window stops sharing.")
        self.addresses()

    @staticmethod
    def label(frame, row, text, **options):
        ttk.Label(frame, text=text, **options).grid(row=row, columnspan=2, sticky="w", pady=7)

    def choose(self):
        chosen = filedialog.askdirectory(parent=self.root, title="Choose music", mustexist=True)
        if chosen:
            self.folder.set(chosen)

    def addresses(self):
        choices = addresses()
        self.combo.configure(values=choices)
        self.address.set(choices[0] if len(choices) == 1 else "")
        self.status.set("Choose your music folder and PC address, then start sharing." if choices
                        else "No private IPv4 address found. Connect to Wi-Fi or Ethernet and refresh.")

    def running(self, active):
        for widget in (self.start_button, self.browse, self.refresh):
            widget.configure(state="disabled" if active else "normal")
        self.combo.configure(state="disabled" if active else "readonly")
        self.stop_button.configure(state="normal" if active else "disabled")

    def start(self):
        if self.process is not None:
            return
        if not self.folder.get() or not self.address.get():
            self.status.set("Choose a music folder and a PC address first.")
            return
        try:
            folder = Path(self.folder.get())
            address = server.local_ip(self.address.get())
            server.prepare(self.base, folder)
        except (ValueError, OSError):
            self.status.set("Choose a local folder outside Library Link settings. Avoid shortcuts and linked folders.")
            return
        try:
            process = subprocess.Popen(
                [sys.executable, "-B", str(Path(server.__file__).resolve()),
                 "--base", str(self.base), "--library", str(folder),
                 "--ip", str(address), "--notify-ready"],
                stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        except OSError:
            self.status.set("Could not start Library Link. Check the Windows installation instructions.")
            return
        self.process = process
        self.running(True)
        self.status.set("Scanning your music. Large folders can take several minutes.")
        ready = threading.Event()
        threading.Thread(target=wait_ready, args=(process, ready), daemon=True).start()
        self.watch(process, ready)

    def watch(self, process, ready):
        if self.process is not process:
            return
        if process.poll() is not None:
            self.stop()
            self.status.set("Library Link stopped. Check the network and folder, and close any other copy.")
            return
        if ready.is_set() and not self.pair.get():
            try:
                self.pair.set(pairing_code(self.base))
            except (OSError, ValueError):
                self.stop()
                self.status.set("Can’t read the pairing code. Check your local settings folder.")
                return
            self.status.set("In FR-OS open SOURCE → Library Link. Enter the PC address above and this code.")
        self.root.after(350, self.watch, process, ready)

    def stop(self):
        process, self.process = self.process, None
        if process is not None and process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
        self.pair.set("")
        self.running(False)
        self.status.set("Sharing stopped.")


def main():
    root = tk.Tk()
    root.withdraw()
    try:
        if sys.version_info < (3, 10) or not os.environ.get("LOCALAPPDATA"):
            messagebox.showerror("Library Link", "Use Python 3.10 or later on Windows.")
            return
        try:
            import cryptography.x509  # noqa: F401
        except ImportError:
            messagebox.showerror("Library Link", "Install cryptography with py -3 -m pip install cryptography.")
            return
        app = Window(root, Path(os.environ["LOCALAPPDATA"]) / "FR-OS" / "Library Link")
        root.protocol("WM_DELETE_WINDOW", root.quit)
        root.deiconify()
        try:
            root.mainloop()
        finally:
            app.stop()
    finally:
        root.destroy()


if __name__ == "__main__":
    main()

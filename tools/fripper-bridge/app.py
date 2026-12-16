"""Windows desktop queue. All exchange and library I/O runs off the UI thread."""
import csv
import os
from pathlib import Path
import queue
import threading
import tkinter as tk
from tkinter import filedialog, messagebox, ttk
import webbrowser

from bridge import Bridge, EXTENSIONS


def run():
    window = tk.Tk()
    window.title("FR-OS • FRipper Bridge")
    window.withdraw()
    exchange = filedialog.askdirectory(title="Select the same private sync folder as on iPad", mustexist=True)
    if not exchange:
        return
    library = Path.home() / "Music" / "FRipper"
    if not library.is_dir() or not messagebox.askyesno("FRipper library",
            f"Use {library} for matching licensed files?\n\nChoose No to select another music folder."):
        folder = filedialog.askdirectory(title="Choose your licensed FRipper audio library", mustexist=True)
        if not folder:
            return
        library = Path(folder)
    if not messagebox.askokcancel("Confirm private exchange",
            f"Only use a private folder under your control.\n\n{exchange}\n\n"
            "The bridge copies complete audio files to this folder when an iPad request matches "
            "a saved association or an adjacent .url file. Use only music you can legally copy."):
        return
    private = Path(os.environ.get("LOCALAPPDATA", Path.home() / ".config")) / "FR-OS" / "Bridge"
    authorized = (private / "authorized.csv").is_file() and messagebox.askyesno(
        "Authorized downloads", "Allow direct audio downloads from this PC’s authorized.csv "
        "for this session? Only enable this for a trusted private exchange and files you may copy.")
    tasks = queue.Queue()
    events = queue.Queue()

    def worker():
        try:
            bridge = Bridge(Path(exchange), library, private, authorized)
        except (ValueError, OSError, csv.Error):
            events.put(("fatal", "Use separate accessible folders without links. Check authorized.csv if enabled."))
            return
        while True:
            try:
                events.put(("rows", bridge.poll()))
            except (OSError, ValueError):
                events.put(("message", "Waiting for shared folder access. Check the sync client."))
            try:
                item = tasks.get(timeout=3)
            except queue.Empty:
                continue
            if item is None:
                return
            if item == "retry":
                bridge.next_scan = 0
                bridge.failed.clear()
            else:
                try:
                    bridge.associate(*item)
                except (ValueError, OSError):
                    events.put(("alert", "Check that the request is current and the audio is a regular "
                                "file up to 512 MiB outside the sync folder."))

    window.deiconify()
    window.geometry("760x330")
    frame = ttk.Frame(window, padding=16)
    frame.pack(fill="both", expand=True)
    ttk.Label(frame, text="iPad requests", font=("Segoe UI", 14, "bold")).pack(anchor="w")
    ttk.Label(frame, text="Choose an owned or licensed file. Completed transfers leave this queue.").pack(anchor="w")
    listing = tk.Listbox(frame, font=("Segoe UI", 11), exportselection=False)
    listing.pack(fill="both", expand=True, pady=10)
    controls = ttk.Frame(frame)
    controls.pack(fill="x")
    status = tk.StringVar(value="Looking for requests…")
    ttk.Label(frame, textvariable=status).pack(anchor="w", pady=(10, 0))
    rows = []

    def selected():
        return rows[listing.curselection()[0]] if listing.curselection() else None

    def open_page():
        row = selected()
        if row:
            webbrowser.open(row[1])

    def choose():
        row = selected()
        if not row:
            return
        filename = filedialog.askopenfilename(title="Select a licensed audio file",
                    initialdir=str(library), filetypes=[("Audio", " ".join("*." + e for e in EXTENSIONS))])
        if filename and messagebox.askokcancel("Remember and copy",
                f"Associate {Path(filename).name} with\n{row[1]}\n\nand copy it to your private exchange?"):
            tasks.put((row[0], Path(filename)))
            status.set("Waiting for the copy to finish…")

    for label, action in (("Open official page", open_page), ("Choose audio file…", choose),
                          ("Rescan and retry", lambda: tasks.put("retry"))):
        ttk.Button(controls, text=label, command=action).pack(side="left", padx=(0, 8))

    def update():
        while not events.empty():
            kind, data = events.get()
            if kind == "rows":
                before = selected()
                if data != rows:
                    listing.delete(0, tk.END)
                    rows[:] = data
                    for _, url, state in rows:
                        listing.insert(tk.END, f"{state}    {url}")
                    if rows:
                        listing.selection_set(rows.index(before) if before in rows else 0)
                status.set(f"Watching for new requests • {len(rows)} pending")
            elif kind == "message":
                status.set(data)
            else:
                messagebox.showerror("FRipper Bridge", data)
                if kind == "fatal":
                    window.destroy()
                    return
        window.after(200, update)

    window.protocol("WM_DELETE_WINDOW", lambda: (tasks.put(None), window.destroy()))
    threading.Thread(target=worker, name="FRipper exchange").start()
    update()
    window.mainloop()


if __name__ == "__main__":
    run()

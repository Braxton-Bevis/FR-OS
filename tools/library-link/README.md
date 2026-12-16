# FR-OS Library Link for Windows

Library Link shares a folder of audio you own or have permission to copy with a paired iPhone or iPad. Keep both devices on the same trusted home or studio network. The PC can use Ethernet.

## First setup

1. Extract the whole folder. Install Python 3.10 or later for Windows with Tcl/Tk and the Python launcher. In PowerShell, run `py -3 -m pip install cryptography` once.
2. Double-click **Start Library Link.cmd**. Choose a local music folder and the PC’s IPv4 address on the same network as your iPhone or iPad. If several addresses appear, use the one shown for your active Wi-Fi or Ethernet adapter in `ipconfig`.
3. Select **Start Library Link**. If Windows asks, allow access on **Private networks** only. Wait for the first scan and leave the window open.
4. On the iPhone or iPad, open **SOURCE → Library Link** in FR-OS. Enter the displayed address and pairing code. Allow local network access when prompted. Select a song, tap **Copy track**, then tap **LOAD** for the intended deck. The verified file stays in the FR-OS **Library Link** folder in Files. The pairing code stays on the computer. Pair again after restarting the mobile app.

Choose **Stop** or close the window to stop sharing. Copies already saved in Files remain available.

## Library and privacy

- The PC checks the folder again about every 45 seconds and lists up to 5,000 unique audio files. Maximum size is 512 MiB each. The app checks playback length and sample rate before saving. The limit is 12 minutes at 44.1 or 48 kHz and 6 minutes at 96 kHz.
- Use `Artist - Title` filenames for the two display columns. Folders named `TIDAL` or `SoundCloud` label existing files by source. Library Link does not sign into any service or capture streams.
- Keep the code and the settings in `%LOCALAPPDATA%\FR-OS\Library Link` private. Anyone on the LAN with the code can copy the shared music. To change the code, stop Library Link, remove only `pair.txt` from that settings folder and start again.
- If pairing fails, check the selected address and make sure neither device uses isolated guest Wi-Fi. The server uses TCP ports 18742 for certificate pairing and 18743 for encrypted transfers. The launcher leaves firewall settings unchanged. Keep both ports off the public internet.

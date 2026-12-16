# FR-OS · FRipper Bridge for Windows

Use the PC’s existing music library to answer requests from FR-OS on iPad. You need a private folder both devices can read and write. Keep the bridge open and the PC awake while transferring. Use music you own or have permission to copy and mix.

## Pair the two devices

1. Create an empty folder such as **FR-OS Exchange** in iCloud Drive on the PC, or use a private writable SMB share accessible through Files on iPad. Choose a separate folder from your music library. Anyone with access can read the copied audio and request a matching track.
2. Install [Python for Windows](https://www.python.org/downloads/windows/) with Tcl/Tk and the Python launcher. Use Python 3.9 or later. Extract the entire bridge folder and double-click **Start Bridge.cmd**. No additional Python packages are needed.
3. Choose the exchange folder. Confirm **Music\FRipper** or select your actual FRipper library folder. On iPad, open **SOURCE → Online → FRipper → Choose folder** and choose the same exchange folder. In the TIDAL or SoundCloud tab, paste a public track link and tap **Send to FRipper**. You can also browse inside FR-OS, open a song, tap **Share → Send to FRipper**, then tap **Done**.
4. If the request appears on the PC, select it and click **Choose audio file…**. Pick an existing licensed file, including one already saved by FRipper. Confirm the association and copy. Completed items disappear from the queue. Give the sync client time to finish, then tap **Refresh queue** on iPad. The verified copy is saved in **On My iPad → FR-OS → FRipper**.

**Open official page** opens the requested link in your PC browser. For an artist-enabled SoundCloud download, sign in on the website and use **Download file** below the waveform. Then select that saved file in the bridge. If the button is absent, use a separate copy you are entitled to use. See [SoundCloud’s download instructions](https://help.soundcloud.com/hc/en-us/articles/115003448787-Downloading-tracks).

## Automatic matching

The bridge remembers your confirmed selection on this PC for this exchange folder. It can also match an adjacent **Song.wav.url** or **Song.url** file in the music library. Use the exact canonical public link, without a query or fragment, as plain text or as a Windows shortcut. For a short link, open the track page first and copy its full public URL.

```ini
[InternetShortcut]
URL=https://soundcloud.com/artist/track
```

It reads the URL field without executing the shortcut. Ambiguous matches require a file selection. The bridge leaves FRipper’s own application, database and existing music unchanged.

## Optional authorized downloads

Only enable this when you control both the private exchange and the download source. On the PC open **%LOCALAPPDATA%\FR-OS\Bridge** after the first run. Create a UTF-8 file called **authorized.csv** there. Keep it outside every synced folder. Replace the example with a public request link and a direct HTTPS link to an original file you have permission to download.

```csv
url,file
https://tidal.com/track/123,https://music.example/owned/song.wav
```

Restart the bridge and approve downloads for this session. A matching request first checks your local associations and adjacent shortcuts. Otherwise the bridge downloads the listed file once into **Authorized** under your chosen library, then copies it to the exchange. This catalog applies to each exchange you explicitly enable on this PC.

Use a public host serving a complete file with Content-Length and an audio or binary content type. The bridge rejects service hosts, private addresses, credentials, query strings, redirects and unsupported formats. It does not extract streams, use service credentials or download a URL supplied by an iPad request. File signatures are checked before saving a download. They do not guarantee the whole recording will decode.

## Troubleshooting

- If the queue is empty, check synchronization and the chosen folder on both devices. If a file moved, select the new local copy. Click **Rescan and retry** after correcting a problem. Restart to reread a changed CSV.
- The maximum size is 512 MiB per file. The iPad checks every recording before loading. Use up to 12 minutes at 44.1 or 48 kHz, or 6 minutes at 96 kHz. Supported extensions are mp3, flac, wav, wave, ogg, oga, m4a, mp4, aac, aif, aiff, caf and mka. Use regular files and folders without links or junctions.
- The bridge publishes completed copies under **Audio** and writes progress under **Status**. Requests use the SHA-256 of the exact public link as their ID. A conflicting audio file is never replaced. Use a new empty exchange folder if you need to start over.
- The exchange retains copies of the music. Protect it as you would your original library. The bridge keeps associations under **%LOCALAPPDATA%\FR-OS\Bridge** on the PC.

Run the offline tests from this directory with `py -3 -B -m unittest -v test_bridge`. They generate synthetic WAV audio and use mocked HTTP responses.

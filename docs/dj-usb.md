# DJ USB on iPhone and iPad

## Build a set

1. Open **SOURCE** and assign the music folder in Files. If you have a second stick, assign its top folder to the other USB slot. Return to your music source and choose a playlist in **BROWSE** or assemble songs in **TAG LIST**.
2. Tap **SOURCE → DJ USB**. Overview cycles between the current browser view, Tag List, the selected song and all songs on the active source. Tracks are exported once, in selection order. Use **Playlists** to name the exported set.
3. In **Music Analysis**, tap **Analyze set** to prepare local tempo, grid, key, waveform and phrases. Existing engine analysis is reused. **BXV House** adds proposed hot cues to available slots in an export using the engine's detected sections. A proposed cue is an estimate. Check each transition on the player. The mobile app never changes the saved deck cues to make room for suggested ones.
4. In **Export & Sync**, choose Dual Pioneer for XDJ-XZ plus newer AlphaTheta equipment, or cycle to Legacy PDB, OneLibrary, Engine DJ or audio only. **FR-OS** includes the portable manifest and **M3U8** adds a playlist. Choose Files, USB 1, USB 2 or Files ZIP. Check the preview for the target, file count and estimated space. Confirm to start writing. Keep the app foregrounded with the drive connected.
5. A blank destination receives the library at its root. On an occupied drive, the app saves a separate dated set. Copy the contents of that set or extract the ZIP to a compatible empty drive's top level before using the player. Local outputs are under **Files → On My iPhone / iPad → FR-OS → DJ USB Exports**. These exports are omitted from the ordinary local music scan.
6. Select the written root in SOURCE and tap **Inspector → Verify active library**. Both Pioneer databases are opened separately. A successful structural check does not test the hardware, audio codecs or firmware. Test on a spare stick on the actual player before a show.

## Library Link

Connect the paired local computer in **SOURCE → Library Link → Computer**. Under **DJ USB → Music Analysis**, **On copy** runs the engine analyzer after a completed transfer. **Auto export** enables analysis and creates a new one-song set using the selected formats under DJ USB Exports. Both options are initially off. Automatic jobs never select or write to an external drive. For a combined playlist, choose the copied songs in BROWSE and export the set together. Catalog browsing is independent and cannot trigger a transfer.

## Drives and backups

Only files inside a [folder granted by Files](https://developer.apple.com/documentation/uikit/providing-access-to-directories) are available to the app. **Format USB** gives compatibility guidance. FR-OS has no disk erase or partition command. Apple's Files app on [USB-C iPhone](https://support.apple.com/guide/iphone/iphe9aff429a/ios) or [USB-C iPad](https://support.apple.com/guide/ipad/ipad8139864c/ipados) can format supported drives. Erasing removes the entire contents. Use the companion on a Mac to explicitly choose FAT32 and one MBR partition for a mixed booth. A disk formatted for the phone may not work on a player.

**Backup / Restore** snapshots regular files in the active USB grant under DJ USB Exports, with a sibling checksum file. Keep both together. Confirm that there is enough free local storage. Restore uses the latest verified backup and requires a separate empty USB selection. This is file-level recovery, excluding filesystem metadata and links. A disconnected drive can leave an incomplete set. Inspect the stick and choose a fresh destination to retry. Never unplug during publishing.

## Portable interchange

`FR-OS/library.json` uses version 1, UTF-8 and paths relative to the volume root. Tracks have opaque IDs, path, SHA-256, title, artist, genre, duration, BPM, key, Camelot label, downbeat in seconds, grid markers, preview bands, phrases and cues. Each cue may have a slot, name, color, time and loop end. Playlists preserve ordered IDs and optional parent folders. The reader maps only audio already found inside the Files grant. Exported cues and timing are loaded before locally saved deck cues are restored. No waveform or ML model binaries are shared between platforms. Player-specific ANLZ previews and local engine analysis retain their own formats.

The desktop companion has more detailed analysis presets, playlist editing, metadata matching, incremental backup, XML, hardware presets and remote ZIP jobs. Mobile exports currently build one named set at a time. They reuse analysis and verify audio hashes but rebuild each destination snapshot. There is no in-place database merge, pruning, partition editor or remote disk control.

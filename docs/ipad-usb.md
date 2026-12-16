# Using two USB libraries on iPad

## Assign drives

1. Connect the drives to the iPad or a powered hub. Tap **SOURCE**. Highlight **USB 1**, press **Choose USB 1 in Files** and select the first drive under **Locations**. Open the top folder containing both **PIONEER** and **Contents** for a rekordbox export.
2. Repeat for **USB 2**. A folder remembered from an earlier build occupies USB 1. Use **Replace USB 1** or **Replace USB 2** to reassign one slot. Canceling Files leaves the current selection in place.
3. Wait for the scan. FR-OS displays USB 1 and USB 2 in the browser, on the decks and in reconnect notices. Apple’s Files picker may still show the device’s own name. The information panel shows track and playlist counts after a scan. A dash means the count is unavailable.

## Switch while mixing

- The [XDJ-RX3 manual, pages 22–23 and 36–37](https://downloads.support.alphatheta.com/manuals/XDJ_RX3_DRI1702C_manual.pdf#page=22) separates source selection, browsing and loading. In FR-OS the blue highlight lets you inspect a device. **Selected** marks the source currently feeding the browser. Tap **Use USB 1**, **Use USB 2** or the row arrow. A mapped browse encoder can highlight the source and its press can select it. BACK dismisses the source screen.
- In a track list, switch directly with the USB keys beside **SORT**. The active slot determines which library you sort. The app restores the folder, selected song, query and sort direction for each source during the session. A rescan checks for changes in the background. On a track list **MENU** also offers sorting and access to **Settings**.
- Both drives can stay attached. Switching sources leaves the loaded decks alone. Check the player’s drive number before removing media. Keep a drive connected while its songs are needed. The iPad slot switch does not perform the RX3’s hardware USB STOP operation.
- If Files won’t save access, the app shows **Temporary access**. Choose that folder again at the next launch. Reconnecting the active drive prompts a rescan. Reconnecting the other one leaves the active library in place.

## Loading a track

1. Tap **PLAYLIST** and choose a list, or tap **BROWSE** and use **TRACK**, **ARTIST**, **ALBUM**, **KEY** or **FOLDER**. The two deck overviews stay at the bottom. Use **SEARCH** to filter the current selection.
2. Tap a track. The blue row shows **LOAD** for the active left and right players. Check the numbers, then tap the destination deck’s **LOAD** button. The deck must be paused or its own channel fader must be at zero. Use **MENU → Load on a playing deck → Never** to require pause. A double tap prefers an idle deck. In 4 CH, tap the bottom deck number to change the destination on that side.
3. The browser returns to Waveform after a successful load. A blocked load keeps it open. Check the title and cue point before pressing Play. On an NS6II, VIEW opens and closes the browser. Turn BROWSE to move, press it to enter a folder and use the destination deck’s LOAD button.

## Playlists

- Build 11 reads modern OneLibrary (Device Library Plus) and legacy Device Library exports by default. Select the root containing `PIONEER/rekordbox/exportLibrary.db` or `PIONEER/rekordbox/export.pdb` and its audio. Wait for **Loading USB** to clear. Only matched tracks appear. A missing or unreadable database does not automatically reveal loose files. This filter never formats a drive.
- To browse loose MP3s too, highlight the slot with **Info** on SOURCE and enable **Load MP3s** at the top. You can also use the browser header on wider screens. The choice applies to that slot during this session. Open **BROWSE → FOLDER** for the original subfolders. Untagged tracks use their filenames. Turn the switch off to return to exported songs only.
- **Show empty** above the folder or playlist list reveals empty branches for that slot. It never enables loose audio. Parent folders containing playable tracks deeper down remain visible by default.
- USB playback no longer automatically opens Engine DJ, M3U or FR-OS manifest libraries. The export inspector and local library retain their format readers. For loose WAV, FLAC or other supported audio, copy the files to the app’s local folder or use a OneLibrary export.
- Folders and playlist names are sorted naturally, so Set 2 comes before Set 10. Playlist order and repeated tracks are retained. Tap **#** to restore the source order after sorting.
- Visible rows first look for exported ANLZ previews, then locally cached analysis. If neither is available, a background worker can stream a supported audio file with a known length to draw the waveform. Scrolling away cancels the work. ANLZ previews do not import cue points or beat grids.
- The scanner handles up to 16 export trees and 50,000 audio files per selection. To narrow the scan, select a single export folder including both its music and database.

## Device checks

With a physical iPad, test an already connected drive, a new attachment, picker cancellation, app relaunch and reconnect after moving the drive to another port. Repeat after revoking the Files permission. Confirm an unrelated drive never replaces the active library.

The app checks the two saved folders about every two seconds in the foreground. Two failed checks trigger **Source unavailable**. iPadOS does not reliably list unselected drives for apps, so use **SOURCE** for a new drive. The [system directory picker and security-scoped bookmarks](https://developer.apple.com/documentation/uikit/providing-access-to-directories) control access. No prompt grants access on its own.

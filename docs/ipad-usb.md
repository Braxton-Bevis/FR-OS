# Using a USB library on iPad

Connect the drive. In FR-OS tap **SOURCE → Choose folder**. Select the drive under **Locations** in Files and open its top folder. For a rekordbox USB that folder should contain both **PIONEER** and **Contents**. iPadOS grants access to the selected folder and its descendants.

The drive name appears as FR-OS scans. If Files hides the volume label, FR-OS uses the selected folder name. Open **FOLDER** for the export playlists and physical directories together, or **PLAYLIST** for just the lists.

- Dismissing a prompt or canceling the folder picker keeps the current library. If Files refuses access, choose the folder again.
- FR-OS tries to remember the most recent usable folder. A **Temporary access** notice means the current selection could not be saved for the next launch.
- A missing source leaves the existing track list in place. Reconnect the drive with FR-OS open. The app tries to reopen the latest saved folder and rescan it automatically. If permission has expired, choose the folder again. Scans leave loaded decks alone. Keep the drive connected while playing tracks that need it.

## Loading a track

1. Tap **PLAYLIST** and choose a list, or tap **BROWSE** and use **TRACK**, **ARTIST**, **ALBUM**, **KEY** or **FOLDER**. The two deck overviews stay at the bottom. Use **SEARCH** to filter the current selection.
2. Tap a track. The blue row shows **LOAD** for the active left and right players. Check the numbers, pause the destination deck and tap its **LOAD** button. In 4 CH, tap the bottom deck number to change the destination on that side.
3. Tap **WAVEFORM** at the top left to return to the players. Check the title and cue point before pressing Play. On an NS6II, VIEW opens and closes the browser. Turn BROWSE to move, press it to enter a folder and use the destination deck’s LOAD button.

## Playlists

- For a legacy rekordbox USB, choose the root containing **Contents** and **PIONEER**. The reader matches tracks to the legacy `PIONEER/rekordbox/export.pdb` database, including title, artist, tempo, key and nested playlists. It leaves the drive untouched.
- Choosing only **Contents** limits the app to songs and playlist files within that folder. Use **Source → Choose folder** to grant access to the root later.
- Local M3U and UTF-8 M3U8 playlists are matched to files found inside the selected folder. Paths outside the selection and network streams are skipped.
- Folders and playlist names are sorted naturally, so Set 2 comes before Set 10. Playlist order and repeated tracks are retained. Tap **#** to restore the source order after sorting.
- The iPad checks for OneLibrary / Device Library Plus (`exportLibrary.db`), legacy rekordbox (`export.pdb`) and Engine DJ (`Database2/m.db`). It uses read-only access. A recognized OneLibrary export with playlist entries takes precedence over the legacy index on the same drive. Unrecognized layouts fall back to available audio folders.
- Visible rows first look for exported ANLZ previews, then locally cached analysis. If neither is available, a background worker can stream a supported audio file with a known length to draw the waveform. Scrolling away cancels the work. ANLZ previews do not import cue points or beat grids.
- The scanner handles up to 16 export trees and 50,000 audio files per selection. To narrow the scan, select a single export folder including both its music and database.

## Device checks

With a physical iPad, test an already connected drive, a new attachment, picker cancellation, app relaunch and reconnect after moving the drive to another port. Repeat after revoking the Files permission. Confirm an unrelated drive never replaces the active library.

The app checks the saved folder about every two seconds in the foreground. Two failed checks trigger **Source unavailable**. iPadOS does not reliably list unselected drives for apps, so use **SOURCE** for a new drive. The [system directory picker and security-scoped bookmarks](https://developer.apple.com/documentation/uikit/providing-access-to-directories) control access. No prompt grants access on its own.

# Using a USB library on iPad

Connect the drive and look for it under Locations in Files. If **Drive connected** appears in FR-OS, tap **Choose folder**. You can also tap **SOURCE → Choose folder** at any time. Open the folder containing the music and playlists and confirm the selection. FR-OS can read that folder and its descendants. For exports with separate music and database folders, choose their common parent if Files allows it.

- Dismissing a prompt or canceling the folder picker keeps the current library. If Files refuses access, choose the folder again.
- FR-OS tries to remember the most recent usable folder. A **Temporary access** notice means the current selection could not be saved for the next launch.
- A missing source leaves the existing track list in place. Reconnect the drive and tap **Refresh** when the folder becomes available again. If access has expired, choose the folder again. The prompt and refresh do not load, stop or eject decks. Keep the drive connected while playing tracks that need it.

## Loading a track

1. Tap **PLAYLIST** and choose a list, or tap **BROWSE** and use **TRACK**, **ARTIST**, **ALBUM**, **KEY** or **FOLDER**. The two deck overviews stay at the bottom. Use **SEARCH** to filter the current selection.
2. Tap a track. The blue row shows **LOAD** for the active left and right players. Check the numbers, pause the destination deck and tap its **LOAD** button. In 4 CH, tap the bottom deck number to change the destination on that side.
3. Tap **WAVEFORM** at the top left to return to the players. Check the title and cue point before pressing Play. The [browser screenshot](screenshots/ipad/build-3/library.png) shows the practice source.

## Playlists

- For a legacy rekordbox USB, choose the root containing **Contents** and **PIONEER**. The reader matches tracks to the legacy `PIONEER/rekordbox/export.pdb` database, including title, artist, tempo, key and nested playlists. It leaves the drive untouched.
- Choosing only **Contents** limits the app to songs and playlist files within that folder. Use **Source → Choose folder** to grant access to the root later.
- Local M3U and UTF-8 M3U8 playlists are matched to files found inside the selected folder. Paths outside the selection and network streams are skipped.
- Folders and playlist names are sorted naturally, so Set 2 comes before Set 10. Playlist order and repeated tracks are retained. Tap **#** to restore the source order after sorting.
- OneLibrary-only exports fall back to audio folders. The iPad reader does not yet extract Device Library Plus playlists, ANLZ cue points or beat grids.

## Device checks

With a physical iPad, test an already connected drive, a new attachment, picker cancellation, app relaunch and reconnect after moving the drive to another port. Repeat after revoking the Files permission. Confirm an unrelated drive never replaces the active library.

The app checks [volumes reported by FileManager](https://developer.apple.com/documentation/foundation/filemanager/mountedvolumeurls(includingresourcevaluesforkeys:options:)) and the selected folder in the foreground about every two seconds. Two failed folder checks trigger **Source unavailable**. iPadOS may omit a drive from the volume list. Automatic alerts are best effort. The [system directory picker and security-scoped bookmarks](https://developer.apple.com/documentation/uikit/providing-access-to-directories) control access. No prompt grants access on its own.

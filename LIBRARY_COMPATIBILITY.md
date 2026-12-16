# FR-OS library compatibility

**Add USB** reads the selected drive. **Choose folder** can narrow the scan
to `Contents`. **Add files** accepts individual songs. The session library
merges matching paths and keeps the original files in place. Windows can
request a read-only drvfs mount for a removable drive missing from Ubuntu.
Existing mounts are left untouched. Stop playback and close the player before ejecting.
The test drive contained 49 audio files. Its legacy index matched 35 tracks
across two playlists. Search for a playlist name to narrow the browser.

## Browser behavior

Each window can search and sort independently, inspect the other deck's
compatible keys and nearby tempos, and add to a shared temporary tag list.
The played filter records tracks started this session. It has no minimum
play time and does not persist. The browser reads host-cached waveforms
and queues visible files with known durations up to 15 minutes for missing
analysis. Open a file in All first if a filter hides an unanalysed track.
Uncached longer recordings and unknown lengths can have blank waveforms.
The audition player streams from the selected file independently of deck
loading. See the [stereo routing warning](README.md#browse-tracks).

## What is connected

| Source | FR-OS development client | Evidence and boundaries |
| --- | --- | --- |
| Local folder or host-mounted drive | File scan and playback through openDJ | [Scanner](crates/engine/src/scan.rs) reads tags with Lofty. Its recursive search skips dot names and symlinks, descends at most 12 levels and returns at most 50,000 files per scan. |
| MP3, WAV, AIFF, FLAC, AAC, M4A and MP4 | Candidates for decoding | [Decoder](crates/engine/src/decode.rs) uses Symphonia. An M4A suffix alone cannot establish AAC profile or ALAC compatibility. Verify actual files, gapless offsets and duration before relying on a codec. |
| FAT32, exFAT and other filesystems | Host dependent | Requires a readable mount. WSL drive visibility, native Linux automount, safe ejection and live removal are separate tests. |
| Legacy Device Library | Read-only metadata from export.pdb | [FR-OS index reader](fros/export_index.py) matches discovered files to title, artist, BPM, key and playlist names. No ANLZ cues, grids or write-back. |
| OneLibrary / Device Library Plus | Audio files only, with a legacy index when present | The tested drive contains both formats. The client does not read `PIONEER/rekordbox/exportLibrary.db`. |
| rekordbox XML | Upstream import available, not enabled here | [XML parser and tests](crates/plugins/src/rekordbox/xml.rs) cover playlist folders, ratings, comments, track and cue colors, keys, tempo sections, downbeats, memory cues and loops. Test Windows paths and USB relocation before enabling it. |
| Desktop applications | No client import yet | [Upstream plug-ins](crates/plugins/src/lib.rs) include Mixxx, VirtualDJ, Serato, Traktor and djay. The [desktop rekordbox reader](crates/plugins/src/rekordbox/masterdb.rs) knows desktop ANLZ references. Desktop `master.db` and a device export have separate schemas. |
| FRipper package | Design below only | No FRipper code, database changes or conversion performed. |

The [client manifest](fros/Cargo.toml) excludes the export and desktop
import crates. Keep the upstream USB writer out of normal playback.
The [launcher environment](fros/env.sh) sets `OPENDJ_CACHE` to
`~/.cache/fr-os/opendj`. Keep this path on internal storage.
openDJ's [current cache key](crates/engine/src/cache.rs) combines path,
file size and modification time. A host-side rename can therefore miss the
cache. This is why the portable identifier below uses content.

## Read-only integration sequence

1. Mount removable storage read-only where possible. Give each mount a
   separate identity and generation. Scan in a worker. Drop stale results
   on disconnect. Close outstanding readers before allowing an eject.
2. Add an authorized XML import first. Resolve file URLs under roots explicitly
   selected for that library. Retain unresolved rows as missing. Preserve
   playlist order, duplicates and nesting. Treat imported grids and cue
   names as user edits, separate from newly inferred analysis.
3. Validate a legacy reader against a genuine exported copy, including
   `PIONEER/rekordbox/export.pdb` and referenced `.DAT` and `.EXT` files.
   Compare audio identity, variable grids, cue colors, saved loops, memory
   points, phrases and waveform alignment. Measure MP3 timing using the
   [decoder's rekordbox offset logic](crates/engine/src/decode.rs).
4. For OneLibrary, investigate the [libdjinterop 0.28.0 read-only API](https://github.com/xsco/libdjinterop/blob/d61727c5a3369f79d11b70afba6c925ddeb7f54c/include/djinterop/onelibrary/onelibrary.hpp)
   only with authorized access, its experimental SQLCipher option and an
   authorized passphrase. Do not extract or bundle keys. The [SQLite wrapper](https://github.com/xsco/libdjinterop/blob/d61727c5a3369f79d11b70afba6c925ddeb7f54c/src/djinterop/util/sqlcipher.cpp#L63-L74)
   warns that reading a WAL database can create a shared-memory file. Work
   on a consistent private snapshot of a closed database and any required
   sidecars. Reject an incomplete snapshot. Its [generated fixtures](https://github.com/xsco/libdjinterop/blob/d61727c5a3369f79d11b70afba6c925ddeb7f54c/test/djinterop/onelibrary/database_test.cpp)
   do not establish compatibility with real USB media.
5. For every importer, compare recursive file names, sizes and SHA-256
   digests before and after. Include malformed input, two volumes with
   identical labels, missing tracks, a full disk, removal during analysis
   and reattachment while another deck plays. Record every unsupported
   field. Keep edits, play history and recovery logs on internal storage.

## Proposed FRipper interchange v1.0

This is a draft for an external preparation tool. Only an explicit future
preparation operation may create `FR-OS/` on a destination. The appliance
treats that tree as read-only. Nothing belongs in another application's
database directory.

| Location relative to the volume root | Contents |
| --- | --- |
| `FR-OS/manifest.json` | UTF-8 JSON with `format="fundravers.prep"`, integer `major=1`, `minor=0`, a generation UUID, producer name and version, track index and playlists. |
| `FR-OS/objects/<digest>/track.json` | Metadata, source timeline, grids, cues, phrases and references to validated derived files. |
| `FR-OS/objects/<digest>/wave.bin` | Optional waveform v1. One 8-byte bin per millisecond, unsigned bytes for low, mid, high and full peak followed by the same RMS channels. Use the [openDJ square-root scale](crates/engine/src/track.rs), store `bins` and `bins_per_second=1000`, and regenerate coarser levels locally. |
| `FR-OS/objects/<digest>/stems/{vocals,drums,bass,other}.flac` | Optional complete set of four stereo lossless streams, same sample rate, frame count and frame zero as the decoded source. Store gain, model identifier, model weight digest and preprocessing version. |

- **Identity.** Each track index entry holds `id="sha256:<digest>"` with
  64 lowercase hexadecimal digits over the complete original file bytes,
  `size_bytes`, an array of volume-relative audio paths and the SHA-256 of
  `track.json`. Renames and moves preserve the ID. If paths fail, match by
  size then verify by digest in a worker. Byte-changing tag edits require
  revalidation. Never identify a track by title alone.
- **Timeline.** Record integer `sample_rate_hz`, `frames` and
  `decoder_version`. Use integer source PCM frames after gapless trim,
  zero-based, with exclusive region ends. Store ordered grid anchors as
  `{frame, beat, bpm}` with beat zero on a downbeat. Preserve meter, named
  hot and memory cues, optional RGB and loop ends, phrase regions, key,
  confidence, rating and comments. Keep user edits distinct from model results.
- **Playlists.** Use stable UUIDs, parent folder UUID or null, display name,
  sibling order and an ordered array of track IDs. Reject parent cycles.
- **Validity.** Every derived file has a relative path, byte size, SHA-256,
  schema revision, source ID and algorithm version. Check bounds, decoded
  lengths, hashes and root containment before accepting data. Reject absolute
  paths, traversal and symlink escapes. Ignore unknown minor fields, skip an
  unsupported major version, and invalidate only the affected artifacts when
  algorithms change. Keep playing the original mix on any stem failure.
- **Publication.** Write and verify objects before publishing a new manifest.
  Keep a previous known-good generation until a clean remount verifies the new
  one. Test interrupted writes on FAT32 and exFAT. Do not depend on power-loss
  atomicity. A corrupt manifest must fall back to ordinary folder browsing.

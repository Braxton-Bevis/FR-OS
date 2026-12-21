//! Read-only OneLibrary and Engine DJ exports. Only the export discovered
//! by the granted directory walk is opened. SQL never comes from a row.
//! Column spellings mirror crates/export/src/check/onelib.rs and the
//! workspace's Engine DJ writer. No migration, WAL or journal on the drive.
use super::{Device, Entry, HashMap, HashSet, Path, Result, Song};
use rusqlite::{types::ValueRef, Connection, OpenFlags};
use std::fmt::Write;
use std::io::Read;

/// The SQLCipher passphrase every OneLibrary stick shares, as published by
/// pyrekordbox (each byte one higher, so it isn't a plain string here).
fn passphrase() -> String {
    "s9heeos5l958941bs7dr{cll1fm7rzunc4usccy916kn85wf{75j6p9gosrszrmt"
        .bytes()
        .map(|b| (b - 1) as char)
        .collect()
}

fn open(path: &Path, engine: bool) -> Result<Connection> {
    let mut file = std::fs::File::open(path).map_err(|_| "unreadable export")?;
    let size = file.metadata().map_err(|_| "missing export")?.len();
    if !(512..=512 * 1024 * 1024).contains(&size) {
        return Err("invalid export size");
    }
    let mut head = [0; 16];
    file.read_exact(&mut head).map_err(|_| "truncated export")?;
    // Escape URI syntax in filenames, particularly '#', '%' and '?'.
    let mut uri = String::from("file:");
    for b in path.as_os_str().as_encoded_bytes() {
        if b.is_ascii_alphanumeric() || b"/.-_".contains(b) {
            uri.push(*b as char);
        } else {
            let _ = write!(uri, "%{b:02X}");
        }
    }
    uri.push_str("?mode=ro&immutable=1");
    let db = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| "cannot open export")?;
    if !engine && &head != b"SQLite format 3\0" {
        db.pragma_update(None, "key", passphrase())
            .map_err(|_| "unsupported encryption")?;
    }
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON; PRAGMA temp_store=MEMORY;")
        .map_err(|_| "invalid database")?;
    Ok(db)
}

fn norm(value: &str) -> String {
    value.replace(['_', ' ', '-'], "").to_ascii_lowercase()
}

struct Record<'a> {
    cols: &'a HashMap<String, usize>,
    row: &'a rusqlite::Row<'a>,
}

impl Record<'_> {
    fn value(&self, names: &[&str]) -> Option<ValueRef<'_>> {
        names.iter().find_map(|name| {
            self.row
                .get_ref(*self.cols.get(*name)?)
                .ok()
                .filter(|v| !matches!(v, ValueRef::Null))
        })
    }

    fn text(&self, names: &[&str]) -> String {
        match self.value(names) {
            Some(ValueRef::Text(t)) if t.len() <= 8192 => String::from_utf8_lossy(t).into_owned(),
            _ => String::new(),
        }
    }

    fn number(&self, names: &[&str]) -> u32 {
        match self.value(names) {
            Some(ValueRef::Integer(n)) => n.try_into().unwrap_or(0),
            Some(ValueRef::Text(t)) => std::str::from_utf8(t)
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            _ => 0,
        }
    }

    fn bpm(&self) -> f64 {
        let value = self.value(&["bpmx100", "bpmanalyzed", "bpm", "tempo"]);
        let n = match value {
            Some(ValueRef::Real(n)) => n,
            Some(ValueRef::Integer(n)) => n as f64,
            Some(ValueRef::Text(t)) => std::str::from_utf8(t)
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.),
            _ => 0.,
        };
        if self.cols.contains_key("bpmx100") || n > 1000. {
            n / 100.
        } else {
            n
        }
    }
}

pub(super) fn read(path: &Path, engine: bool) -> Result<Device> {
    let db = open(path, engine)?;
    let mut tables = HashMap::new();
    let err = |_| "unreadable database";
    let mut names = db.prepare("SELECT name FROM sqlite_master WHERE type='table' AND sql NOT LIKE 'CREATE VIRTUAL%' LIMIT 256").map_err(err)?;
    for row in names
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(err)?
    {
        let name = row.map_err(err)?;
        if name.len() < 64 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            tables.insert(norm(&name), name);
        }
    }
    let mut remaining = 1_000_000usize;
    let mut each =
        |aliases: &[&str], consume: &mut dyn FnMut(Record) -> Result<()>| -> Result<bool> {
            let Some(table) = aliases.iter().find_map(|alias| tables.get(*alias)) else {
                return Ok(false);
            };
            let mut stmt = db
                .prepare(&format!("SELECT * FROM \"{table}\""))
                .map_err(err)?;
            let cols = stmt
                .column_names()
                .iter()
                .enumerate()
                .map(|(i, n)| (norm(n), i))
                .collect();
            let mut rows = stmt.query([]).map_err(err)?;
            while let Some(row) = rows.next().map_err(err)? {
                remaining = remaining.checked_sub(1).ok_or("too many rows")?;
                consume(Record { cols: &cols, row })?;
            }
            Ok(true)
        };
    let mut device = Device::default();
    for (kind, target) in [
        ("artist", &mut device.artists),
        ("album", &mut device.albums),
        ("genre", &mut device.genres),
        ("key", &mut device.keys),
    ] {
        let id = format!("{kind}id");
        each(&[kind], &mut |r| {
            target.insert(r.number(&[&id, "id"]), r.text(&["name", "title"]));
            Ok(())
        })?;
    }
    if !each(&["content", "track", "tracks"], &mut |r| {
        let id = r.number(&["contentid", "id", "trackid"]);
        if id == 0 {
            return Ok(());
        }
        let mut audio = r.text(&["filepath", "path", "location"]);
        if audio.is_empty() {
            audio = format!(
                "{}/{}",
                r.text(&["folderpath"]).trim_end_matches('/'),
                r.text(&["filename"])
            );
        }
        // Engine paths are relative to the Engine Library directory.
        if engine {
            audio = audio.replace('\\', "/");
            audio = audio.strip_prefix("../").unwrap_or(&audio).to_owned();
        }
        let song = Song {
            path: audio,
            analysis: r.text(&[
                "analysisdatafilepath",
                "analysisdatapath",
                "analyzepath",
                "analysispath",
            ]),
            title: r.text(&["title", "name"]),
            artist: r.number(&["artistidartist", "artistid"]),
            album: r.number(&["albumid"]),
            genre: r.number(&["genreid"]),
            key: r.number(&["keyid"]),
            bpm: r.bpm(),
        };
        device.tracks.insert(id, song);
        device.direct.insert(
            id,
            [
                r.text(&["artist"]),
                r.text(&["album"]),
                r.text(&["genre"]),
                r.text(&["keyname", "key"]),
            ],
        );
        Ok(())
    })? {
        return Err("missing track table");
    }
    each(&["playlist"], &mut |r| {
        let id = r.number(&["playlistid", "id"]);
        let parent = r.number(&["playlistidparent", "parentid", "parentlistid"]);
        device.children.entry(parent).or_default().push((
            id,
            Entry {
                name: r.text(&["name", "title"]),
                key: format!("rekordbox:{id}"),
                folder: r.number(&["isfolder"]) != 0 || r.number(&["attribute"]) == 1,
                ..Default::default()
            },
        ));
        Ok(())
    })?;
    if engine {
        // Engine stores a linked list. Resolve each list independently and
        // reject loops, missing successors and duplicate links.
        let mut chains: HashMap<u32, HashMap<u32, (u32, u32)>> = HashMap::new();
        each(&["playlistentity"], &mut |r| {
            chains.entry(r.number(&["listid"])).or_default().insert(
                r.number(&["id"]),
                (r.number(&["trackid"]), r.number(&["nextentityid"])),
            );
            Ok(())
        })?;
        for (id, mut chain) in chains {
            let targets: HashSet<_> = chain.values().map(|&(_, next)| next).collect();
            let mut next = *chain
                .keys()
                .find(|i| !targets.contains(*i))
                .ok_or("playlist cycle")?;
            let entries = device.members.entry(id).or_default();
            while next != 0 {
                let (track, after) = chain.remove(&next).ok_or("broken playlist chain")?;
                entries.push((entries.len() as u32, track));
                next = after;
            }
            if !chain.is_empty() {
                return Err("incomplete playlist chain");
            }
        }
        let parents: HashSet<_> = device.children.keys().copied().collect();
        for group in device.children.values_mut() {
            for (id, entry) in group {
                entry.folder = parents.contains(id);
            }
        }
    } else {
        each(
            &["playlistcontent", "playlistentry", "playlistentries"],
            &mut |r| {
                device
                    .members
                    .entry(r.number(&["playlistid"]))
                    .or_default()
                    .push((
                        r.number(&["sequenceno", "trackno", "seq", "entryindex", "position"]),
                        r.number(&["contentid", "trackid"]),
                    ));
                Ok(())
            },
        )?;
        // OneLibrary can carry pad cues in the database independently of
        // its DAT/EXT files. Kind zero is a memory cue, all others protect
        // the track. A malformed optional table must not break browsing.
        if each(&["cue"], &mut |r| {
            let id = r.number(&["contentid"]);
            if id == 0 {
                return Err("invalid cue owner");
            }
            if !matches!(r.value(&["kind"]), Some(ValueRef::Integer(0))) {
                device.hot_cues.insert(id);
            }
            Ok(())
        })
        .is_err()
        {
            device.hot_cues.extend(device.tracks.keys().copied());
        }
    }
    Ok(device)
}

#[cfg(test)]
mod tests {
    use super::super::read;
    use super::*;

    #[test]
    fn one_library_reads_encrypted_nested_export_with_analyses() {
        let root = std::env::temp_dir().join(format!("fr-one-{}", std::process::id()));
        let base = root.join("Sets/USB #2 %");
        let path = base.join("PIONEER/rekordbox/exportLibrary.db");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let writer = Connection::open(&path).unwrap();
        #[cfg(target_vendor = "apple")]
        {
            writer.pragma_update(None, "key", passphrase()).unwrap();
            let version: String = writer
                .query_row("PRAGMA cipher_version", [], |r| r.get(0))
                .unwrap();
            assert!(!version.is_empty());
        }
        writer.execute_batch("
            CREATE TABLE artist(artist_id INTEGER PRIMARY KEY, name TEXT);
            CREATE TABLE album(album_id INTEGER PRIMARY KEY, name TEXT);
            CREATE TABLE genre(genre_id INTEGER PRIMARY KEY, name TEXT);
            CREATE TABLE key(key_id INTEGER PRIMARY KEY, name TEXT);
            INSERT INTO artist VALUES (1,'Night');
            INSERT INTO album VALUES (2,'Set 10');
            INSERT INTO genre VALUES (3,'Techno');
            INSERT INTO key VALUES (4,'8A');
            CREATE TABLE content(content_id INTEGER PRIMARY KEY, title TEXT, artist_id_artist INTEGER, album_id INTEGER, genre_id INTEGER, key_id INTEGER, bpmx100 INTEGER, path TEXT, analysisDataFilePath TEXT);
            INSERT INTO content VALUES (17, 'First',1,2,3,4,12950,'/Contents/a.mp3','/PIONEER/USBANLZ/000/ANLZ0000.DAT');
            INSERT INTO content VALUES (21, 'Last',1,2,3,4,12300,'/Contents/b.mp3','../../forbidden.DAT');
            CREATE TABLE cue(cue_id INTEGER PRIMARY KEY, content_id INTEGER, kind INTEGER);
            INSERT INTO cue VALUES (1,17,0),(2,17,8),(3,21,0);
            CREATE TABLE playlist(playlist_id INTEGER PRIMARY KEY, name TEXT, playlist_id_parent INTEGER, attribute INTEGER);
            INSERT INTO playlist VALUES (8,'Live',0,1),(9,'Show',8,0);
            CREATE TABLE playlist_content(playlist_id INTEGER,content_id INTEGER, sequenceNo INTEGER);
            INSERT INTO playlist_content VALUES (9,17,2),(9,21,1),(9,21,3),(9,777,4);
        ").unwrap();
        drop(writer);
        let original = std::fs::read(&path).unwrap();
        #[cfg(target_vendor = "apple")]
        assert!(!original.starts_with(b"SQLite format 3"));
        let files = [
            base.join("Contents/a.mp3"),
            base.join("Contents/b.mp3"),
            root.join("Contents/b.mp3"),
        ];
        let dat = base.join("PIONEER/USBANLZ/000/ANLZ0000.DAT");
        let candidates = [
            path.clone(),
            dat.clone(),
            base.join("PIONEER/rekordbox/export.pdb"),
        ];
        let index = read(&root, &files, &candidates);
        let usb = super::super::usb(&root, &files, &candidates);
        assert_eq!(usb.tags.len(), 2);
        assert!(usb.tags[&0].has_hot_cues);
        assert!(!usb.tags[&1].has_hot_cues);
        assert_eq!(usb.analysis.get(&files[0]), Some(&dat));
        assert!(!super::super::usb_visible(&usb, 2, &files[2], false));
        assert!(super::super::usb_visible(&usb, 2, &files[2], true));
        assert!(index.note.contains("OneLibrary"), "{}", index.note);
        assert_eq!(index.tags.len(), 2);
        let tags = &index.tags[&0];
        assert_eq!(tags.title, "First");
        assert_eq!(tags.artist, "Night");
        assert_eq!(tags.album, "Set 10");
        assert_eq!(tags.genre, "Techno");
        assert_eq!(tags.key, "8A");
        assert_eq!(tags.bpm, 129.5);
        assert_eq!(index.analysis.len(), 1);
        assert_eq!(index.analysis[&files[0]], dat);
        assert_eq!(index.rekordbox[0].name, "Sets/USB #2 %");
        assert_eq!(index.rekordbox[1].name, "Live");
        assert_eq!(index.rekordbox[2].name, "Show");
        assert_eq!(index.rekordbox[2].tracks, [1, 0, 1]);
        assert!(open(&path, false)
            .unwrap()
            .execute_batch("DROP TABLE content")
            .is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn engine_uses_linked_entity_order_and_skips_ungranted_paths() {
        let root = std::env::temp_dir().join(format!("fr-engine-{}", std::process::id()));
        let path = root.join("Engine Library/Database2/m.db");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let writer = Connection::open(&path).unwrap();
        writer.execute_batch("
            CREATE TABLE Track (id INTEGER, path TEXT, artist TEXT, title TEXT, bpmAnalyzed REAL);
            INSERT INTO Track VALUES (5,'../Contents/a.mp3','Mix','Entry 1',125.5),(6,'../Contents/b.mp3','Mix','Entry 2',129),(7,'../../outside.mp3','','',0);
            CREATE TABLE Playlist (id INTEGER,title TEXT,parentListId INTEGER);
            INSERT INTO Playlist VALUES (1,'Set',0);
            CREATE TABLE PlaylistEntity(id INTEGER, listId INTEGER, trackId INTEGER, nextEntityId INTEGER);
            INSERT INTO PlaylistEntity VALUES (5,1,5,0),(8,1,6,5);
        ").unwrap();
        drop(writer);
        let files = [root.join("Contents/a.mp3"), root.join("Contents/b.mp3")];
        let index = read(&root, &files, std::slice::from_ref(&path));
        assert_eq!(index.tags.len(), 2, "{}", index.note);
        assert_eq!(index.tags[&0].artist, "Mix");
        assert_eq!(index.tags[&0].bpm, 125.5);
        assert_eq!(index.engine[0].tracks, [1, 0]);
        std::fs::remove_dir_all(root).unwrap();
    }
}

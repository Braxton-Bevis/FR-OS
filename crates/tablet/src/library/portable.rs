//! Read-only USB and local playlists, using only files found by the folder scan.
//! Membership uses the file's index before the browser sorts by artist/title.
//! The DeviceSQL offsets and live page walk follow fros/export_index.py.
//! No file is opened from a path supplied by a playlist or an index.

#[path = "export_db.rs"]
mod export_db;
#[path = "manifest.rs"]
pub mod manifest;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Tags {
    pub has_hot_cues: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub bpm: f64,
    pub key: String,
}

#[derive(Default)]
pub struct Entry {
    pub key: String,
    pub name: String,
    pub folder: bool,
    pub depth: i32,
    pub tracks: Vec<usize>,
}

#[derive(Default)]
pub struct Sources {
    pub portable: HashMap<usize, manifest::Item>,
    pub tags: HashMap<usize, Tags>,
    pub analysis: HashMap<PathBuf, PathBuf>,
    pub engine: Vec<Entry>,
    pub rekordbox: Vec<Entry>,
    pub local: Vec<Entry>,
    pub note: String,
}

// Numeric chunks compare by value so Set 2 precedes Set 10.
pub fn sort_key(name: &str) -> String {
    use std::fmt::Write;
    let mut key = String::new();
    let lower = name.to_lowercase();
    let mut tail = lower.as_str();
    while !tail.is_empty() {
        let n = tail.bytes().take_while(u8::is_ascii_digit).count();
        if n != 0 {
            let digits = tail[..n].trim_start_matches('0');
            let _ = write!(&mut key, "0{:08}{digits}", digits.len());
            tail = &tail[n..];
        }
        let text = tail
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(tail.len());
        key.push_str(&tail[..text]);
        tail = &tail[text..];
    }
    key
}

struct Files<'a> {
    root: &'a Path,
    paths: &'a [PathBuf],
    exact: HashMap<&'a Path, usize>,
    folded: HashMap<String, Option<usize>>,
}

impl<'a> Files<'a> {
    fn new(root: &'a Path, files: &'a [PathBuf]) -> Self {
        let mut exact = HashMap::new();
        let mut folded = HashMap::new();
        for (i, path) in files.iter().enumerate() {
            if let Ok(rel) = path.strip_prefix(root) {
                exact.insert(rel, i);
                folded
                    .entry(rel.to_string_lossy().to_lowercase())
                    .and_modify(|x| *x = None)
                    .or_insert(Some(i));
            }
        }
        Self {
            root,
            paths: files,
            exact,
            folded,
        }
    }

    fn find(&self, base: &Path, raw: &str) -> Option<usize> {
        let path = raw.replace('\\', "/");
        let decoded;
        let path = if let Some(uri) = path.strip_prefix("file://") {
            let local = uri.strip_prefix("localhost").unwrap_or(uri);
            if !local.starts_with('/') {
                return None;
            }
            let mut bytes = local.bytes();
            let mut out = Vec::new();
            while let Some(byte) = bytes.next() {
                out.push(if byte == b'%' {
                    let hi = char::from(bytes.next()?).to_digit(16)?;
                    let lo = char::from(bytes.next()?).to_digit(16)?;
                    (hi * 16 + lo) as u8
                } else {
                    byte
                });
            }
            decoded = String::from_utf8(out).ok()?;
            decoded.as_str()
        } else {
            path.as_str()
        };
        let path = if path.as_bytes().get(1) == Some(&b':') && path.get(2..3) == Some("/") {
            &path[2..]
        } else {
            path
        };
        if path.contains(':') || path.chars().any(char::is_control) || path.starts_with("//") {
            return None;
        }
        let mut relative = if path.starts_with('/') {
            PathBuf::new()
        } else {
            base.to_path_buf()
        };
        let path = Path::new(path)
            .strip_prefix(self.root)
            .unwrap_or_else(|_| Path::new(path));
        for part in path.components() {
            use std::path::Component::*;
            match part {
                Normal(s) => relative.push(s),
                ParentDir if !relative.pop() => return None,
                Prefix(_) => return None,
                _ => {}
            }
        }
        let lookup = |p: &Path| {
            self.exact.get(p).copied().or_else(|| {
                self.folded
                    .get(&p.to_string_lossy().to_lowercase())
                    .copied()
                    .flatten()
            })
        };
        lookup(&relative).or_else(|| {
            // Some HFS+ exports hide PIONEER even though the stored analysis
            // paths retain the plain name. Resolve only enumerated entries.
            let mut components = relative.components();
            let first = components.next()?.as_os_str();
            if first.eq_ignore_ascii_case("PIONEER") {
                return lookup(&Path::new(".PIONEER").join(components.as_path()));
            }
            if first.eq_ignore_ascii_case(".PIONEER") {
                return lookup(&Path::new("PIONEER").join(components.as_path()));
            }
            // A playlist copied inside Contents may still use /Contents/...
            // Match its first component without probing a sibling of the grant.
            if !self.root.file_name()?.eq_ignore_ascii_case("Contents") {
                return None;
            }
            let mut parts = relative.components();
            if !parts.next()?.as_os_str().eq_ignore_ascii_case("Contents") {
                return None;
            }
            lookup(parts.as_path())
        })
    }
}

type Result<T> = std::result::Result<T, &'static str>;

fn read_limited(path: &Path, max: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    let file = std::fs::File::open(path).map_err(|_| "unreadable file")?;
    file.take((max + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|_| "read failed")?;
    if data.len() > max {
        return Err("file too large");
    }
    Ok(data)
}

/// USB performance browsing accepts matched modern and legacy rekordbox rows by
/// default. Preserve the original file indices used by each playlist.
/// Local collections and the export inspector still accept all formats.
pub fn usb(root: &Path, audio: &[PathBuf], sidecars: &[PathBuf]) -> Sources {
    let index: Vec<_> = sidecars
        .iter()
        .filter(|p| {
            p.file_name().is_some_and(|n| {
                n.eq_ignore_ascii_case("exportLibrary.db") || n.eq_ignore_ascii_case("export.pdb")
            }) || p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dat"))
        })
        .cloned()
        .collect();
    let mut found = read(root, audio, &index);
    if found.tags.is_empty() {
        found.note = "No matching rekordbox tracks".into();
    }
    found
}

/// The export tree arrives in depth-first order. Keep exactly the ancestors
/// of populated lists, without conflating two folders with the same name.
pub fn hide_empty(entries: &mut Vec<Entry>) {
    let mut child_depth = 0;
    entries.reverse();
    entries.retain(|entry| {
        let populated = !entry.tracks.is_empty() || (entry.folder && child_depth > entry.depth);
        if populated {
            child_depth = entry.depth;
        }
        populated
    });
    entries.reverse();
}

pub fn usb_visible(index: &Sources, i: usize, path: &Path, loose: bool) -> bool {
    index.tags.contains_key(&i)
        || (loose
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("mp3")))
}

pub fn read(root: &Path, audio: &[PathBuf], sidecars: &[PathBuf]) -> Sources {
    let mut result = Sources::default();
    if sidecars.is_empty() {
        return result;
    }
    let files = Files::new(root, audio);
    let mut notes = Vec::new();
    // For each exported tree, try its newer database before its legacy
    // sibling. Detect nested exports without scanning outside the grant.
    let mut exports: BTreeMap<(PathBuf, bool), [Option<&Path>; 2]> = BTreeMap::new();
    let mut budget = 16 * 1024 * 1024;
    let mut skipped = 0;
    for file in sidecars {
        let Ok(rel) = file.strip_prefix(root) else {
            continue;
        };
        let name = rel.to_string_lossy();
        let lower = name.to_ascii_lowercase().replace('\\', "/");
        match lower.rsplit('/').next().unwrap_or("") {
            "export.pdb" | "exportlibrary.db" | "m.db" => {
                let Some(container) = file.parent() else {
                    continue;
                };
                let Some(vendor) = container.parent() else {
                    continue;
                };
                let Some(base) = vendor.parent().filter(|base| base.starts_with(root)) else {
                    continue;
                };
                let engine = lower.ends_with("/m.db");
                let Some(parent) = container.file_name() else {
                    continue;
                };
                let Some(dir) = vendor.file_name() else {
                    continue;
                };
                let valid = if engine {
                    dir.eq_ignore_ascii_case("Engine Library")
                        && parent.eq_ignore_ascii_case("Database2")
                } else {
                    (dir.eq_ignore_ascii_case("PIONEER") || dir.eq_ignore_ascii_case(".PIONEER"))
                        && parent.eq_ignore_ascii_case("rekordbox")
                };
                if valid {
                    let slot = usize::from(lower.ends_with(".pdb"));
                    exports.entry((base.to_owned(), engine)).or_default()[slot] = Some(file);
                }
            }
            _ if lower.ends_with(".m3u") || lower.ends_with(".m3u8") => {
                if budget == 0 {
                    skipped += 1;
                    continue;
                }
                let Ok(data) = read_limited(file, budget.min(4 * 1024 * 1024)) else {
                    skipped += 1;
                    continue;
                };
                budget -= data.len();
                let Ok(text) = std::str::from_utf8(&data) else {
                    skipped += 1;
                    continue;
                };
                let parent = rel.parent().unwrap_or(Path::new(""));
                let tracks: Vec<_> = text
                    .trim_start_matches('\u{feff}')
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty() && !line.starts_with('#') && line.len() <= 4096)
                    .filter_map(|line| files.find(parent, line))
                    .take(50_000)
                    .collect();
                if tracks.is_empty() {
                    skipped += 1;
                    continue;
                }
                result.local.push(Entry {
                    key: format!("m3u:{name}"),
                    name: rel.with_extension("").to_string_lossy().into_owned(),
                    depth: 1,
                    tracks,
                    ..Default::default()
                });
            }
            _ => {}
        }
    }
    let count = exports.len();
    for ((base, engine), candidates) in exports.into_iter().take(16) {
        let audio_index = Files::new(&base, audio);
        let analysis_index = Files::new(&base, sidecars);
        let mut errors = Vec::new();
        let mut selected = None;
        for (slot, path) in candidates.into_iter().enumerate() {
            let Some(path) = path else { continue };
            let (name, device) = if slot == 1 {
                (
                    "rekordbox",
                    read_limited(path, 128 * 1024 * 1024).and_then(|data| Device::parse(&data)),
                )
            } else {
                (
                    if engine { "Engine DJ" } else { "OneLibrary" },
                    export_db::read(path, engine),
                )
            };
            match device.and_then(|db| db.resolve(&audio_index, &analysis_index)) {
                Ok(index) if !index.tags.is_empty() => {
                    let populated = index.rekordbox.iter().any(|p| !p.tracks.is_empty());
                    if selected.is_none() || populated {
                        selected = Some((name, index));
                    }
                    if populated {
                        break;
                    }
                }
                Ok(_) => errors.push(format!("{name} · no matching files")),
                Err(why) => errors.push(format!("{name} · {why}")),
            }
        }
        let Some((name, mut index)) = selected else {
            notes.push(format!("{} · using folders", errors.join(" · ")));
            continue;
        };
        let lists = index.rekordbox.iter().filter(|entry| !entry.folder).count();
        notes.push(format!(
            "{name} · {lists} playlists · {} matched tracks",
            index.tags.len()
        ));
        let target = if engine {
            &mut result.engine
        } else {
            &mut result.rekordbox
        };
        let prefix = base.strip_prefix(root).unwrap_or(&base).to_string_lossy();
        if !prefix.is_empty() && !index.rekordbox.is_empty() {
            target.push(Entry {
                key: format!("export:{name}:{prefix}"),
                name: prefix.to_string(),
                folder: true,
                depth: 1,
                ..Default::default()
            });
        }
        for entry in &mut index.rekordbox {
            entry.depth += i32::from(!prefix.is_empty());
            entry.key = format!("{}:{name}:{prefix}", entry.key);
        }
        target.extend(index.rekordbox);
        result.analysis.extend(index.analysis);
        for (id, tags) in index.tags {
            result
                .tags
                .entry(id)
                .and_modify(|existing| existing.has_hot_cues |= tags.has_hot_cues)
                .or_insert(tags);
        }
    }
    if count > 16 {
        notes.push("Only the first 16 exports were read".into());
    }
    if !result.local.is_empty() {
        result.local.sort_by_cached_key(|p| sort_key(&p.name));
        notes.push(format!("{} local playlists", result.local.len()));
    }
    for path in sidecars
        .iter()
        .filter(|p| {
            p.starts_with(root)
                && p.file_name()
                    .is_some_and(|x| x.eq_ignore_ascii_case("library.json"))
        })
        .take(16)
    {
        if let Some(n) = manifest::load(path, audio, &mut result) {
            notes.push(format!("FR-AZ · {n} matched tracks"));
        } else {
            skipped += 1;
        }
    }
    if skipped > 0 {
        notes.push(format!("{skipped} playlists skipped"));
    }
    result.note = notes.join(" · ");
    result
}

/// Reopen each database independently, even when both are present.
pub fn inspect(
    root: &Path,
    audio: &[PathBuf],
    sidecars: &[PathBuf],
    mut readable_wave: impl FnMut(&Path) -> bool,
) -> Vec<(String, usize, usize, usize, usize, usize)> {
    let files = Files::new(root, audio);
    let anlz = Files::new(root, sidecars);
    let mut reports = Vec::new();
    for p in sidecars {
        let Some(base) = p.parent().and_then(Path::parent).and_then(Path::parent) else {
            continue;
        };
        if base != root {
            continue;
        }
        let file = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let Some(layout) = p.strip_prefix(root).ok().and_then(Path::to_str) else {
            continue;
        };
        let layout = layout.replace('\\', "/").to_ascii_lowercase();
        let valid = match file.as_str() {
            "m.db" => layout == "engine library/database2/m.db",
            "export.pdb" | "exportlibrary.db" => {
                layout == format!("pioneer/rekordbox/{file}")
                    || layout == format!(".pioneer/rekordbox/{file}")
            }
            _ => false,
        };
        if !valid {
            continue;
        }
        let (name, db) = match file.as_str() {
            "export.pdb" => (
                "Legacy",
                read_limited(p, 128 * 1024 * 1024).and_then(|data| Device::parse(&data)),
            ),
            "exportlibrary.db" => ("OneLibrary", export_db::read(p, false)),
            "m.db" => ("Engine DJ", export_db::read(p, true)),
            _ => continue,
        };
        let total = db.as_ref().map_or(0, |d| d.tracks.len());
        let resolved = db
            .and_then(|d| d.resolve(&files, &anlz))
            .unwrap_or_default();
        // An unrelated preview elsewhere on the media must never compensate
        // for a broken or duplicate reference in this particular database.
        let unique: HashSet<_> = resolved.analysis.values().collect();
        let waves = unique
            .into_iter()
            .filter(|p| readable_wave(p.as_path()))
            .count();
        reports.push((
            name.into(),
            total,
            resolved.tags.len(),
            resolved.analysis.len(),
            waves,
            resolved.rekordbox.iter().filter(|p| !p.folder).count(),
        ));
    }
    reports
}

fn u16_at(data: &[u8], offset: usize) -> Result<usize> {
    let bytes = data.get(offset..offset + 2).ok_or("short row")?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]) as usize)
}

fn word(data: &[u8], offset: usize) -> Result<u32> {
    let bytes = data.get(offset..offset + 4).ok_or("short row")?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}

fn string(row: &[u8], offset: usize) -> Result<String> {
    let data = row.get(offset..).ok_or("bad string offset")?;
    let kind = *data.first().ok_or("empty string header")?;
    let (header, length) = match kind {
        1 => return Ok(String::new()),
        n if n & 1 != 0 => (1, (n >> 1) as usize),
        0x40 | 0x90 => (4, u16_at(data, 1)?),
        _ => return Err("unknown string type"),
    };
    let bytes = data
        .get(header..length)
        .filter(|b| b.len() <= 8192)
        .ok_or("bad string length")?;
    let value = if kind == 0x90 {
        let (pairs, remainder) = bytes.as_chunks::<2>();
        if !remainder.is_empty() {
            return Err("bad UTF-16 length");
        }
        let units: Vec<_> = pairs.iter().copied().map(u16::from_le_bytes).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    Ok(value.trim_end_matches('\0').to_owned())
}

struct Song {
    path: String,
    analysis: String,
    title: String,
    artist: u32,
    album: u32,
    genre: u32,
    key: u32,
    bpm: f64,
}

#[derive(Default)]
struct Device {
    hot_cues: HashSet<u32>,
    tracks: HashMap<u32, Song>,
    direct: HashMap<u32, [String; 4]>,
    artists: HashMap<u32, String>,
    albums: HashMap<u32, String>,
    genres: HashMap<u32, String>,
    keys: HashMap<u32, String>,
    // Playlists grouped by parent, including folders.
    children: HashMap<u32, Vec<(u32, Entry)>>,
    members: HashMap<u32, Vec<(u32, u32)>>,
}

impl Device {
    fn parse(data: &[u8]) -> Result<Self> {
        let size = word(data, 4)? as usize;
        let tables = word(data, 8)? as usize;
        if !(512..=65536).contains(&size)
            || !data.len().is_multiple_of(size)
            || tables == 0
            || tables > (size - 28) / 16
        {
            return Err("invalid header");
        }
        let mut index = Self::default();
        let mut visited = HashSet::new();
        let mut remaining = 1_000_000usize;
        for table in 0..tables {
            let offset = 28 + 16 * table;
            let kind = word(data, offset)?;
            if !matches!(kind, 0..=3 | 5 | 7 | 8) {
                continue;
            }
            let mut page = word(data, offset + 8)?;
            let last = word(data, offset + 12)?;
            while page != 0 {
                if page as usize >= data.len() / size || !visited.insert(page) {
                    return Err("invalid page chain");
                }
                let offset = page as usize * size;
                let p = &data[offset..offset + size];
                if word(p, 4)? != page || word(p, 8)? != kind {
                    return Err("page type mismatch");
                }
                if p[27] & 0x40 == 0 {
                    let count = u16_at(p, 24)? & 0x1fff;
                    let end = size
                        .checked_sub(count * 2 + 4 * count.div_ceil(16))
                        .filter(|&n| n >= 40)
                        .ok_or("invalid row index")?;
                    let mut offsets = Vec::new();
                    for i in 0..count {
                        let base = size - 36 * (i / 16);
                        if u16_at(p, base - 4)? & (1 << (i % 16)) != 0 {
                            offsets.push(40 + u16_at(p, base - 6 - 2 * (i % 16))?);
                        }
                    }
                    remaining = remaining
                        .checked_sub(offsets.len())
                        .ok_or("too many rows")?;
                    offsets.sort_unstable();
                    offsets.push(end);
                    for pair in offsets.windows(2) {
                        if pair[0] >= pair[1] || pair[1] > end {
                            return Err("invalid row offset");
                        }
                        index.insert(kind, &p[pair[0]..pair[1]])?;
                    }
                }
                if page == last {
                    break;
                }
                page = word(p, 12)?;
                if page == 0 {
                    return Err("truncated page chain");
                }
            }
        }
        Ok(index)
    }

    fn insert(&mut self, kind: u32, row: &[u8]) -> Result<()> {
        match kind {
            0 => {
                let id = word(row, 72)?;
                let track = Song {
                    path: string(row, u16_at(row, 134)?)?,
                    title: string(row, u16_at(row, 128)?)?,
                    analysis: string(row, u16_at(row, 122)?).unwrap_or_default(),
                    artist: word(row, 68)?,
                    album: word(row, 64)?,
                    genre: word(row, 60)?,
                    key: word(row, 32)?,
                    bpm: word(row, 56)? as f64 / 100.,
                };
                self.tracks.insert(id, track);
            }
            1 => {
                self.genres.insert(word(row, 0)?, string(row, 4)?);
            }
            3 => {
                let offset = if u16_at(row, 0)? & 4 != 0 {
                    u16_at(row, 22)?
                } else {
                    *row.get(21).ok_or("short album")? as usize
                };
                self.albums.insert(word(row, 12)?, string(row, offset)?);
            }
            2 => {
                let offset = if u16_at(row, 0)? & 4 != 0 {
                    u16_at(row, 10)?
                } else {
                    *row.get(9).ok_or("short artist")? as usize
                };
                self.artists.insert(word(row, 4)?, string(row, offset)?);
            }
            5 => {
                self.keys.insert(word(row, 0)?, string(row, 8)?);
            }
            7 => {
                let id = word(row, 12)?;
                self.children.entry(word(row, 0)?).or_default().push((
                    id,
                    Entry {
                        name: string(row, 20)?,
                        key: format!("rekordbox:{id}"),
                        folder: word(row, 16)? != 0,
                        ..Default::default()
                    },
                ));
            }
            8 => self
                .members
                .entry(word(row, 8)?)
                .or_default()
                .push((word(row, 0)?, word(row, 4)?)),
            _ => {}
        }
        Ok(())
    }

    fn resolve(mut self, files: &Files, analysis: &Files) -> Result<Sources> {
        let mut result = Sources::default();
        let mut ids = HashMap::new();
        for (id, song) in self.tracks {
            let Some(file) = files.find(Path::new(""), &song.path) else {
                continue;
            };
            ids.insert(id, file);
            if let Some(sidecar) = analysis.find(Path::new(""), &song.analysis) {
                let path = &analysis.paths[sidecar];
                if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("dat"))
                {
                    result
                        .analysis
                        .insert(files.paths[file].clone(), path.clone());
                }
            }
            let [artist, album, genre, key] = self.direct.remove(&id).unwrap_or_default();
            let has_hot_cues = self.hot_cues.contains(&id)
                || result.tags.get(&file).is_some_and(|t| t.has_hot_cues);
            result.tags.insert(
                file,
                Tags {
                    has_hot_cues,
                    title: song.title,
                    artist: self.artists.get(&song.artist).cloned().unwrap_or(artist),
                    album: self.albums.get(&song.album).cloned().unwrap_or(album),
                    genre: self.genres.get(&song.genre).cloned().unwrap_or(genre),
                    key: self.keys.get(&song.key).cloned().unwrap_or(key),
                    bpm: song.bpm,
                },
            );
        }
        for group in self.children.values_mut() {
            group.sort_by_cached_key(|(_, p)| (!p.folder, sort_key(&p.name)));
        }
        let mut seen = HashSet::new();
        let mut stack = vec![(0u32, 0i32, None)];
        while let Some((parent, depth, node)) = stack.pop() {
            if let Some(children) = self.children.remove(&parent) {
                if depth >= 32 {
                    return Err("playlist nesting too deep");
                }
                // Emit this level in depth-first order, with sibling folders first.
                for (id, entry) in children.into_iter().rev() {
                    if id == 0 || !seen.insert(id) {
                        return Err("duplicate playlist");
                    }
                    stack.push((id, depth + 1, Some(entry)));
                }
            }
            if let Some(mut entry) = node {
                entry.depth = depth;
                let mut members = self.members.remove(&parent).unwrap_or_default();
                members.sort_by_key(|(order, _)| *order);
                entry.tracks = members
                    .into_iter()
                    .filter_map(|(_, id)| ids.get(&id).copied())
                    .collect();
                result.rekordbox.push(entry);
            }
        }
        if !self.children.is_empty() {
            return Err("broken playlist hierarchy");
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(row: &mut [u8], at: usize, n: u32) {
        row[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }

    fn text(row: &mut Vec<u8>, name: &str) {
        row.push(1 | (((name.len() + 1) as u8) << 1));
        row.extend_from_slice(name.as_bytes());
    }

    // Five synthetic DeviceSQL tables, no audio or user metadata.
    fn fixture() -> Vec<u8> {
        let mut db = vec![0u8; 6 * 512];
        put(&mut db, 4, 512);
        put(&mut db, 8, 5);
        let mut page = |index: usize, kind: u32, rows: Vec<Vec<u8>>| {
            let table = 28 + (index - 1) * 16;
            put(&mut db, table, kind);
            put(&mut db, table + 8, index as u32);
            put(&mut db, table + 12, index as u32);
            let p = &mut db[index * 512..(index + 1) * 512];
            put(p, 4, index as u32);
            put(p, 8, kind);
            put(p, 24, rows.len() as u32);
            let mut next = 40;
            for (i, row) in rows.iter().enumerate() {
                p[508] |= 1 << i;
                let base = 506 - 2 * i;
                p[base..base + 2].copy_from_slice(&((next - 40) as u16).to_le_bytes());
                p[next..next + row.len()].copy_from_slice(row);
                next += row.len();
            }
        };
        let song = |id, title: &str, path: &str| {
            let mut row = vec![0; 136];
            put(&mut row, 72, id);
            put(&mut row, 56, 12550);
            put(&mut row, 68, 22);
            put(&mut row, 32, 45);
            row[128] = 136;
            text(&mut row, title);
            row[134] = row.len() as u8;
            text(&mut row, path);
            if id == 1 {
                row[122] = row.len() as u8;
                text(&mut row, "/PIONEER/USBANLZ/000/ANLZ0000.DAT");
            }
            row
        };
        page(
            1,
            0,
            vec![
                song(1, "First", "/Contents/A.wav"),
                song(2, "Second", "/Contents/B.wav"),
            ],
        );
        let mut artist = vec![0; 10];
        put(&mut artist, 4, 22);
        artist[9] = 10;
        text(&mut artist, "Artist");
        page(2, 2, vec![artist]);
        let mut key = vec![0; 8];
        put(&mut key, 0, 45);
        text(&mut key, "Am");
        page(3, 5, vec![key]);
        let listing = |id, parent, folder, name: &str| {
            let mut row = vec![0; 20];
            put(&mut row, 12, id);
            put(&mut row, 0, parent);
            put(&mut row, 16, folder);
            text(&mut row, name);
            row
        };
        page(
            4,
            7,
            vec![
                listing(20, 10, 0, "Set 10"),
                listing(10, 0, 1, "Shows"),
                listing(30, 10, 0, "set 2"),
            ],
        );
        let member = |n, id| {
            let mut row = vec![0; 12];
            put(&mut row, 0, n);
            put(&mut row, 4, id);
            put(&mut row, 8, 20);
            row
        };
        page(
            5,
            8,
            vec![member(2, 1), member(1, 2), member(3, 77), member(4, 2)],
        );
        db
    }

    #[test]
    fn device_sql_maps_folders_metadata_and_order_including_repeats() {
        let root = Path::new("/usb");
        let files = [root.join("Contents/a.wav"), root.join("Contents/B.wav")];
        let analysis = [root.join(".PIONEER/USBANLZ/000/ANLZ0000.DAT")];
        let db = Device::parse(&fixture())
            .unwrap()
            .resolve(&Files::new(root, &files), &Files::new(root, &analysis))
            .unwrap();
        assert_eq!(db.analysis[&files[0]], analysis[0]);
        assert_eq!(db.tags[&0].artist, "Artist");
        assert_eq!(db.tags[&0].key, "Am");
        assert_eq!(db.tags[&0].bpm, 125.5);
        assert_eq!(db.tags[&1].title, "Second");
        assert_eq!(
            db.rekordbox
                .iter()
                .map(|p| (p.name.as_str(), p.depth))
                .collect::<Vec<_>>(),
            [("Shows", 1), ("set 2", 2), ("Set 10", 2)]
        );
        assert_eq!(db.rekordbox[2].tracks, [1, 0, 1]);
    }

    #[test]
    fn bad_chains_and_bounds_fail_without_following_pointers() {
        let mut data = fixture();
        put(&mut data, 40, 2);
        put(&mut data, 512 + 12, 1);
        assert!(Device::parse(&data).is_err());
        let mut data = fixture();
        data[512 + 506..512 + 508].fill(255);
        assert!(Device::parse(&data).is_err());
        for n in 0..512 {
            assert!(Device::parse(&data[..n]).is_err());
        }
        let mut data = fixture();
        put(&mut data, 4 * 512 + 40 + 27, 10);
        assert!(Device::parse(&data)
            .unwrap()
            .resolve(
                &Files::new(Path::new("/"), &[]),
                &Files::new(Path::new("/"), &[])
            )
            .is_err());
    }

    #[test]
    fn deleted_rows_and_utf16_are_handled() {
        let mut data = fixture();
        data[5 * 512 + 508] &= !1;
        let root = Path::new("/usb");
        let files = [root.join("Contents/A.wav"), root.join("Contents/B.wav")];
        let db = Device::parse(&data)
            .unwrap()
            .resolve(&Files::new(root, &files), &Files::new(root, &[]))
            .unwrap();
        assert_eq!(db.rekordbox[2].tracks, [1, 1]);
        assert_eq!(string(&[0x90, 8, 0, 0, 0xe9, 0, 0, 0], 0).unwrap(), "é");
    }

    #[test]
    fn file_urls_decode_only_for_scanned_local_files() {
        let root = Path::new("/usb");
        let audio = [
            root.join("Contents/My song.wav"),
            root.join("Contents/100%.wav"),
        ];
        let files = Files::new(root, &audio);
        let resolve = |path| files.find(Path::new(""), path);
        assert_eq!(resolve("file:///Contents/My%20song.wav"), Some(0));
        assert_eq!(
            resolve("file://localhost/usb/Contents/My%20song.wav"),
            Some(0)
        );
        assert_eq!(resolve("/Contents/100%.wav"), Some(1));
        assert_eq!(resolve("file://remote/Contents/My%20song.wav"), None);
        assert_eq!(resolve("file:///../Contents/My%20song.wav"), None);
        assert_eq!(resolve("file:///%2e%2e/Contents/My%20song.wav"), None);
        assert_eq!(resolve("file:///Contents/100%.wav"), None);
    }

    #[test]
    fn usb_keeps_only_ancestors_of_playable_lists() {
        let mut entries: Vec<_> = [
            (1, true),
            (2, true),
            (3, false),
            (2, true),
            (3, false),
            (1, true),
            (2, false),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (depth, folder))| Entry {
            depth,
            folder,
            name: i.to_string(),
            tracks: if i == 4 { vec![1, 1] } else { vec![] },
            ..Default::default()
        })
        .collect();
        hide_empty(&mut entries);
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["0", "3", "4"]
        );
        assert_eq!(entries[2].tracks, [1, 1]);
    }

    #[test]
    fn usb_excludes_unmatched_files_unless_mp3_is_requested() {
        let mut source = Sources::default();
        source.tags.insert(2, Tags::default());
        assert!(usb_visible(
            &source,
            2,
            Path::new("Export/Set/song.wav"),
            false
        ));
        assert!(!usb_visible(&source, 0, Path::new("A/no tags.mp3"), false));
        assert!(usb_visible(&source, 0, Path::new("A/no tags.MP3"), true));
        assert!(!usb_visible(&source, 1, Path::new("A/other.wav"), true));
        assert!(!usb_visible(&source, 1, Path::new("A/song.mp3.tmp"), true));
    }

    #[test]
    fn local_lists_survive_unsupported_or_damaged_export() {
        let dir = std::env::temp_dir().join(format!("fr-os-usb-{}", std::process::id()));
        let db = dir.join("PIONEER/rekordbox/export.pdb");
        let modern = db.with_file_name("exportLibrary.db");
        let playlist = dir.join("Set.m3u");
        let audio = [dir.join("Contents/A.wav"), dir.join("Contents/B.wav")];
        std::fs::create_dir_all(db.parent().unwrap()).unwrap();
        std::fs::write(&playlist, "Contents/A.wav").unwrap();
        std::fs::write(&db, fixture()).unwrap();
        let sidecars = [db.clone(), modern, playlist];
        let legacy = usb(&dir, &audio, &sidecars);
        assert_eq!(legacy.rekordbox[2].tracks, [1, 0, 1]);
        assert!(legacy.local.is_empty());
        let result = read(&dir, &audio, &sidecars);
        assert_eq!(result.rekordbox[2].tracks, [1, 0, 1]);
        assert_eq!(result.local[0].tracks, [0]);
        assert!(!result.note.contains("unsupported"));
        assert_eq!(std::fs::read(&db).unwrap(), fixture());
        std::fs::write(&db, b"bad index").unwrap();
        let result = read(&dir, &audio, &sidecars);
        assert!(result.rekordbox.is_empty());
        assert_eq!(result.local[0].tracks, [0]);
        assert!(result.note.contains("using folders"));
        assert!(result.note.contains("OneLibrary"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn contents_only_m3u_respects_grant_and_list_order() {
        let dir = std::env::temp_dir().join(format!("fr-os-lists-{}", std::process::id()));
        let root = dir.join("Contents");
        std::fs::create_dir_all(root.join("Sets")).unwrap();
        let playlist = root.join("Sets/Night.m3u8");
        let data="\u{feff}#EXTM3U\r\n../B.wav\n/Contents/A.wav\n../B.wav\n../../B.wav\nhttps://example.test/A.wav\n";
        std::fs::write(&playlist, data).unwrap();
        let audio = [root.join("A.wav"), root.join("B.wav")];
        let result = read(&root, &audio, std::slice::from_ref(&playlist));
        assert_eq!(result.local[0].tracks, [1, 0, 1]);
        assert_eq!(std::fs::read_to_string(&playlist).unwrap(), data);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

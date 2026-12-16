// Manifest paths can only resolve to files already found under this grant.
use super::{Entry, Files, Sources};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::path::Path;

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Cue {
    pub slot: String,
    pub time: Option<f64>,
    pub end: Option<f64>,
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub color: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Marker {
    pub time: f64,
    pub bpm: f64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Item {
    pub duration: Option<f64>,
    pub beatgrid: Vec<Marker>,
    pub id: String,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub genre: String,
    pub bpm: Option<f64>,
    pub downbeat: Option<f64>,
    pub key: String,
    pub cues: Vec<Cue>,
    pub grid: Vec<[f64; 2]>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct List {
    id: String,
    name: String,
    parent: Option<String>,
    folder: bool,
    tracks: Vec<String>,
}

#[derive(Deserialize)]
struct Manifest {
    version: u32,
    tracks: Vec<Item>,
    playlists: Vec<List>,
}

pub(super) fn load(file: &Path, audio: &[std::path::PathBuf], out: &mut Sources) -> Option<usize> {
    let dir = file.parent()?;
    if !dir.file_name()?.eq_ignore_ascii_case("FR-OS") {
        return None;
    }
    let base = dir.parent()?;
    // Skip embedded artwork and waveforms without allocating a second
    // complete manifest on memory-limited devices.
    const LIMIT: u64 = 256 * 1024 * 1024;
    let stream = std::fs::File::open(file).ok()?;
    if stream.metadata().ok()?.len() > LIMIT {
        return None;
    }
    let mut input = BufReader::new(stream).take(LIMIT + 1);
    let m: Manifest = serde_json::from_reader(&mut input).ok()?;
    if input.limit() == 0 {
        return None;
    }
    if m.version != 1 || m.tracks.len() > 50000 || m.playlists.len() > 4096 {
        return None;
    }
    let found = Files::new(base, audio);
    let mut ids = HashMap::new();
    for item in m.tracks {
        if item.path.starts_with('/')
            || item.path.contains([':', '\\'])
            || item.path.split('/').any(|s| matches!(s, "" | "." | ".."))
            || item.id.is_empty()
        {
            continue;
        }
        if let Some(i) = found.find(Path::new(""), &item.path) {
            ids.insert(item.id.clone(), i);
            out.portable.entry(i).or_insert(item);
        }
    }
    let mut depths = HashMap::new();
    for list in m.playlists {
        let depth = 1 + depths
            .get(list.parent.as_deref().unwrap_or(""))
            .copied()
            .unwrap_or(0i32)
            .min(15);
        if list.folder {
            depths.insert(list.id.clone(), depth);
        }
        let tracks: Vec<_> = list
            .tracks
            .iter()
            .filter_map(|s| ids.get(s).copied())
            .collect();
        if list.folder || !tracks.is_empty() {
            out.local.push(Entry {
                key: format!("fr:{}:{}", base.display(), list.id),
                name: list.name,
                folder: list.folder,
                depth,
                tracks,
            });
        }
    }
    Some(ids.len())
}

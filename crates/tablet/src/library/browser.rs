//! Metadata categories in the tablet browser. The track indices refer to
//! Listing's sorted tracks so load, search and queue use the same indices.

use super::{portable, Arc, HashMap, Node, Opens, Track};
use opendj_engine::key::Key;

fn group(name: String, key: String) -> Node {
    Node {
        name,
        key,
        kind: 2,
        icon: 0,
        depth: 0,
        opens: Opens::Tracks(Vec::new()),
    }
}

fn append(node: &mut Node, index: usize) {
    if let Opens::Tracks(ids) = &mut node.opens {
        ids.push(index);
    }
}

// Keep metadata, never the deck audio, across an asynchronous rescan.
#[derive(Clone, Debug)]
pub(super) struct Reference {
    path: Option<std::path::PathBuf>,
    key: Option<Key>,
    bpm: f64,
    artist: String,
}

impl Reference {
    pub(super) fn from_track(t: &Track) -> Self {
        Self {
            path: super::path_of(t).map(|p| p.to_owned()),
            key: Key::parse(&t.key),
            bpm: t.bpm,
            artist: t.artist.trim().to_lowercase(),
        }
    }

    pub(super) fn related(&self, tracks: &[Arc<Track>]) -> Vec<Node> {
        let mut matches = [
            group("Compatible key".into(), "related:key".into()),
            group(
                format!("Tempo ±6% · {:.1} BPM", self.bpm),
                "related:bpm".into(),
            ),
            group("Same artist".into(), "related:artist".into()),
        ];
        for (i, track) in tracks.iter().enumerate() {
            if self.path.is_some() && self.path.as_deref() == super::path_of(track) {
                continue;
            }
            if self
                .key
                .zip(Key::parse(&track.key))
                .is_some_and(|(a, b)| a.compatible(b))
            {
                append(&mut matches[0], i);
            }
            if self.bpm > 0. && (track.bpm / self.bpm - 1.).abs() <= 0.060001 {
                append(&mut matches[1], i);
            }
            if !self.artist.is_empty() && self.artist == track.artist.trim().to_lowercase() {
                append(&mut matches[2], i);
            }
        }
        matches
            .into_iter()
            .filter(|n| matches!(&n.opens, Opens::Tracks(ids) if !ids.is_empty()))
            .collect()
    }
}

pub(super) fn groups(category: i32, tracks: &[Arc<Track>]) -> Vec<Node> {
    if category == 3 {
        return keys(tracks);
    }
    if !matches!(category, 1 | 2) {
        return Vec::new();
    }
    let mut map = HashMap::new();
    for (index, t) in tracks.iter().enumerate() {
        let raw = if category == 1 { &t.artist } else { &t.album };
        let name = raw.trim();
        let normalized = name.to_lowercase();
        let node = map.entry(normalized).or_insert_with_key(|key| {
            let label = match (name, category) {
                ("", 1) => "Unknown Artist",
                ("", _) => "Unknown Album",
                _ => name,
            };
            group(label.to_owned(), format!("category:{category}:{key}"))
        });
        append(node, index);
    }
    let mut nodes: Vec<_> = map.into_values().collect();
    nodes.sort_by_cached_key(|n| (portable::sort_key(&n.name), n.key.clone()));
    nodes
}

pub(super) fn wheel_slot(key: Key) -> usize {
    2 * (key.camelot_number() as usize - 1) + usize::from(!key.minor)
}

pub(super) fn key_order(label: &str) -> usize {
    Key::parse(label).map_or(24, wheel_slot)
}

// Keep all 24 positions, even when the selected source has missing keys.
// The right-hand table can browse neighbouring fifths and relative keys
// from any position. Wheel order is 1A, 1B, 2A, 2B, ... 12A, 12B.
fn keys(tracks: &[Arc<Track>]) -> Vec<Node> {
    let mut groups: Vec<_> = (0..24)
        .map(|i| {
            let key = Key::from_index(i).unwrap();
            let mut node = group(
                format!("{}   {}", key.camelot(), key.spelt(false)),
                format!("key:{}", key.camelot()),
            );
            node.icon = wheel_slot(key) as i32;
            node
        })
        .collect();
    groups.sort_by_key(|g| g.icon);
    for (index, t) in tracks.iter().enumerate() {
        let slot = key_order(&t.key);
        if slot == groups.len() {
            groups.push(group("Unknown Key".into(), "key:unknown".into()));
        }
        append(&mut groups[slot], index);
    }
    groups
}

/// Stable ordering keeps playlist ties intact. Missing tags, unanalysed
/// tempos and unavailable durations go last whichever direction is chosen.
pub(super) fn sort(rows: &mut [usize], column: i32, descending: bool, tracks: &[Arc<Track>]) {
    match column {
        0 | 1 => {
            let text = |index: usize| {
                let t = &tracks[index];
                let value = if column == 0 { &t.title } else { &t.artist }.trim();
                (!value.is_empty()).then(|| portable::sort_key(value))
            };
            sort_known(rows, descending, text);
        }
        2 | 4 => {
            let number = |index: usize| {
                let t = &tracks[index];
                let value = if column == 2 { t.bpm } else { t.duration };
                if !value.is_finite() || value <= 0. {
                    f64::INFINITY
                } else if descending {
                    -value
                } else {
                    value
                }
            };
            rows.sort_by(|&a, &b| number(a).total_cmp(&number(b)));
        }
        3 => sort_known(rows, descending, |i| {
            Key::parse(&tracks[i].key).map(wheel_slot)
        }),
        _ => {}
    }
}

fn sort_known<T: Ord>(rows: &mut [usize], descending: bool, key: impl Fn(usize) -> Option<T>) {
    if descending {
        // Option's default ascending order puts None first.
        rows.sort_by_cached_key(|&i| std::cmp::Reverse(key(i)));
    } else {
        rows.sort_by_cached_key(|&i| {
            let field = key(i);
            (field.is_none(), field)
        });
    }
}

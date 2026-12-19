//! Tablet music browser and Automix queue. One Listing owns the selected
//! folder, category, search text, sort and visible track indices used by
//! both the touch screen and the controller browse knob.

mod browser;
pub mod portable;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use opendj_engine::Track;
use opendj_library::{Playlist, PlaylistKind};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{
    clock, path_of, AppWindow, ColumnUi, FilterUi, Folder, HealthUi, LibraryEdit, ListColumn,
    RailOrder, SideRow, SideTab, SideTabs, TrackRow,
};

/// The track list's columns, as the desktop's defaults (kind: 1 the title,
/// 0 text, 3 the key).
const COLUMNS: [(&str, f32, bool, i32); 5] = [
    ("Title", 176.0, false, 1),
    ("Artist", 114.0, false, 0),
    ("BPM", 68.0, true, 0),
    ("Key", 55.0, false, 3),
    ("Time", 65.0, true, 0),
];

/// Sets up the desktop parts' shared state for the tablet: its columns,
/// only Automix in the side panel, only Library on the rail.
pub fn setup(w: &AppWindow) {
    let columns: Vec<ListColumn> = COLUMNS
        .iter()
        .enumerate()
        .map(|(i, &(label, width, right, kind))| ListColumn {
            id: i as i32,
            label: label.into(),
            width,
            right,
            kind,
        })
        .collect();
    let ui = w.global::<ColumnUi>();
    ui.set_columns(ModelRc::new(VecModel::from(columns)));
    ui.set_min_width(420.0);
    let tabs = w.global::<SideTabs>();
    tabs.set_tabs(ModelRc::new(VecModel::from(vec![SideTab {
        name: "Queue".into(),
        about: "".into(),
        i: 0,
        on: true,
        pos: 0,
        pos_plain: 0,
    }])));
    tabs.set_listed(1);
    tabs.set_listed_plain(1);
    tabs.set_on_count(1);
    tabs.set_on_count_plain(1);
    let rail = w.global::<RailOrder>();
    let none = || ModelRc::new(VecModel::<i32>::default());
    rail.set_built_in(none());
    rail.set_external(none());
    rail.set_menu_external(none());
    w.global::<HealthUi>().set_rail_shown(false);
    // The filter bar opens with the funnel button.
    w.global::<FilterUi>().set_shown(false);
    // Most controller steps and taps change a single row. Keep that
    // operation independent of collection size, even on a large USB drive.
    let last_single = std::cell::Cell::new(None::<usize>);
    let weak = w.as_weak();
    w.global::<LibraryEdit>()
        .on_pick_rows(move |from, to, add| {
            let Some(w) = weak.upgrade() else {
                return;
            };
            let edit = w.global::<LibraryEdit>();
            let n = w.get_rows().row_count();
            let single = usize::try_from(from)
                .ok()
                .filter(|&i| !add && from == to && i < n);
            if let (Some(before), Some(after)) = (last_single.replace(single), single) {
                let picks = edit.get_picks();
                if picks.row_count() == n && before < n {
                    if before != after {
                        picks.set_row_data(before, false);
                        picks.set_row_data(after, true);
                    }
                    return;
                }
            }
            let mut picks: Vec<bool> = if add {
                (0..n)
                    .map(|i| edit.get_picks().row_data(i).unwrap_or(false))
                    .collect()
            } else {
                vec![false; n]
            };
            let (a, b) = (from.min(to).max(0) as usize, from.max(to).max(0) as usize);
            if from >= 0 && to >= 0 {
                for p in picks.iter_mut().take(b + 1).skip(a) {
                    *p = true;
                }
            }
            edit.set_picked_count(picks.iter().filter(|p| **p).count() as i32);
            edit.set_picks(ModelRc::new(VecModel::from(picks)));
        });
}

/// Lists from the Mac, a rekordbox export, and local playlists.
/// Each list stores indices into the iPad's sorted tracks.
#[derive(Default)]
pub struct Lists {
    pub lists: Vec<Playlist>,
    pub tracks: HashMap<i64, Vec<usize>>,
    portable: Vec<Node>,
}

impl Lists {
    pub fn playlist_count(&self) -> i32 {
        let usb = self.portable.iter().filter(|n| n.kind == 2).count();
        let mac = self
            .lists
            .iter()
            .filter(|p| {
                matches!(
                    p.kind,
                    PlaylistKind::List | PlaylistKind::Smart | PlaylistKind::Crate
                )
            })
            .count();
        (usb + mac) as i32
    }

    pub fn from_mac(lists: Vec<Playlist>, tracks: HashMap<i64, Vec<usize>>) -> Self {
        Self {
            lists,
            tracks,
            ..Default::default()
        }
    }
}

/// Translate the scan's stable file ids to the sorted track indices used
/// by the browser. Keep a playlist's supplied sequence, including repeats.
pub fn add_playlists(
    lists: &mut Option<Lists>,
    note: &mut String,
    source: portable::Sources,
    tracks: &[Arc<Track>],
) {
    if !source.note.is_empty() {
        if !note.is_empty() {
            note.push_str(" · ");
        }
        note.push_str(&source.note);
    }
    if source.rekordbox.is_empty() && source.local.is_empty() && source.engine.is_empty() {
        return;
    }
    let at: HashMap<_, _> = tracks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
    let nodes = &mut lists.get_or_insert_with(Lists::default).portable;
    for (name, entries) in [
        ("rekordbox", source.rekordbox),
        ("Engine DJ", source.engine),
        ("Local playlists", source.local),
    ] {
        if entries.is_empty() {
            continue;
        }
        nodes.push(heading(name));
        nodes.extend(entries.into_iter().map(|p| {
            Node {
                key: p.key,
                name: p.name,
                depth: p.depth,
                kind: if p.folder { 1 } else { 2 },
                icon: 0,
                opens: Opens::Tracks(
                    p.tracks
                        .into_iter()
                        .filter_map(|file| at.get(&file).copied())
                        .collect(),
                ),
            }
        }));
    }
}

/// What a tree row opens.
#[derive(Clone, Debug, PartialEq)]
enum Opens {
    All,
    /// A folder below the music folder.
    Folder(PathBuf),
    /// These tracks (a list, or everything in a folder of lists).
    Tracks(Vec<usize>),
}

/// One row of the tree, shown or folded away.
#[derive(Clone, Debug)]
struct Node {
    /// Stays the same across rescans, to keep the open row and what is folded.
    key: String,
    name: String,
    depth: i32,
    /// As the desktop's `Folder.kind`.
    kind: i32,
    icon: i32,
    opens: Opens,
}

/// A heading's kind: bold, without an icon or a + button.
const KIND_HEADING: i32 = 24;

/// What the tree shows and which tracks are listed.
#[derive(Default)]
pub struct Listing {
    nodes: Vec<Node>,
    /// Number of permanent nodes before the current metadata groups.
    base_len: usize,
    category: i32,
    reference: Option<browser::Reference>,
    tree_dirty: std::cell::Cell<bool>,
    /// The rows shown: indices into `nodes`, without the folded-away ones.
    visible: Vec<usize>,
    /// Keys of the folded rows.
    folded: HashSet<String>,
    /// Keys seen before, so only new folders of lists start folded.
    seen: HashSet<String>,
    /// The open row, as an index into `nodes`.
    open_node: usize,
    /// The open one, as a row of the tree (-1 when folded away).
    pub current: i32,
    /// The listed tracks, as indices into the folder's tracks.
    pub shown: Vec<usize>,
    pub query: String,
    pub sort_column: Option<i32>,
    pub descending: bool,
    direct_only: bool,
    /// The tree's rows, changed in place so the tree keeps its scroll.
    model: std::rc::Rc<VecModel<Folder>>,
}

impl Listing {
    pub fn section(&self) -> i32 {
        self.category
    }

    pub fn includes_subfolders(&self) -> bool {
        !self.direct_only
    }

    // The file index can move on rescan. Preserve which copy of a song
    // in a playlist the DJ picked even when its row number changes.
    pub fn selection(&self, selected: i32, tracks: &[Arc<Track>]) -> Option<(PathBuf, usize)> {
        let row = usize::try_from(selected).ok()?;
        let index = *self.shown.get(row)?;
        let path = path_of(tracks.get(index)?)?.to_owned();
        let occurrence = self.shown[..row].iter().filter(|&&i| i == index).count();
        Some((path, occurrence))
    }

    pub fn find_selection(
        &self,
        selected: &(PathBuf, usize),
        tracks: &[Arc<Track>],
    ) -> Option<i32> {
        let index = tracks
            .iter()
            .position(|t| path_of(t) == Some(selected.0.as_path()))?;
        let mut rows = self
            .shown
            .iter()
            .enumerate()
            .filter_map(|(row, &i)| (i == index).then_some(row as i32));
        let first = rows.next()?;
        Some(if selected.1 == 0 {
            first
        } else {
            rows.nth(selected.1 - 1).unwrap_or(first)
        })
    }

    /// Builds the tree again after a scan, keeping the open row: All
    /// Tracks; with the Mac's library, its crates, playlists and imported
    /// lists; then the music folder's folders.
    pub fn refresh(&mut self, root: &Path, tracks: &[Arc<Track>], lists: Option<&Lists>) {
        self.refresh_with_folders(root, tracks, lists, Vec::new());
    }

    pub fn refresh_with_folders(
        &mut self,
        root: &Path,
        tracks: &[Arc<Track>],
        lists: Option<&Lists>,
        extra: Vec<PathBuf>,
    ) {
        let open = self.nodes.get(self.open_node).map(|n| n.key.clone());
        let mut nodes = vec![Node {
            key: "all".into(),
            name: "All Tracks".into(),
            depth: 0,
            kind: 0,
            icon: 0,
            opens: Opens::All,
        }];
        if let Some(lists) = lists {
            nodes.extend(lists.portable.iter().cloned());
            nodes.extend(list_nodes(lists));
        }
        // Include intermediate folders even when every song lives deeper.
        // Sort component by component to keep each subtree contiguous.
        let mut folders: BTreeSet<_> = extra.into_iter().collect();
        for track in tracks {
            if let Some(dir) = path_of(track)
                .and_then(|p| p.strip_prefix(root).ok())
                .and_then(Path::parent)
            {
                for ancestor in dir.ancestors().take_while(|p| !p.as_os_str().is_empty()) {
                    if !folders.insert(ancestor.to_path_buf()) {
                        break;
                    }
                }
            }
        }
        let mut folders: Vec<_> = folders.into_iter().collect();
        folders.sort_by_cached_key(|path| {
            path.iter()
                .map(|part| (portable::sort_key(&part.to_string_lossy()), part.to_owned()))
                .collect::<Vec<_>>()
        });
        let under = i32::from(lists.is_some());
        if lists.is_some() && !folders.is_empty() {
            nodes.push(Node {
                opens: Opens::All,
                ..heading("Folders")
            });
        }
        nodes.extend(folders.into_iter().map(|f| {
            Node {
                key: format!("folder:{}", f.display()),
                name: f
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                depth: f.components().count() as i32 - 1 + under,
                kind: 1,
                icon: 0,
                opens: Opens::Folder(f),
            }
        }));
        // A folder of lists, or a heading, lists all that is in it.
        for i in 0..nodes.len() {
            if matches!(nodes[i].kind, KIND_HEADING | 1)
                && matches!(&nodes[i].opens, Opens::Tracks(t) if t.is_empty())
            {
                let depth = nodes[i].depth;
                let mut all = Vec::new();
                let mut seen = HashSet::new();
                for n in nodes[i + 1..].iter().take_while(|n| n.depth > depth) {
                    if let Opens::Tracks(t) = &n.opens {
                        all.extend(t.iter().copied().filter(|&x| seen.insert(x)));
                    }
                }
                nodes[i].opens = Opens::Tracks(all);
            }
        }
        // Folders of lists start folded; headings and music folders open.
        for (i, n) in nodes.iter().enumerate() {
            let parent = nodes.get(i + 1).is_some_and(|c| c.depth > n.depth);
            if self.seen.insert(n.key.clone())
                && parent
                && (n.key.starts_with("list:") || n.key.starts_with("rekordbox:"))
            {
                self.folded.insert(n.key.clone());
            }
        }
        self.nodes = nodes;
        self.base_len = self.nodes.len();
        self.rebuild_category(open, root, tracks);
    }

    /// TRACK, ARTIST, ALBUM, KEY, PLAYLIST or FOLDER on the left rail.
    /// Opening a category restores original playlist order and clears any
    /// column sort. Search remains active until the user clears it.
    pub fn set_reference(&mut self, track: Option<&Track>) {
        self.reference = track.map(browser::Reference::from_track);
    }

    pub fn category(&mut self, id: i32, root: &Path, tracks: &[Arc<Track>]) {
        if !(0..=6).contains(&id) {
            return;
        }
        self.category = id;
        self.sort_column = None;
        self.descending = false;
        self.rebuild_category(None, root, tracks);
    }

    fn rebuild_category(&mut self, open: Option<String>, root: &Path, tracks: &[Arc<Track>]) {
        self.nodes.truncate(self.base_len);
        if self.category == 6 {
            if let Some(reference) = self.reference.as_ref() {
                self.nodes.extend(reference.related(tracks));
            }
        } else {
            self.nodes.extend(browser::groups(self.category, tracks));
        }
        // A collapsed parent hides the open child without closing it.
        // An empty category has no selection to restore on its first scan.
        if self.current < 0 && !self.visible.is_empty() {
            if let Some(i) = open
                .as_ref()
                .and_then(|key| self.nodes.iter().position(|n| &n.key == key))
            {
                self.open_node = i;
                self.fold();
                self.list(root, tracks);
                return;
            }
        }
        self.fold();
        let row = open
            .and_then(|k| self.visible.iter().position(|&i| self.nodes[i].key == k))
            .or_else(|| {
                if self.category != 3 {
                    return None;
                }
                self.visible.iter().position(
                    |&i| matches!(&self.nodes[i].opens, Opens::Tracks(ids) if !ids.is_empty()),
                )
            })
            .unwrap_or_default();
        self.open_node = self.visible.get(row).copied().unwrap_or_default();
        self.current = if self.visible.is_empty() {
            -1
        } else {
            row as i32
        };
        self.list(root, tracks);
    }

    /// Works out the rows shown, and which is the open one.
    fn fold(&mut self) {
        self.tree_dirty.set(true);
        self.visible.clear();
        let mut hide_below: Option<i32> = None;
        for (i, n) in self.nodes.iter().enumerate() {
            let include = match self.category {
                1..=3 | 6 => i >= self.base_len,
                4 => matches!(n.opens, Opens::Tracks(_)),
                // The drive view includes exported lists as well as physical
                // folders. PLAYLIST remains the lists-only shortcut.
                _ => true,
            };
            if !include {
                continue;
            }
            if let Some(d) = hide_below {
                if n.depth > d {
                    continue;
                }
                hide_below = None;
            }
            self.visible.push(i);
            if self.folded.contains(&n.key) {
                hide_below = Some(n.depth);
            }
        }
        self.current = self
            .visible
            .iter()
            .position(|&i| i == self.open_node)
            .map_or(-1, |r| r as i32);
    }

    /// Opens tree row `row`.
    pub fn open(&mut self, row: usize, root: &Path, tracks: &[Arc<Track>]) {
        if let Some(&i) = self.visible.get(row) {
            self.open_node = i;
            self.current = row as i32;
            self.list(root, tracks);
        }
    }

    /// Folds or unfolds tree row `row`.
    pub fn toggle(&mut self, row: usize) {
        if let Some(n) = self.visible.get(row).and_then(|&i| self.nodes.get(i)) {
            if !self.folded.remove(&n.key) {
                self.folded.insert(n.key.clone());
            }
            self.fold();
        }
    }

    pub fn search(&mut self, query: &str, root: &Path, tracks: &[Arc<Track>]) {
        self.query = query.trim().to_lowercase();
        self.list(root, tracks);
    }

    pub fn recursive(&mut self, on: bool, root: &Path, tracks: &[Arc<Track>]) {
        self.direct_only = !on;
        self.list(root, tracks);
    }

    /// Return the selected occurrence after sorting. A playlist can contain
    /// the same song several times; stable sorts preserve their relative order.
    pub fn sort_selected(
        &mut self,
        column: i32,
        selected: i32,
        root: &Path,
        tracks: &[Arc<Track>],
    ) -> Option<usize> {
        let before = usize::try_from(selected).ok().and_then(|row| {
            let &id = self.shown.get(row)?;
            let occurrence = self.shown[..row].iter().filter(|&&i| i == id).count();
            Some((id, occurrence))
        });
        self.sort(column, root, tracks);
        let (id, occurrence) = before?;
        self.shown
            .iter()
            .enumerate()
            .filter_map(|(row, &i)| (i == id).then_some(row))
            .nth(occurrence)
    }

    pub fn sort(&mut self, column: i32, root: &Path, tracks: &[Arc<Track>]) {
        // Tapping # returns directly to the source's running order.
        if column == 5 {
            self.sort_column = None;
            self.descending = false;
            self.list(root, tracks);
            return;
        }
        if !(0..COLUMNS.len() as i32).contains(&column) {
            return;
        }
        // A third tap restores the playlist's original running order.
        let same = self.sort_column == Some(column);
        self.sort_column = (!(same && self.descending)).then_some(column);
        self.descending = same && !self.descending;
        self.list(root, tracks);
    }

    fn list(&mut self, root: &Path, tracks: &[Arc<Track>]) {
        let opens = self
            .nodes
            .get(self.open_node)
            .map_or(Opens::All, |n| n.opens.clone());
        self.shown = match opens {
            Opens::All if matches!(self.category, 4 | 6) => Vec::new(),
            Opens::All => (0..tracks.len()).collect(),
            Opens::Folder(f) => (0..tracks.len())
                .filter(|&i| {
                    path_of(&tracks[i])
                        .and_then(|p| p.strip_prefix(root).ok())
                        .is_some_and(|p| {
                            if self.direct_only {
                                p.parent() == Some(f.as_path())
                            } else {
                                p.starts_with(&f)
                            }
                        })
                })
                .collect(),
            Opens::Tracks(t) => t.into_iter().filter(|&i| i < tracks.len()).collect(),
        };
        if !self.query.is_empty() {
            self.shown.retain(|&i| {
                let t = &tracks[i];
                [&t.title, &t.artist, &t.album, &t.key]
                    .iter()
                    .any(|field| field.to_lowercase().contains(&self.query))
            });
        }
        let Some(column) = self.sort_column else {
            return;
        };
        browser::sort(&mut self.shown, column, self.descending, tracks);
    }

    /// The open row's name, for the list's header.
    pub fn name(&self) -> String {
        if self.visible.is_empty() && self.category == 6 {
            return "Related Tracks".into();
        }
        if self.visible.is_empty() && self.category == 4 {
            return "Playlists".into();
        }
        match self.nodes.get(self.open_node) {
            Some(Node {
                opens: Opens::Folder(f),
                ..
            }) => f.display().to_string(),
            Some(n) => n.name.clone(),
            None => "All Tracks".into(),
        }
    }

    /// The tree's rows shown (nested ones indented).
    pub fn tree(&self) -> ModelRc<Folder> {
        // Scrolling through a large artist collection only changes the
        // selected row. Recreate the model on a structural change.
        if self.tree_dirty.replace(false) {
            self.model.set_vec(self.rows_of_tree());
        }
        ModelRc::from(self.model.clone())
    }

    fn rows_of_tree(&self) -> Vec<Folder> {
        self.visible
            .iter()
            .enumerate()
            .map(|(row, &i)| {
                let n = &self.nodes[i];
                let parent = self.nodes.get(i + 1).is_some_and(|c| c.depth > n.depth);
                Folder {
                    name: n.name.clone().into(),
                    depth: n.depth,
                    kind: n.kind,
                    icon: n.icon,
                    color: -1,
                    children: match (parent, self.folded.contains(&n.key)) {
                        (false, _) => 0,
                        (true, true) => 1,
                        (true, false) => 2,
                    },
                    count: match &n.opens {
                        Opens::Tracks(t) if n.kind != KIND_HEADING => t.len() as i32,
                        _ => -1,
                    },
                    // Where the tree scrolls to show the open row (rows
                    // without a line above are 34 px).
                    top: row as f32 * 34.0,
                    ..Default::default()
                }
            })
            .collect()
    }

    /// The listed tracks' rows, with the decks they are on.
    pub fn rows(
        &self,
        tracks: &[Arc<Track>],
        cloud: &HashSet<PathBuf>,
        on_decks: &[Option<PathBuf>],
    ) -> ModelRc<TrackRow> {
        let rows: Vec<TrackRow> = self
            .shown
            .iter()
            .filter_map(|&i| tracks.get(i))
            .map(|t| {
                let path = path_of(t);
                let in_cloud = path.is_some_and(|p| cloud.contains(p));
                let deck = path
                    .and_then(|p| on_decks.iter().position(|d| d.as_deref() == Some(p)))
                    .map_or(-1, |d| d as i32);
                track_row(t, in_cloud, deck)
            })
            .collect();
        ModelRc::new(VecModel::from(rows))
    }

    /// How long the listed tracks last together: "1h 12m", "34m".
    pub fn duration(&self, tracks: &[Arc<Track>]) -> SharedString {
        let seconds: f64 = self
            .shown
            .iter()
            .filter_map(|&i| tracks.get(i))
            .map(|t| t.duration.max(0.0))
            .sum();
        let minutes = (seconds / 60.0).round() as u64;
        if minutes >= 60 {
            format!("{}h {}m", minutes / 60, minutes % 60).into()
        } else {
            format!("{minutes}m").into()
        }
    }
}

fn heading(name: &str) -> Node {
    Node {
        key: format!("heading:{name}"),
        name: name.into(),
        depth: 0,
        kind: KIND_HEADING,
        icon: 0,
        opens: Opens::Tracks(Vec::new()),
    }
}

/// The Mac's lists under their headings, as its sidebar has them: the
/// DJ's crates, their playlists, then lists other apps' imports brought.
/// History sessions stay on the Mac.
fn list_nodes(lists: &Lists) -> Vec<Node> {
    use opendj_library::sets;
    let mut depth: HashMap<i64, i32> = HashMap::new();
    let mut side: HashMap<i64, usize> = HashMap::new();
    let mut groups: [Vec<Node>; 3] = Default::default();
    for p in &lists.lists {
        let d = p.parent.and_then(|id| depth.get(&id)).map_or(1, |d| d + 1);
        depth.insert(p.id, d);
        let group = match p.parent.and_then(|id| side.get(&id)) {
            Some(&g) => g,
            None if sets::is_imported(p) => 2,
            None if sets::is_crate(p) || p.source.as_deref() == Some(sets::CRATE_FOLDER) => 0,
            None => 1,
        };
        side.insert(p.id, group);
        let (kind, opens) = match p.kind {
            PlaylistKind::History => continue,
            PlaylistKind::Folder | PlaylistKind::Set => (1, Opens::Tracks(Vec::new())),
            PlaylistKind::Smart => (3, tracks_of(lists, p.id)),
            PlaylistKind::Crate => (17, tracks_of(lists, p.id)),
            PlaylistKind::List => (2, tracks_of(lists, p.id)),
        };
        groups[group].push(Node {
            key: format!("list:{}", p.id),
            name: p.name.clone(),
            depth: d,
            kind,
            icon: p
                .icon
                .as_deref()
                .and_then(|i| opendj_library::LIST_ICONS.iter().position(|n| *n == i))
                .map_or(0, |i| i as i32),
            opens,
        });
    }
    let mut out = Vec::new();
    for (name, group) in ["Crates", "Playlists", "Imported"].into_iter().zip(groups) {
        if !group.is_empty() {
            out.push(heading(name));
            out.extend(group);
        }
    }
    out
}

fn tracks_of(lists: &Lists, id: i64) -> Opens {
    Opens::Tracks(lists.tracks.get(&id).cloned().unwrap_or_default())
}

fn track_row(t: &Track, in_cloud: bool, deck: i32) -> TrackRow {
    let bpm: SharedString = if t.bpm > 0.0 {
        format!("{:.1}", t.bpm).into()
    } else {
        SharedString::new()
    };
    let length: SharedString = if in_cloud {
        "iCloud".into()
    } else {
        clock(t.duration).into()
    };
    // The tablet reads the named fields directly. Avoid duplicating every
    // string into a separate desktop column model for each track.
    TrackRow {
        title: t.title.clone().into(),
        artist: t.artist.clone().into(),
        album: t.album.clone().into(),
        genre: t.genre.clone().into(),
        length,
        bpm,
        key: t.key.clone().into(),
        deck,
        available: !in_cloud,
        ..Default::default()
    }
}

/// The Automix list's rows in the side panel, and their total.
pub fn side_rows(queue: &[Arc<Track>]) -> (ModelRc<SideRow>, SharedString) {
    let rows: Vec<SideRow> = queue
        .iter()
        .map(|t| SideRow {
            title: t.title.clone().into(),
            artist: t.artist.clone().into(),
            bpm: if t.bpm > 0.0 {
                format!("{:.0}", t.bpm).into()
            } else {
                SharedString::new()
            },
            key: t.key.clone().into(),
            length: clock(t.duration).into(),
            ..Default::default()
        })
        .collect();
    let seconds: f64 = queue.iter().map(|t| t.duration.max(0.0)).sum();
    let total = match queue.len() {
        0 => SharedString::new(),
        1 => format!("1 track · {}", clock(seconds)).into(),
        n => format!("{n} tracks · {}", clock(seconds)).into(),
    };
    (ModelRc::new(VecModel::from(rows)), total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sort_tracks(root: &Path) -> Vec<Arc<Track>> {
        [
            ("Take 10", "DJ 20", 120.25, "10A", 80.0),
            ("take 2", "DJ 2", 109.75, "8B", 120.0),
            ("Take 1", "dj 100", 95.0, "Am", 42.0),
            ("Take 02", "dj 1", 120.0, "8A", 95.0),
        ]
        .into_iter()
        .enumerate()
        .map(|(id, (title, artist, bpm, key, duration))| {
            let mut t = opendj_engine::scan::read_track(id, &root.join(format!("{id}.wav")));
            t.title = title.into();
            t.artist = artist.into();
            t.bpm = bpm;
            t.key = key.into();
            t.duration = duration;
            Arc::new(t)
        })
        .collect()
    }

    #[test]
    fn source_change_preserves_the_occurrence_and_distinguishes_identical_filenames() {
        let mut one = sort_tracks(Path::new("/usb1"));
        let two = sort_tracks(Path::new("/usb2"));
        let mut listing = Listing::default();
        listing.shown = vec![2, 0, 1, 0];
        let mark = listing.selection(3, &one).unwrap();
        assert_eq!(listing.find_selection(&mark, &two), None);
        one.swap(0, 2);
        listing.shown = vec![2, 1, 2, 0];
        assert_eq!(listing.find_selection(&mark, &one), Some(2));
        listing.shown = vec![1, 2];
        assert_eq!(listing.find_selection(&mark, &one), Some(1));
        assert!(listing.selection(-1, &one).is_none());
        assert!(listing.selection(2, &one).is_none());
    }

    #[test]
    fn every_sort_column_is_stable_and_number_restores_source_order() {
        let root = Path::new("/tracks");
        let tracks = sort_tracks(root);
        let mut listing = Listing::default();
        listing.refresh(root, &tracks, None);
        // Equivalent titles and keys retain the source order in both directions.
        for (column, ascending, descending) in [
            (0, [2, 1, 3, 0], [0, 1, 3, 2]), // title
            (1, [3, 1, 0, 2], [2, 0, 1, 3]), // artist
            (2, [2, 1, 3, 0], [0, 3, 1, 2]), // BPM
            (3, [2, 3, 1, 0], [0, 1, 2, 3]), // key
            (4, [2, 0, 3, 1], [1, 3, 0, 2]), // time
        ] {
            listing.sort(column, root, &tracks);
            assert_eq!(listing.shown, ascending, "ascending column {column}");
            assert_eq!(listing.sort_column, Some(column));
            assert!(!listing.descending);
            listing.sort(column, root, &tracks);
            assert_eq!(listing.shown, descending, "descending column {column}");
            assert!(listing.descending);
            listing.sort(column, root, &tracks);
            assert_eq!(listing.shown, [0, 1, 2, 3]);
            assert_eq!(listing.sort_column, None);
            listing.sort(column, root, &tracks);
            listing.sort(5, root, &tracks);
            assert_eq!(listing.shown, [0, 1, 2, 3]);
            assert_eq!(listing.sort_column, None);
            assert!(!listing.descending);
        }
    }

    #[test]
    fn unknown_values_stay_after_real_metadata_in_either_direction() {
        let root = Path::new("/tracks");
        let mut tracks = sort_tracks(root);
        let mut blank = opendj_engine::scan::read_track(4, &root.join("missing.wav"));
        blank.title = " ".into();
        blank.artist = String::new();
        blank.bpm = 0.;
        blank.key = "?".into();
        blank.duration = f64::NAN;
        tracks.push(Arc::new(blank));
        let mut listing = Listing::default();
        listing.refresh(root, &tracks, None);
        for column in 0..5 {
            for _ in 0..2 {
                listing.sort(column, root, &tracks);
                assert_eq!(listing.shown.last(), Some(&4), "column {column}");
            }
        }
    }

    #[test]
    fn related_tracks_keep_source_indices_and_exclude_the_reference() {
        let root = Path::new("/music");
        let tracks = sort_tracks(root);
        let mut list = Listing::default();
        list.refresh(root, &tracks, None);
        list.reference = Some(browser::Reference::from_track(&tracks[3]));
        list.category(6, root, &tracks);
        assert_eq!(list.shown, [1, 2]);
        list.open(1, root, &tracks);
        assert_eq!(list.shown, [0]);
        list.refresh(root, &tracks, None);
        assert_eq!(list.shown, [0]);
        list.category(0, root, &tracks);
        assert_eq!(list.shown, [0, 1, 2, 3]);
    }

    #[test]
    fn category_indices_match_tracks_after_search_and_rescan() {
        let root = Path::new("/usb");
        let tracks: Vec<_> = [
            ("Night", "Album 10", "Am"),
            ("night ", "Album 2", "8A"),
            ("Sun", "Album 2", "7A"),
            ("", "", "unknown"),
        ]
        .into_iter()
        .enumerate()
        .map(|(id, (artist, album, key))| {
            let mut t = opendj_engine::scan::read_track(id, &root.join(format!("Band/{id}.wav")));
            t.artist = artist.into();
            t.album = album.into();
            t.key = key.into();
            Arc::new(t)
        })
        .collect();
        let mut listing = Listing::default();
        listing.refresh(root, &tracks, None);
        listing.sort(3, root, &tracks);
        assert_eq!(listing.shown, [2, 0, 1, 3]);
        listing.category(1, root, &tracks);
        assert_eq!(listing.name(), "Night");
        assert_eq!(listing.shown, [0, 1]);
        listing.search("album 2", root, &tracks);
        assert_eq!(listing.shown, [1]);
        listing.search("", root, &tracks);
        listing.category(2, root, &tracks);
        assert_eq!(listing.name(), "Album 2");
        assert_eq!(listing.shown, [1, 2]);
        listing.category(3, root, &tracks);
        assert_eq!(listing.current, 12);
        assert_eq!(listing.shown, [2]);
        listing.open(14, root, &tracks);
        assert_eq!(listing.shown, [0, 1]);
        listing.refresh(root, &tracks, None);
        assert_eq!(listing.current, 14);
        assert_eq!(listing.shown, [0, 1]);
        listing.open(24, root, &tracks);
        assert_eq!(listing.shown, [3]);
        listing.category(4, root, &tracks);
        assert!(listing.shown.is_empty());
        assert!(listing.visible.is_empty());
        listing.category(5, root, &tracks);
        listing.open(1, root, &tracks);
        assert_eq!(listing.name(), "Band");
        assert_eq!(listing.shown, [0, 1, 2, 3]);
    }

    #[test]
    fn portable_lists_keep_repeats_and_restore_order_after_sorting() {
        let root = Path::new("/usb");
        let tracks: Vec<_> = [
            (1, "Album/Set 10/a.wav", 95.),
            (0, "Album/Set 2/b.wav", 110.),
        ]
        .into_iter()
        .map(|(id, path, bpm)| {
            let mut t = opendj_engine::scan::read_track(id, &root.join(path));
            t.bpm = bpm;
            Arc::new(t)
        })
        .collect();
        let source = portable::Sources {
            local: vec![portable::Entry {
                key: "m3u:Set".into(),
                name: "Set".into(),
                depth: 1,
                tracks: vec![0, 1, 0],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut lists = None;
        add_playlists(&mut lists, &mut String::new(), source, &tracks);
        let mut listing = Listing::default();
        listing.refresh(root, &tracks, lists.as_ref());
        let folders: Vec<_> = listing
            .nodes
            .iter()
            .filter(|n| matches!(n.opens, Opens::Folder(_)))
            .map(|n| n.name.as_str())
            .collect();
        assert_eq!(folders, ["Album", "Set 2", "Set 10"]);
        listing.open(2, root, &tracks);
        assert_eq!(listing.shown, [1, 0, 1]);
        listing.sort(2, root, &tracks);
        assert_eq!(listing.shown, [0, 1, 1]);
        listing.sort(2, root, &tracks);
        assert_eq!(listing.shown, [1, 1, 0]);
        listing.sort(2, root, &tracks);
        assert_eq!(listing.shown, [1, 0, 1]);
        assert!(listing.sort_column.is_none());
        listing.category(4, root, &tracks);
        assert_eq!(listing.visible.len(), 2);
        listing.open(1, root, &tracks);
        // The second occurrence must remain selected across all three orders.
        assert_eq!(listing.sort_selected(2, 2, root, &tracks), Some(2));
        assert_eq!(listing.sort_selected(2, 2, root, &tracks), Some(1));
        assert_eq!(listing.sort_selected(5, 1, root, &tracks), Some(2));
        assert_eq!(listing.sort_selected(5, -1, root, &tracks), None);
        assert_eq!(listing.sort_selected(5, 42, root, &tracks), None);
        assert_eq!(listing.shown, [1, 0, 1]);
        listing.category(5, root, &tracks);
        assert_eq!(listing.visible.len(), 7);
        listing.open(2, root, &tracks);
        assert_eq!(listing.shown, [1, 0, 1]);
        listing.open(5, root, &tracks);
        assert_eq!(listing.shown, [1]);
    }

    #[test]
    fn refresh_keeps_the_open_child_under_a_folded_parent() {
        let root = Path::new("/usb");
        let tracks: Vec<_> = ["A/B/first.wav", "C/other.wav"]
            .iter()
            .enumerate()
            .map(|(i, file)| Arc::new(opendj_engine::scan::read_track(i, &root.join(file))))
            .collect();
        let mut listing = Listing::default();
        listing.refresh(root, &tracks, None);
        listing.category(5, root, &tracks);
        listing.open(2, root, &tracks);
        listing.toggle(1);
        listing.refresh(root, &tracks, None);
        assert_eq!(listing.current, -1);
        assert_eq!(listing.shown, [0]);
        listing.toggle(1);
        assert_eq!(listing.current, 2);
    }

    #[test]
    fn nested_folders_sort_numerically_and_keep_their_scope() {
        let root = Path::new("/tracks");
        let tracks: Vec<_> = [("A/a.wav", 128.), ("A/B/b.wav", 95.), ("C/c.wav", 80.)]
            .iter()
            .enumerate()
            .map(|(i, (file, bpm))| {
                let mut track = opendj_engine::scan::read_track(i, &root.join(file));
                track.bpm = *bpm;
                Arc::new(track)
            })
            .collect();
        let mut listing = Listing::default();
        listing.refresh(root, &tracks, None);
        listing.open(1, root, &tracks);
        listing.sort(2, root, &tracks);
        assert_eq!(listing.shown, [1, 0]);
        listing.recursive(false, root, &tracks);
        assert_eq!(listing.shown, [0]);
        listing.open(0, root, &tracks);
        assert_eq!(listing.shown, [2, 1, 0]);
        listing.sort(2, root, &tracks);
        assert_eq!(listing.shown, [0, 1, 2]);
        listing.search("b", root, &tracks);
        assert_eq!(listing.shown, [1]);
    }

    #[test]
    fn search_keeps_track_indices_and_folder_scope() {
        let root = Path::new("/tracks");
        let tracks: Vec<_> = ["A/first.wav", "A/second.wav", "B/third.wav"]
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let mut t = opendj_engine::scan::read_track(i, &root.join(name));
                if i > 0 {
                    t.artist = "Soleil".into();
                }
                Arc::new(t)
            })
            .collect();
        let mut listing = Listing::default();
        listing.refresh(root, &tracks, None);
        listing.search(" SOLEIL ", root, &tracks);
        assert_eq!(listing.shown, [1, 2]);
        listing.open(1, root, &tracks);
        assert_eq!(listing.shown, [1]);
        listing.search("", root, &tracks);
        assert_eq!(listing.shown, [0, 1]);
    }
}

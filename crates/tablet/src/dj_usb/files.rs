use super::*;
use crate::{local_music_folder, usb_wave};
use chrono::Utc;
use opendj_engine::{cache, key::Key, loader, phrases};
use opendj_export::{List, Options, Step};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Write},
    time::SystemTime,
};

fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        return Err("Cancelled. No existing library was replaced.".into());
    }
    Ok(())
}

fn exports() -> PathBuf {
    local_music_folder().join("DJ USB Exports")
}
fn destination(target: i32) -> Result<PathBuf> {
    if matches!(target, 1 | 2) {
        return folder::granted((target - 1) as usize)
            .ok_or("Choose this USB in SOURCE first.".into());
    }
    Ok(local_music_folder())
}
fn free(dir: &Path) -> Option<u64> {
    #[cfg(target_vendor = "apple")]
    {
        let path = std::ffi::CString::new(dir.as_os_str().as_encoded_bytes()).ok()?;
        let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
        // SAFETY: statfs initializes the output on success. The C string outlives the call.
        let data = unsafe {
            if libc::statfs(path.as_ptr(), stat.as_mut_ptr()) != 0 {
                return None;
            }
            stat.assume_init()
        };
        Some(data.f_bavail.saturating_mul(u64::from(data.f_bsize)))
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        let _ = dir;
        None
    }
}
fn identity(path: &Path) -> Result<(u64, u64)> {
    let meta = path.symlink_metadata()?;
    if !meta.is_dir() {
        return Err("Choose a regular folder in Files.".into());
    }
    #[cfg(windows)]
    {
        Ok(folder::file_id(path)?)
    }
    #[cfg(not(windows))]
    {
        Ok(file_id(&meta))
    }
}

fn file_id(_meta: &fs::Metadata) -> (u64, u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (_meta.dev(), _meta.ino())
    }
    #[cfg(not(unix))]
    {
        (0, 0)
    }
}

/// TempDir normally removes its entire path on drop. A changed mount or
/// replacement at that path must never be mistaken for our own work.
struct Stage {
    dir: tempfile::TempDir,
    id: (u64, u64),
}

impl Stage {
    fn new(base: &Path) -> Result<Self> {
        let mut dir = tempfile::Builder::new()
            .prefix(".fr-os-")
            .tempdir_in(base)?;
        dir.disable_cleanup(true);
        let id = identity(dir.path())?;
        dir.disable_cleanup(false);
        Ok(Self { dir, id })
    }

    fn keep(mut self) -> PathBuf {
        self.dir.disable_cleanup(true);
        self.dir.path().to_owned()
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if identity(self.dir.path()).ok() != Some(self.id) {
            self.dir.disable_cleanup(true);
        }
    }
}

#[derive(PartialEq)]
struct Input {
    path: PathBuf,
    id: (u64, u64),
    bytes: u64,
    modified: Option<SystemTime>,
    grant: Option<usize>,
}
impl Input {
    fn record(path: PathBuf, meta: &fs::Metadata) -> Self {
        let grant = folder::slot_for(&path);
        Self {
            path,
            id: file_id(meta),
            bytes: meta.len(),
            modified: meta.modified().ok(),
            grant,
        }
    }

    fn check(&self) -> Result<()> {
        let meta = self.path.symlink_metadata()?;
        let online = self.grant.is_none_or(|slot| {
            folder::granted(slot).is_some_and(|root| self.path.starts_with(root))
        });
        if !online || !meta.is_file() || *self != Self::record(self.path.clone(), &meta) {
            return Err("An input changed or disconnected. Preview the selection again.".into());
        }
        Ok(())
    }
}
fn empty(root: &Path, skip: Option<&Path>) -> Result<bool> {
    for item in fs::read_dir(root)? {
        let p = item?.path();
        if skip == Some(&p) {
            continue;
        }
        if !matches!(
            p.file_name().and_then(|x| x.to_str()),
            Some(
                ".Spotlight-V100"
                    | ".fseventsd"
                    | ".DS_Store"
                    | ".Trashes"
                    | "System Volume Information"
            )
        ) {
            return Ok(false);
        }
    }
    Ok(true)
}
fn hash(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut file = File::open(path)?;
    let mut digest = Sha256::new();
    let mut buf = vec![0u8; 128 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
    }
    Ok(digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

#[derive(PartialEq)]
pub(super) struct Plan {
    action: i32,
    target: i32,
    root: PathBuf,
    identity: (u64, u64),
    direct: bool,
    inputs: Vec<Input>,
    source: Option<(PathBuf, (u64, u64))>,
    checksum: Option<Input>,
    output: String,
    required: u64,
    pub(super) message: String,
}
impl Plan {
    fn guard(&self) -> Result<()> {
        if destination(self.target)? != self.root || identity(&self.root)? != self.identity {
            return Err("Destination changed. Choose it again in SOURCE.".into());
        }
        if let Some((root, id)) = &self.source {
            if identity(root)? != *id
                || (self.action == 6
                    && !folder::slot_for(root)
                        .and_then(folder::granted)
                        .is_some_and(|grant| root.starts_with(grant)))
            {
                return Err("The source drive changed or disconnected.".into());
            }
        }
        if let Some(checksum) = &self.checksum {
            checksum.check()?;
        }
        Ok(())
    }

    fn check_inputs(&self) -> Result<()> {
        for input in &self.inputs {
            input.check()?;
        }
        self.guard()
    }
}

fn archive_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut stack = vec![root.to_owned()];
    let mut files = vec![];
    while let Some(path) = stack.pop() {
        for entry in fs::read_dir(path)? {
            let e = entry?;
            let name = e.file_name();
            let value = name.to_str().ok_or("Unsupported file name.")?;
            if value.starts_with("._")
                || matches!(
                    value,
                    ".Spotlight-V100"
                        | ".DS_Store"
                        | ".fseventsd"
                        | ".Trashes"
                        | "__MACOSX"
                        | "System Volume Information"
                )
            {
                continue;
            }
            if value.contains(['\\', ':', '\n', '\r']) {
                return Err("Unsupported portable path.".into());
            }
            let kind = e.file_type()?;
            if kind.is_dir() {
                stack.push(e.path());
            } else if kind.is_file() {
                files.push(e.path());
            } else {
                return Err("Links or unavailable cloud files cannot be backed up.".into());
            }
        }
    }
    files.sort();
    Ok(files)
}
fn last_backup() -> Result<PathBuf> {
    let root = exports();
    fs::read_dir(&root)?
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name().to_string_lossy().starts_with("Backup ")
                && e.file_type().is_ok_and(|k| k.is_dir())
                && e.path().with_extension("sha256").is_file()
        })
        .map(|e| e.path())
        .max()
        .ok_or("No verified backup in Files.".into())
}
pub(super) fn plan(set: &Set) -> Result<Plan> {
    let restore = set.action == 7;
    let backup = set.action == 6;
    let target = if backup { 0 } else { set.target };
    let root = destination(target)?;
    let external = matches!(target, 1 | 2);
    let direct = external && empty(&root, None)?;
    if restore && !direct {
        return Err("Choose an empty USB 1 or USB 2 destination first.".into());
    }
    let mut inputs = vec![];
    let mut total = 0u64;
    let mut cached = 0;
    let mut missing = 0;
    let source = if restore {
        last_backup()?
    } else {
        set.root.clone()
    };
    let source_identity = if backup || restore {
        Some((source.clone(), identity(&source)?))
    } else {
        None
    };
    let checksum = if restore {
        let path = source.with_extension("sha256");
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() > 64 * 1024 * 1024 {
            return Err("Invalid backup verification file.".into());
        }
        Some(Input::record(path, &meta))
    } else {
        None
    };
    let paths: Vec<_> = if restore || backup {
        if backup && (folder::slot_for(&source).is_none() || exports().starts_with(&source)) {
            return Err("Select a USB folder as your active music source first.".into());
        }
        archive_files(&source)?
    } else {
        set.songs
            .iter()
            .filter_map(|t| path_of(t).map(Path::to_owned))
            .collect()
    };
    if paths.is_empty() {
        return Err("No files in this selection. Use Browse or Tag List first.".into());
    }
    for p in paths {
        let Ok(m) = p.symlink_metadata() else {
            missing += 1;
            continue;
        };
        if !m.is_file() || opendj_engine::scan::is_cloud_only(&p) {
            missing += 1;
            continue;
        }
        total = total.saturating_add(m.len());
        if !restore && !backup && cache::overview(&p).is_some() {
            cached += 1;
        }
        inputs.push(Input::record(p, &m));
    }
    if missing > 0 {
        return Err(format!("{missing} missing or cloud-only files. Download them in Files or select a different set.").into());
    }
    let n = inputs.len();
    let allowance = if restore || backup { 32768 } else { 2_000_000 };
    let required = total
        .saturating_add((n as u64).saturating_mul(allowance))
        .saturating_add(8_000_000)
        .checked_mul(if target == 3 { 2 } else { 1 })
        .filter(|&bytes| bytes != u64::MAX)
        .ok_or("This selection is too large to stage safely.")?;
    let free = free(&root);
    if free.is_some_and(|n| n < required) {
        return Err(format!(
            "Insufficient free space. Allow {} MB.",
            required / 1_000_000
        )
        .into());
    }
    let operation = if backup {
        "Backup".to_owned()
    } else if restore {
        format!(
            "Restore {}",
            source.file_name().unwrap_or_default().to_string_lossy()
        )
    } else {
        format!(
            "{} · {} · {cached} cached · {} need analysis",
            set.title,
            ["Dual Pioneer", "Legacy", "OneLibrary", "Engine DJ", "Audio"][set.format as usize],
            if set.format == 4 && !set.portable {
                0
            } else {
                n - cached
            }
        )
    };
    let location = if external {
        format!("USB {target}")
    } else {
        "Files / FR-AZ / DJ USB Exports".into()
    };
    let message = format!(
        "{operation}\n{location} · {n} files · allow {} MB · {}\n{}",
        required / 1_000_000,
        free.map_or("space unknown".into(), |f| format!(
            "{} MB free",
            f / 1_000_000
        )),
        if direct {
            "Empty destination. Write at the selected root."
        } else if target == 3 {
            "Create a new ZIP with no enclosing folder."
        } else {
            "Create a separate dated snapshot. Existing files will stay in place."
        }
    );
    Ok(Plan {
        action: set.action,
        target,
        identity: identity(&root)?,
        root,
        direct,
        inputs,
        source: source_identity,
        checksum,
        output: format!(
            "{}-{}-{}-{}-{}",
            set.title, set.format, set.bxv, set.portable, set.m3u
        ),
        required,
        message,
    })
}
fn suggest(t: &mut Track) {
    let parts = phrases::stored(t);
    if t.grid.is_empty() || parts.is_empty() {
        return;
    }
    let first = |kind: &str| {
        parts
            .iter()
            .find(|p| p.kind.name() == kind)
            .map(|p| p.start)
    };
    let drops: Vec<_> = parts
        .iter()
        .filter(|p| p.kind.name() == "Drop" && p.energy >= 6)
        .map(|p| p.start)
        .collect();
    let d = drops.first().copied();
    let e = drops.get(1).copied();
    let breakdown = parts
        .iter()
        .find(|p| {
            p.kind.name() == "Breakdown"
                && d.is_some_and(|d| d < p.start)
                && e.is_none_or(|e| p.start < e)
        })
        .map(|p| p.start);
    for (number, (time, offset, name, color)) in [
        (first("Intro").map(|_| t.first_beat), 0., "Intro", 0x56d778),
        (d, -128., "32 bars to drop", 0x39c2ff),
        (d, -64., "16 bars to drop", 0x287be6),
        (d, 0., "Drop 1", 0xff5b38),
        (breakdown, 0., "Breakdown", 0xaf72eb),
        (e, -64., "16 bars to drop 2", 0x287be6),
        (e, 0., "Drop 2", 0xff5b38),
        (first("Outro"), 0., "Outro", 0xe6a742),
    ]
    .into_iter()
    .enumerate()
    {
        let Some(time) = time else { continue };
        let seconds = t.grid.seconds_at(t.grid.beat_at(time).round() + offset);
        if seconds < 0.
            || seconds >= t.duration
            || t.info
                .hotcues
                .iter()
                .any(|c| c.number == number || (c.seconds - seconds).abs() < 0.03)
        {
            continue;
        }
        t.info.hotcues.push(Hotcue {
            number,
            seconds,
            end: None,
            name: name.into(),
            color: Some(color),
        });
    }
}
fn inspect(root: &Path, expected: Option<(usize, i32)>) -> Result<String> {
    let (files, cloud, side) = folder::audio_files(root);
    let mut preview_cache = std::collections::HashMap::new();
    let rows = portable::inspect(root, &files, &side, |path| {
        *preview_cache
            .entry(path.to_owned())
            .or_insert_with(|| usb_wave::exported(path).is_some())
    });
    let mut msg = format!("{} audio · {} cloud", files.len(), cloud.len());
    if rows.is_empty() {
        msg.push_str("\nNo native database found at this root.");
    }
    let mut valid = true;
    for (name, n, found, analysis, previews, lists) in &rows {
        valid &= *n > 0 && n == found && (name == "Engine DJ" || (analysis == n && previews == n));
        msg.push_str(&format!(
            "\n{name}   {found}/{n} tracks · {analysis} ANLZ · {previews} previews · {lists} playlists"
        ));
    }
    if let Some((n, format)) = expected {
        let expected_names: &[&str] = match format {
            0 => &["Legacy", "OneLibrary"],
            1 => &["Legacy"],
            2 => &["OneLibrary"],
            3 => &["Engine DJ"],
            _ => &[],
        };
        if n != files.len()
            || !valid
            || expected_names
                .iter()
                .any(|name| !rows.iter().any(|r| r.0 == *name && r.1 == n && r.5 > 0))
        {
            return Err(format!("Validation failed. No export published.\n{msg}").into());
        }
    }
    if !rows.is_empty() {
        if rows
            .windows(2)
            .any(|w| w[0].1 != w[1].1 || w[0].5 != w[1].5)
        {
            msg.push_str("\nDatabase counts differ. Check playlists.");
        }
        msg.push_str(if valid {
            "\nReferences checked. Test on the physical player."
        } else {
            "\nCheck missing music, analysis or unreadable databases."
        });
    }
    Ok(msg)
}
fn details(track: &Track, id: usize, path: &str, sha: String) -> serde_json::Value {
    let cues=track.info.hotcues.iter().map(|c|json!({
        "slot":if c.is_memory(){String::new()}else{((b'A'+c.number.min(25) as u8) as char).to_string()},
        "type":if c.is_memory(){"memory"}else{"hot"},"name":c.name,"time":c.seconds,"end":c.end,
        "color":c.color.map_or(String::new(),|x|format!("#{x:06x}"))
    })).collect::<Vec<_>>();
    let waveform = path_of(track)
        .and_then(cache::overview)
        .unwrap_or_default()
        .iter()
        .map(|bin| {
            [
                bin[0] as f32 / 255.,
                bin[1] as f32 / 255.,
                bin[2] as f32 / 255.,
            ]
        })
        .collect::<Vec<_>>();
    let phrases = phrases::stored(track)
        .iter()
        .map(|p| json!({"time":p.start,"kind":p.kind.name(),"energy":p.energy}))
        .collect::<Vec<_>>();
    json!({"id":id.to_string(),"path":path,"sha256":sha,"title":track.title,"artist":track.artist,"album":track.album,"genre":track.genre,
      "duration":track.duration,"bpm":track.bpm,"key":track.key,"camelot":Key::parse(&track.key).map(|k|k.camelot()),
      "downbeat":track.first_beat,"grid":track.grid.markers().iter().map(|m|[m.seconds,m.bpm]).collect::<Vec<_>>(),
      "manual":if track.info.fixed_grid {vec!["cues","bpm","downbeat","beatgrid"]}else{vec!["cues"]},
      "beatgrid":track.grid.markers().iter().map(|m|json!({"time":m.seconds,"bpm":m.bpm,"beats_per_bar":4})).collect::<Vec<_>>(),
      "waveform":waveform,"cues":cues,"phrases":phrases,"analysis_version":"opendj-1"})
}

fn prepare(set: &Set, stage: &Path, stop: &AtomicBool, notify: Notify) -> Result<String> {
    let mut tracks = vec![];
    let mut issues = vec![];
    let mut rows = vec![];
    let total = set.songs.len();
    if total == 0 {
        return Err("Select music in Browse or Tag List first.".into());
    }
    for (i, t) in set.songs.iter().enumerate() {
        check(stop)?;
        notify(
            i as f32 / total as f32 * 0.45,
            format!("Analyzing {} / {total} · {}", i + 1, t.title),
        );
        if set.format == 4 && !set.portable && set.action == 4 {
            tracks.push((**t).clone());
            continue;
        }
        match loader::analyse_file(t, false) {
            Ok(mut track) => {
                if set.bxv {
                    suggest(&mut track);
                }
                if rows.len() < 100 {
                    rows.push(format!(
                        "{}   ·   {:.1} BPM   {}   ·   {} cues",
                        track.title,
                        track.bpm,
                        track.key,
                        track.info.hotcues.len()
                    ));
                }
                tracks.push(track);
            }
            Err(e) => issues.push(format!("{} · {e}", t.title)),
        }
    }
    if set.action == 2 {
        return Ok(format!(
            "{} analyzed · {} unresolved\n{}\n{}",
            tracks.len(),
            issues.len(),
            issues.join("\n"),
            rows.join("\n")
        ));
    }
    if !issues.is_empty() {
        return Err(format!(
            "Resolve these before export or narrow the selection.\n{}",
            issues.join("\n")
        )
        .into());
    }
    let mut title = String::new();
    let paths = if set.format == 4 {
        fs::create_dir(stage.join("Contents"))?;
        let mut paths = vec![];
        for (i, t) in tracks.iter().enumerate() {
            check(stop)?;
            let p = path_of(t).ok_or("Missing local audio")?;
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("Invalid song name")?;
            if name.contains(['/', ':', '\\', '\n', '\r']) {
                return Err("Unsupported file name.".into());
            }
            let dest = format!("Contents/{:04} {name}", i + 1);
            fs::copy(p, stage.join(&dest))?;
            paths.push(dest);
        }
        title.push_str("Audio files only. No player database.");
        paths
    } else {
        let options = Options {
            root: stage.into(),
            name: "FR-AZ".into(),
            device_library: matches!(set.format, 0 | 1),
            one_library: matches!(set.format, 0 | 2),
            engine_dj: set.format == 3,
            camelot: true,
        };
        let list = List {
            name: set.title.clone(),
            tracks: (0..tracks.len()).collect(),
            ..Default::default()
        };
        let report = opendj_export::export(&tracks, &[list], &options, &mut |step| {
            match step {
                Step::Track { done, total, title } => notify(
                    0.45 + 0.35 * done as f32 / total as f32,
                    format!("Copying {} / {total} · {title}", done + 1),
                ),
                Step::Library => notify(0.82, "Writing player databases…".into()),
            }
            !stop.load(Ordering::Acquire)
        })?;
        if !report.skipped.is_empty() || report.tracks != total || report.audio_paths.len() != total
        {
            return Err(format!(
                "Incomplete export. {} tracks skipped. Nothing published.",
                report.skipped.len()
            )
            .into());
        }
        title.push_str(&inspect(stage, Some((total, set.format)))?);
        if report.hot_cues_dropped != 0 {
            title.push_str("\nPlayer hot cues limited to A–H.");
        }
        report.audio_paths
    };
    // Stream one row at a time. A whole set of JSON waveform values can
    // otherwise exceed an iPhone's memory budget before it reaches disk.
    let mut manifest = if set.portable {
        // Keep portable libraries readable by earlier versions and the desktop importer.
        let folder = stage.join("FR-OS");
        fs::create_dir(&folder)?;
        let mut writer = io::BufWriter::new(File::create_new(folder.join("library.json"))?);
        writer.write_all(br#"{"version":1,"tracks":["#)?;
        Some(writer)
    } else {
        None
    };
    for (i, (track, path)) in tracks.iter().zip(&paths).enumerate() {
        check(stop)?;
        notify(
            0.85 + 0.12 * i as f32 / total as f32,
            format!("Checking audio {} / {total}", i + 1),
        );
        let sha = hash(&stage.join(path))?;
        if sha != hash(path_of(track).ok_or("Missing source")?)? {
            return Err("Audio failed checksum validation.".into());
        }
        if let Some(writer) = &mut manifest {
            if i != 0 {
                writer.write_all(b",")?;
            }
            serde_json::to_writer(writer, &details(track, i, path, sha))?;
        }
    }
    if set.m3u {
        fs::write(
            stage.join("FR-AZ Set.m3u8"),
            format!("#EXTM3U\n{}\n", paths.join("\n")),
        )?;
    }
    if let Some(mut writer) = manifest {
        writer.write_all(br#"],"synced":"#)?;
        serde_json::to_writer(&mut writer, &Utc::now().to_rfc3339())?;
        writer.write_all(br#","playlists":"#)?;
        serde_json::to_writer(
            &mut writer,
            &json!([{
                "id":"set","name":set.title,"parent":"","folder":false,
                "tracks":(0..total).map(|i|i.to_string()).collect::<Vec<_>>()
            }]),
        )?;
        writer.write_all(b"}")?;
        writer.flush()?;
        writer.get_ref().sync_all()?;
    }
    Ok(title)
}
fn snapshot(
    plan: &Plan,
    set: &Set,
    stage: &Path,
    stop: &AtomicBool,
    notify: Notify,
) -> Result<Vec<u8>> {
    let restore = set.action == 7;
    let root = &plan.source.as_ref().ok_or("No snapshot source.")?.0;
    let mut hashes = std::collections::BTreeMap::new();
    let expected: std::collections::BTreeMap<PathBuf, String> = if restore {
        serde_json::from_reader(File::open(root.with_extension("sha256"))?)?
    } else {
        Default::default()
    };
    if restore && expected.len() != plan.inputs.len() {
        return Err("Backup contents changed. Restore cancelled.".into());
    }
    for (i, input) in plan.inputs.iter().enumerate() {
        input.check()?;
        let path = &input.path;
        check(stop)?;
        plan.guard()?;
        let rel = path.strip_prefix(root)?;
        notify(
            i as f32 / plan.inputs.len() as f32,
            format!("Verifying {} / {}", i + 1, plan.inputs.len()),
        );
        let out = stage.join(rel);
        fs::create_dir_all(out.parent().ok_or("Invalid backup path")?)?;
        let mut f = File::create_new(&out)?;
        io::copy(&mut File::open(path)?, &mut f)?;
        f.sync_all()?;
        let sha = hash(&out)?;
        if sha != hash(path)? || (restore && expected.get(rel) != Some(&sha)) {
            return Err("Snapshot verification failed.".into());
        }
        hashes.insert(rel.to_owned(), sha);
    }
    Ok(serde_json::to_vec(&hashes)?)
}
fn archive(stage: &Path, dest: &Path, stop: &AtomicBool) -> Result<()> {
    let files = archive_files(stage)?;
    let mut temp = tempfile::NamedTempFile::new_in(dest.parent().ok_or("No output directory")?)?;
    let mut writer = zip::ZipWriter::new(temp.as_file_mut());
    for path in files {
        check(stop)?;
        let name = path
            .strip_prefix(stage)?
            .to_str()
            .ok_or("Unsupported path")?
            .replace('\\', "/");
        writer.start_file(
            name,
            zip::write::SimpleFileOptions::default()
                .large_file(path.metadata()?.len() > u32::MAX as u64)
                .compression_method(zip::CompressionMethod::Stored),
        )?;
        io::copy(&mut File::open(path)?, &mut writer)?;
    }
    writer.finish()?.sync_all()?;
    let mut test = zip::ZipArchive::new(File::open(temp.path())?)?;
    for i in 0..test.len() {
        check(stop)?;
        io::copy(&mut test.by_index(i)?, &mut io::sink())?;
    }
    temp.persist_noclobber(dest)?;
    Ok(())
}
fn publish(src: &Path, dst: &Path) -> Result<()> {
    if dst.try_exists()? {
        return Err("The destination changed. Nothing will be overwritten.".into());
    }
    #[cfg(target_vendor = "apple")]
    {
        let a = std::ffi::CString::new(src.as_os_str().as_encoded_bytes())?;
        let b = std::ffi::CString::new(dst.as_os_str().as_encoded_bytes())?;
        // SAFETY: live NUL-terminated paths. The OS refuses a concurrent replacement.
        if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
    }
    #[cfg(not(target_vendor = "apple"))]
    fs::rename(src, dst)?;
    Ok(())
}
pub(super) fn run(
    set: Set,
    confirmed: Option<Plan>,
    stop: &AtomicBool,
    notify: Notify,
) -> Result<Event> {
    if set.action == 5 {
        return Ok(Event::Done(inspect(&set.root, None)?));
    }
    if set.action == 2 {
        return Ok(Event::Done(prepare(&set, Path::new(""), stop, notify)?));
    }
    let plan = plan(&set)?;
    if set.action != 6 {
        let Some(mut preview) = confirmed else {
            return Ok(Event::Preview(plan));
        };
        // Available space is a live measurement. The identity and inputs must be identical.
        preview.message.clone_from(&plan.message);
        if preview != plan {
            return Err("Selection or target changed. Preview again.".into());
        }
    }
    check(stop)?;
    plan.check_inputs()?;
    let base = if matches!(plan.target, 1 | 2) {
        plan.root.clone()
    } else {
        let path = exports();
        if !path.try_exists()? {
            fs::create_dir(&path)?;
        }
        identity(&path)?;
        path
    };
    let temp = Stage::new(&base)?;
    let stage = temp.dir.path();
    let stage_id = temp.id;
    let mut sums = vec![];
    let msg = if matches!(set.action, 6 | 7) {
        sums = snapshot(&plan, &set, stage, stop, notify)?;
        format!("{} files verified by SHA-256.", plan.inputs.len())
    } else {
        prepare(&set, stage, stop, notify)?
    };
    check(stop)?;
    plan.check_inputs()?;
    if identity(stage)? != stage_id {
        return Err("The staging directory changed. Publication cancelled.".into());
    }
    let stamp = Utc::now().format("%Y-%m-%d %H%M%S").to_string();
    let name = if set.action == 6 {
        format!("Backup {stamp}")
    } else {
        format!("DJ Set {stamp}")
    };
    let mut output = base.join(&name);
    if plan.target == 3 {
        output.set_extension("zip");
        archive(stage, &output, stop)?;
    } else if plan.direct {
        if !empty(&base, Some(stage))? {
            return Err("Destination no longer empty. Check the target.".into());
        }
        let mut entries = fs::read_dir(stage)?.collect::<io::Result<Vec<_>>>()?;
        // On FAT volumes AppleDouble data follows the file automatically.
        entries.retain(|e| {
            !e.file_name().to_string_lossy().starts_with("._") && e.file_name() != ".DS_Store"
        });
        entries.sort_by_key(|e| {
            matches!(
                e.file_name()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .as_str(),
                "pioneer" | ".pioneer" | "engine library"
            )
        });
        for e in &entries {
            match base.join(e.file_name()).symlink_metadata() {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                _ => return Err("A destination entry already exists. Nothing published.".into()),
            }
        }
        check(stop)?;
        // Multiple top-level items cannot be renamed atomically as a group.
        // Complete this short commit even if Stop was tapped after it started.
        for (index, entry) in entries.into_iter().enumerate() {
            let result = plan.guard().and_then(|_| {
                if identity(stage)? != stage_id {
                    return Err("Staging directory changed.".into());
                }
                publish(&entry.path(), &base.join(entry.file_name()))
            });
            if let Err(error) = result {
                let kept = temp.keep();
                let name = kept.file_name().unwrap_or_default().to_string_lossy();
                return Err(format!("Publication interrupted after {index} items. Do not use this drive yet. Remaining files were left in the hidden {name} folder. {error}").into());
            }
        }
        output = base;
    } else {
        publish(stage, &output)?;
        if set.action == 6 {
            let mut file = File::create_new(output.with_extension("sha256"))?;
            file.write_all(&sums)?;
            file.sync_all()?;
        }
    }
    let where_to = output.file_name().unwrap_or_default().to_string_lossy();
    let hint = if !plan.direct && set.action == 4 {
        "\nCopy the set’s contents to a blank drive root before playing."
    } else {
        ""
    };
    Ok(Event::Done(format!("{where_to}\n{msg}{hint}")))
}

#[cfg(all(target_os = "ios", target_abi = "sim"))]
pub(super) fn smoke() -> Result<String> {
    let root = local_music_folder();
    let test = root.join("DJ USB Test");
    let path = test.join("Été 120.wav");
    let track = opendj_engine::scan::read_track(0, &path);
    let mut set = Set {
        songs: vec![Arc::new(track)],
        root: test,
        title: "Été".into(),
        format: 0,
        target: 0,
        portable: true,
        m3u: true,
        bxv: false,
        action: 4,
    };
    let stop = AtomicBool::new(false);
    let notify = |_: f32, msg: String| eprintln!("USB test {msg}");
    let pending = plan(&set)?;
    let preview = pending.message.clone();
    let tmp = tempfile::tempdir()?;
    let result = prepare(&set, tmp.path(), &stop, &notify)?;
    let (files, _, side) = folder::audio_files(tmp.path());
    let scan = portable::read(tmp.path(), &files, &side);
    if scan.portable.len() != 1 || scan.rekordbox.is_empty() || scan.local.is_empty() {
        return Err("FR-AZ round trip failed".into());
    }
    archive(tmp.path(), &tmp.path().with_extension("zip"), &stop)?;
    fs::remove_file(tmp.path().with_extension("zip"))?;
    let media = tmp.path().join("Contents");
    if !media.is_dir() || publish(&media, tmp.path()).is_ok() {
        return Err("Collision guard failed".into());
    }
    set.title = "Changed".into();
    if run(set, Some(pending), &stop, &notify).is_ok() {
        return Err("Stale preview accepted".into());
    }
    Ok(format!("PASS\n{preview}\n{result}"))
}

#[cfg(all(test, unix))]
mod safety_tests {
    use super::*;

    #[test]
    fn staging_cleanup_leaves_a_replacement_directory_untouched() {
        let root = tempfile::tempdir().unwrap();
        let stage = Stage::new(root.path()).unwrap();
        let path = stage.dir.path().to_owned();
        fs::rename(&path, root.path().join("moved")).unwrap();
        fs::create_dir(&path).unwrap();
        fs::write(path.join("external"), b"preserve").unwrap();
        drop(stage);
        assert_eq!(fs::read(path.join("external")).unwrap(), b"preserve");
    }

    #[test]
    fn source_replaced_with_same_length_is_rejected() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("example.wav");
        fs::write(&path, b"first").unwrap();
        let input = Input::record(path.clone(), &path.symlink_metadata().unwrap());
        fs::rename(&path, root.path().join("moved")).unwrap();
        fs::write(&path, b"other").unwrap();
        assert!(input.check().is_err());
    }
}

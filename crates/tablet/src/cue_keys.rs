//! Cue keys for tracks stored inside the iPad app's containers.
use std::collections::BTreeMap;
use std::path::Path;

pub(super) fn scoped(path: &Path, root: &Path, scope: &str) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    Some(format!("{scope}://{}", relative.to_string_lossy()))
}

// Build 1 saved absolute paths. Only recognize the app's two local roots.
// A USB folder or a file provider can have a Documents directory of its own.
fn legacy_key(key: &str) -> Option<String> {
    let path = key.strip_prefix("/private").unwrap_or(key);
    let (tail, subdir, scope) =
        if let Some(rest) = path.strip_prefix("/var/containers/Bundle/Application/") {
            (rest, "openDJ.app/Practice/", "practice")
        } else {
            (
                path.strip_prefix("/var/mobile/Containers/Data/Application/")?,
                "Documents/",
                "documents",
            )
        };
    let (id, file) = tail.split_once('/')?;
    if id.len() != 36
        || !id.bytes().enumerate().all(|(i, byte)| match i {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
    {
        return None;
    }
    Some(format!("{scope}://{}", file.strip_prefix(subdir)?))
}

pub(super) fn migrate<T>(tracks: &mut BTreeMap<String, T>) {
    let renames: Vec<_> = tracks
        .keys()
        .filter_map(|k| legacy_key(k).map(|new| (k.clone(), new)))
        .collect();
    for (old, new) in renames {
        if let Some(cues) = tracks.remove(&old) {
            // A newer entry wins, even if the user cleared every cue.
            tracks.entry(new).or_insert(cues);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_updates_keep_cues_scoped_to_their_music_source() {
        let before = Path::new("/Container/AAA/openDJ.app/Practice");
        let after = Path::new("/Container/BBB/openDJ.app/Practice");
        let original = scoped(&before.join("demo.wav"), before, "practice");
        assert_eq!(original, scoped(&after.join("demo.wav"), after, "practice"));
        assert_ne!(
            original,
            scoped(&after.join("demo.wav"), after, "documents")
        );
        assert_ne!(
            original,
            scoped(&after.join("set/demo.wav"), after, "practice")
        );
        assert_eq!(
            scoped(Path::new("/USB/Practice/demo.wav"), after, "practice"),
            None
        );
    }

    #[test]
    fn import_old_container_paths_without_reviving_deleted_cues() {
        let root = "/private/var/containers/Bundle/Application/6C18B114-559A-41CB-A333-6350EFE78F22/openDJ.app/Practice";
        let docs = "/var/mobile/Containers/Data/Application/6C18B114-559A-41CB-A333-6350EFE78F22/Documents";
        let external = "/Volumes/Music/Documents/set/demo.wav";
        let mut tracks = BTreeMap::from([
            (format!("{root}/demo.wav"), vec![1]),
            (format!("{docs}/set/demo.wav"), vec![2]),
            (format!("{docs}/deleted.wav"), vec![3]),
            ("documents://deleted.wav".into(), vec![]),
            (external.into(), vec![4]),
        ]);
        migrate(&mut tracks);
        assert_eq!(tracks["practice://demo.wav"], [1]);
        assert_eq!(tracks["documents://set/demo.wav"], [2]);
        assert!(tracks["documents://deleted.wav"].is_empty());
        assert_eq!(tracks[external], [4]);
        assert_eq!(tracks.len(), 4);
    }
}

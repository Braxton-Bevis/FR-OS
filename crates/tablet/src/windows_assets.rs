//! Self-contained Windows package. The controller runtime needs real paths
//! for scripts and device descriptors, including on a controller reload.
//! Never remove a shared cache or load code beside an arbitrary download.
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::{Builder, TempDir};

include!(concat!(env!("OUT_DIR"), "/windows_controllers.rs"));

const NOTICES: &[(&str, &[u8])] = &[
    ("NOTICE", include_bytes!("../../../NOTICE")),
    ("LICENSE-GPL2.txt", include_bytes!("../../../LICENSE")),
    (
        "LICENSE-GPL3.txt",
        include_bytes!("../../../res/windows/LICENSE-GPL3.txt"),
    ),
    ("README.txt", include_bytes!("../windows/README.txt")),
];

/// A new, unpredictable directory per process avoids racing another open
/// window or trusting files left behind by an older build.
fn write_assets(
    parent: &Path,
    assets: &[(&str, &[u8])],
    external: Option<&Path>,
) -> io::Result<TempDir> {
    fs::create_dir_all(parent)?;
    let dir = Builder::new().prefix("FR-AZ-").tempdir_in(parent)?;
    for &(name, embedded) in assets {
        let path = dir.path().join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let custom = external
            .and_then(|p| fs::read(p.join(name)).ok())
            .filter(|data| !data.is_empty());
        let bytes = custom.as_deref().unwrap_or(embedded);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.write_all(bytes)?;
        drop(file);
        if fs::read(&path)? != bytes {
            return Err(io::Error::other("incomplete FR-AZ resource"));
        }
    }
    Ok(dir)
}

fn notices_match(dir: &Path) -> bool {
    NOTICES.iter().all(|&(name, bytes)| {
        let path = dir.join(name);
        path.symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64)
            && fs::read(path).is_ok_and(|data| data == bytes)
    })
}

/// Publish complete documents together. Never overwrite somebody else's
/// files or leave partly written license text after a concurrent launch.
fn install_notices(parent: &Path) -> io::Result<()> {
    let destination = parent.join("Notices");
    if notices_match(&destination) {
        return Ok(());
    }
    let dir = write_assets(parent, NOTICES, None)?;
    match fs::rename(dir.path(), &destination) {
        Ok(()) => {
            // The old staging path is no longer ours to clean up.
            let _ = dir.keep();
            Ok(())
        }
        Err(_) if notices_match(&destination) => Ok(()),
        // Preserve any older or edited documents alongside the new copy.
        Err(_) => {
            let versioned = destination.join("1.1");
            if notices_match(&versioned) {
                return Ok(());
            }
            fs::rename(dir.path(), &versioned)?;
            let _ = dir.keep();
            Ok(())
        }
    }
}

fn private_directories() -> impl Iterator<Item = PathBuf> {
    [
        opendj_engine::paths::config_base(),
        opendj_engine::paths::cache_base(),
        Some(std::env::temp_dir()),
    ]
    .into_iter()
    .flatten()
    .filter(|p| p.is_absolute())
    .map(|p| p.join("FR-AZ"))
}

pub(super) fn prepare(midi: bool) -> Option<TempDir> {
    if !private_directories().any(|p| install_notices(&p).is_ok()) {
        eprintln!("Unable to save FR-AZ notices. See https://barometer.bar/fr-os");
    }
    if !midi {
        return None;
    }
    // Explicit OPENDJ_CONTROLLERS overrides are supported, even when
    // only some of the scripts are customized. Fall back to built-ins
    // for absent files. Never search the user's Downloads directory.
    let custom = std::env::var_os("OPENDJ_CONTROLLERS")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let cache = opendj_engine::paths::cache_base().map(|p| p.join("FR-AZ"));
    for parent in cache.into_iter().chain(private_directories()) {
        if let Ok(dir) = write_assets(&parent, CONTROLLERS, custom.as_deref()) {
            return Some(dir);
        }
    }
    eprintln!("Unable to initialize the FR-AZ controller library");
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_embedded_file_matches_the_tablet_and_loads_without_neighbors() {
        let root = tempfile::tempdir().unwrap();
        let dir = write_assets(root.path(), CONTROLLERS, None).unwrap();
        assert_eq!(CONTROLLERS.len(), crate::controller_files().count());
        for name in crate::controller_files() {
            let path = dir.path().join(name);
            let original = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../res/controllers")
                .join(name);
            assert_eq!(fs::read(&path).unwrap(), fs::read(original).unwrap());
            if name.ends_with(".opendj-mapping") {
                opendj_controllers::format::OpenDjMapping::read(&path).unwrap();
            }
        }
    }

    #[test]
    fn concurrent_players_have_private_files_and_preserve_external_overrides() {
        let root = tempfile::tempdir().unwrap();
        let custom = tempfile::tempdir().unwrap();
        let script = "Numark-NS6II-scripts.js";
        fs::write(custom.path().join(script), b"// override").unwrap();
        let one = write_assets(root.path(), CONTROLLERS, None).unwrap();
        let two = write_assets(root.path(), CONTROLLERS, Some(custom.path())).unwrap();
        assert_ne!(one.path(), two.path());
        assert_ne!(fs::read(one.path().join(script)).unwrap(), b"// override");
        drop(one);
        assert_eq!(fs::read(two.path().join(script)).unwrap(), b"// override");
        assert!(two
            .path()
            .join("devices/Numark NS6II.opendj-device")
            .is_file());
    }

    #[test]
    fn notices_are_standalone_and_existing_documents_are_untouched() {
        let root = tempfile::tempdir().unwrap();
        install_notices(root.path()).unwrap();
        let destination = root.path().join("Notices");
        assert!(notices_match(&destination));
        fs::write(destination.join("README.txt"), b"older notes").unwrap();
        install_notices(root.path()).unwrap();
        assert_eq!(
            fs::read(destination.join("README.txt")).unwrap(),
            b"older notes"
        );
        assert!(notices_match(&destination.join("1.1")));
        install_notices(root.path()).unwrap();
    }
}

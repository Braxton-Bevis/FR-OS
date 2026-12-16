//! The music folder the user picked, and its iCloud Drive tracks.
//!
//! An iPadOS app sees only its own Documents folder, unless the user picks
//! another with the system's folder picker. The pick grants access to the
//! folder and everything in it, and a bookmark of it keeps that access
//! across launches. A folder in iCloud Drive holds tracks that may not be
//! on the iPad yet: they are listed by name and downloaded in the
//! background.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A folder the picker returned, waiting for the frame timer.
static PICKED: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The label belongs to the granted URL. Read it during selection or
/// restoration so a frame never waits on an external volume metadata call.
static SOURCE_LABEL: Mutex<Option<(PathBuf, String)>> = Mutex::new(None);

pub fn source_name(path: &Path) -> String {
    SOURCE_LABEL
        .lock()
        .ok()
        .and_then(|value| {
            value
                .as_ref()
                .filter(|(folder, _)| folder == path)
                .map(|(_, name)| name.clone())
        })
        .unwrap_or_else(|| crate::folder_name(path))
}

/// Takes the folder the user just picked, if any.
pub fn take_picked() -> Option<PathBuf> {
    PICKED.lock().ok()?.take()
}

/// Whether this platform has a folder picker (the desktop uses
/// `OPENDJ_MUSIC`).
pub const CAN_PICK: bool = cfg!(target_os = "ios");

/// Where the bookmark of the picked folder is kept.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
fn bookmark_file() -> Option<PathBuf> {
    Some(
        opendj_engine::paths::config_base()?
            .join(opendj_engine::paths::app_folder_name())
            .join("tablet-folder.bookmark"),
    )
}

/// An iCloud Drive placeholder's track: `.Song.mp3.icloud` stands for
/// `Song.mp3`, which isn't on the device yet.
pub fn placeholder_for(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let real = name.strip_prefix('.')?.strip_suffix(".icloud")?;
    let real = path.with_file_name(real);
    opendj_engine::scan::is_audio(&real).then_some(real)
}

/// Audio, cloud-only audio, and local playlist/index files. Only enumerate
/// the chosen tree. Never probe a sibling of a selected Contents folder.
pub fn audio_files(dir: &Path) -> (Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>) {
    let mut playlists = Vec::new();
    let mut local_lists = 0;
    let mut analyses = 0;
    let mut files = Vec::new();
    let mut cloud = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            let Ok(kind) = e.file_type() else { continue };
            if let Some(real) = placeholder_for(&path) {
                cloud.push(real.clone());
                files.push(real);
            } else if e.file_name().to_string_lossy().starts_with('.')
                && !e.file_name().eq_ignore_ascii_case(".PIONEER")
            {
                continue;
            } else if kind.is_dir() && depth < 12 {
                stack.push((path, depth + 1));
            } else if kind.is_file() && opendj_engine::scan::is_audio(&path) {
                if opendj_engine::scan::is_cloud_only(&path) {
                    cloud.push(path.clone());
                }
                files.push(path);
            } else if kind.is_file() {
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                let playlist = name.ends_with(".m3u") || name.ends_with(".m3u8");
                let analysis = name.starts_with("anlz") && name.ends_with(".dat");
                let database = matches!(name.as_str(), "export.pdb" | "exportlibrary.db" | "m.db");
                if (database
                    || (playlist && local_lists < 4096)
                    || (analysis && analyses < opendj_engine::scan::MAX_FILES))
                    && !opendj_engine::scan::is_cloud_only(&path)
                {
                    local_lists += usize::from(playlist);
                    analyses += usize::from(analysis);
                    playlists.push(path);
                }
            }
        }
        if files.len() >= opendj_engine::scan::MAX_FILES {
            break;
        }
    }
    files.sort();
    files.dedup();
    playlists.sort();
    (files, cloud, playlists)
}

/// Whether `path` is on the device and can be played.
pub fn is_here(path: &Path) -> bool {
    path.is_file() && !opendj_engine::scan::is_cloud_only(path)
}

#[cfg(any(target_os = "ios", test))]
#[path = "drive.rs"]
mod drive;

#[cfg(target_os = "ios")]
pub use ios::{download, monitor, restore};

#[cfg(target_os = "ios")]
mod ios {
    use super::drive::{Change, Volumes, Watch};
    use std::cell::{Cell, RefCell};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use objc2::rc::Retained;
    use objc2::runtime::{Bool, ProtocolObject};
    use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
    use objc2_foundation::{
        NSArray, NSData, NSFileManager, NSNumber, NSObject, NSObjectProtocol, NSString,
        NSURLBookmarkCreationOptions, NSURLBookmarkResolutionOptions, NSURLLocalizedNameKey,
        NSURLVolumeIsEjectableKey, NSURLVolumeIsInternalKey, NSURLVolumeIsLocalKey,
        NSURLVolumeIsRemovableKey, NSURLVolumeLocalizedNameKey, NSURLVolumeNameKey,
        NSVolumeEnumerationOptions, NSURL,
    };
    use objc2_ui_kit::{
        UIApplication, UIDocumentPickerDelegate, UIDocumentPickerViewController, UIViewController,
        UIWindowScene,
    };
    use objc2_uniform_type_identifiers::UTTypeFolder;

    define_class!(
        // SAFETY: NSObject has no subclassing requirements, and the
        // delegate has no ivars.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "OpenDJFolderPickerDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UIDocumentPickerDelegate for Delegate {
            #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
            fn did_pick(&self, _picker: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
                PICKER.set(None);
                REQUEST.set(Some(Request::Pick(
                    urls.firstObject().and_then(Access::open),
                )));
            }

            #[unsafe(method(documentPickerWasCancelled:))]
            fn cancelled(&self, _picker: &UIDocumentPickerViewController) {
                PICKER.set(None);
            }
        }
    );

    thread_local! {
        /// The picker holds its delegate weakly. UIKit callbacks and the Slint
        /// timer both run on the main thread.
        static DELEGATE: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
        static STARTUP: RefCell<Option<Access>> = const { RefCell::new(None) };
        static REQUEST: RefCell<Option<Request>> = const { RefCell::new(None) };
        static PICKER: RefCell<Option<Retained<UIDocumentPickerViewController>>> = const { RefCell::new(None) };
    }

    /// Also detect an interactive sheet dismissal if UIKit did not send a
    /// cancellation callback. Never leave the drive monitor paused.
    fn picking() -> bool {
        PICKER.with_borrow_mut(|slot| {
            if slot
                .as_ref()
                .is_some_and(|p| p.presentingViewController().is_none())
            {
                *slot = None;
            }
            slot.is_some()
        })
    }

    fn path_of(url: &NSURL) -> Option<PathBuf> {
        url.path().map(|p| PathBuf::from(p.to_string()))
    }

    /// Hold the security scope for the lifetime of this library, balancing
    /// each successful start even on an error or repeated folder selection.
    struct Access {
        url: Retained<NSURL>,
        path: PathBuf,
        scoped: bool,
    }

    impl Drop for Access {
        fn drop(&mut self) {
            if self.scoped {
                // SAFETY: this instance owns one successful start.
                unsafe { self.url.stopAccessingSecurityScopedResource() };
            }
        }
    }

    impl Access {
        fn open(url: Retained<NSURL>) -> Option<Self> {
            let path = path_of(&url)?;
            // SAFETY: URLs come from the picker or its saved bookmark.
            let scoped = unsafe { url.startAccessingSecurityScopedResource() };
            // The app's own Documents may be picked without an external scope.
            if !scoped && !path.starts_with(crate::local_music_folder()) {
                return None;
            }
            Some(Self { url, path, scoped })
        }

        /// File providers may use opaque component names for mount points.
        /// Ask the granted URL itself for its volume label and display name.
        fn remember_label(&self) -> String {
            let text = |key: &NSString| {
                let mut value = None;
                // SAFETY: the requested display keys contain NSStrings.
                unsafe { self.url.getResourceValue_forKey_error(&mut value, key) }.ok()?;
                value?.downcast::<NSString>().ok().map(|s| s.to_string())
            };
            // SAFETY: Foundation constants, immutable and available on iOS.
            let name = unsafe {
                let external = flag(&self.url, NSURLVolumeIsRemovableKey) == Some(true)
                    || flag(&self.url, NSURLVolumeIsEjectableKey) == Some(true)
                    || flag(&self.url, NSURLVolumeIsInternalKey) == Some(false);
                let volume = text(NSURLVolumeLocalizedNameKey).or_else(|| text(NSURLVolumeNameKey));
                super::drive::label(external, volume, text(NSURLLocalizedNameKey))
            }
            .unwrap_or_else(|| crate::folder_name(&self.path));
            if let Ok(mut active) = super::SOURCE_LABEL.lock() {
                *active = Some((self.path.clone(), name.clone()));
            }
            name
        }

        fn readable(&self) -> bool {
            std::fs::read_dir(&self.path).is_ok()
        }

        fn save(&self) -> bool {
            let Some(file) = super::bookmark_file() else {
                return false;
            };
            let Ok(data) = self
                .url
                .bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
                    NSURLBookmarkCreationOptions::MinimalBookmark,
                    None,
                    None,
                )
            else {
                return false;
            };
            let path = NSString::from_str(&file.to_string_lossy());
            std::fs::create_dir_all(file.parent().unwrap_or(Path::new("."))).is_ok()
                && data.writeToFile_atomically(&path, true)
        }

        fn resolve() -> Option<Self> {
            let bytes = std::fs::read(super::bookmark_file()?).ok()?;
            let data = NSData::with_bytes(&bytes);
            let mut stale = Bool::NO;
            // SAFETY: the stale out-parameter lives until the method returns.
            // Background checks never mount media or initiate system UI.
            let url = unsafe {
                NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
                    &data,
                    NSURLBookmarkResolutionOptions::WithoutUI
                        | NSURLBookmarkResolutionOptions::WithoutMounting,
                    None,
                    &mut stale,
                )
            }
            .ok()?;
            let access = Self::open(url)?;
            if !access.readable() {
                return None;
            }
            if stale.as_bool() {
                access.save();
            }
            Some(access)
        }
    }

    pub fn restore() -> Option<PathBuf> {
        let access = Access::resolve()?;
        let path = access.path.clone();
        access.remember_label();
        STARTUP.set(Some(access));
        Some(path)
    }

    fn flag(url: &NSURL, key: &NSString) -> Option<bool> {
        let mut value = None;
        // SAFETY: the given NSURL resource keys return boolean NSNumbers.
        unsafe { url.getResourceValue_forKey_error(&mut value, key) }.ok()?;
        Some(value?.downcast::<NSNumber>().ok()?.boolValue())
    }

    // Foundation documents nil outside macOS. Never rely on enumeration
    // to reconnect an authorized source: the bookmark is checked separately.
    fn volumes() -> Option<Volumes> {
        // SAFETY: public, immutable Foundation keys available since iOS 5.
        let (removable, ejectable, internal, local, label) = unsafe {
            (
                NSURLVolumeIsRemovableKey,
                NSURLVolumeIsEjectableKey,
                NSURLVolumeIsInternalKey,
                NSURLVolumeIsLocalKey,
                NSURLVolumeNameKey,
            )
        };
        let keys = NSArray::from_slice(&[removable, ejectable, internal, local, label]);
        let urls = NSFileManager::defaultManager()
            .mountedVolumeURLsIncludingResourceValuesForKeys_options(
                Some(&keys),
                NSVolumeEnumerationOptions::SkipHiddenVolumes,
            )?;
        let mut visible = Volumes::new();
        for url in urls.iter() {
            if flag(&url, removable) == Some(true)
                || flag(&url, ejectable) == Some(true)
                || (flag(&url, internal) == Some(false) && flag(&url, local) == Some(true))
            {
                if let Some(path) = path_of(&url) {
                    if let Some(name) = path.file_name() {
                        let mut value = None;
                        // SAFETY: the volume name key returns an NSString.
                        let display =
                            unsafe { url.getResourceValue_forKey_error(&mut value, label) }
                                .ok()
                                .and(value)
                                .and_then(|v| v.downcast::<NSString>().ok())
                                .map(|s| s.to_string())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| name.to_string_lossy().into_owned());
                        visible.insert(path, display);
                    }
                }
            }
        }
        Some(visible)
    }

    enum Request {
        Poll,
        Pick(Option<Access>),
        Resume,
    }

    enum Event {
        Notify(i32, String),
        Selected(PathBuf, bool),
    }

    struct Source {
        access: Option<Access>,
        watch: Watch,
        remembered: bool,
        name: String,
    }

    impl Source {
        fn apply(&mut self, request: Request) -> Option<Event> {
            match request {
                Request::Pick(access) => {
                    let Some(valid) = access.filter(Access::readable) else {
                        return Some(Event::Notify(4, String::new()));
                    };
                    let saved = valid.save();
                    self.name = valid.remember_label();
                    self.remembered = saved;
                    self.watch.reset();
                    let path = valid.path.clone();
                    self.access = Some(valid);
                    return Some(Event::Selected(path, saved));
                }
                Request::Resume => {
                    return Some(match self.access.as_ref().filter(|a| a.readable()) {
                        Some(access) => Event::Selected(access.path.clone(), self.remembered),
                        None => Event::Notify(2, self.name.clone()),
                    });
                }
                Request::Poll => {}
            }

            let snapshot = volumes();
            if self.access.is_none() && self.remembered {
                self.access = Access::resolve();
                if let Some(access) = self.access.as_ref() {
                    self.name = access.remember_label();
                }
            }
            let readable = self
                .access
                .as_ref()
                .map(Access::readable)
                .or(self.remembered.then_some(false));
            match self.watch.update(snapshot, readable)? {
                Change::Attached(name) => Some(Event::Notify(1, name)),
                Change::Removed(name) => Some(Event::Notify(5, name)),
                Change::Unavailable => {
                    if self.remembered {
                        // Re-resolve the bookmark on subsequent polls, since
                        // the path may change when the volume is remounted.
                        self.access = None;
                    }
                    Some(Event::Notify(2, self.name.clone()))
                }
                // A restored security scope authorizes a fresh scan. Deliver
                // the resolved URL, since a USB remount can change its path.
                Change::Recovered => self
                    .access
                    .as_ref()
                    .map(|a| Event::Selected(a.path.clone(), self.remembered)),
            }
        }
    }

    /// One background worker with at most one probe in flight. Pauses when
    /// the application is offscreen or Files is open, and exits with the UI.
    pub fn monitor(window: &crate::AppWindow) -> slint::Timer {
        use slint::ComponentHandle;
        let (tx, work) = std::sync::mpsc::channel();
        let (done, rx) = std::sync::mpsc::channel();
        let access = STARTUP.take();
        std::thread::spawn(move || {
            let remembered = super::bookmark_file().is_some_and(|p| p.is_file());
            let watch = if access.is_none() && remembered {
                Watch::awaiting_restore()
            } else {
                Watch::default()
            };
            let mut source = Source {
                name: access
                    .as_ref()
                    .map(|a| super::source_name(&a.path))
                    .unwrap_or_default(),
                access,
                remembered,
                watch,
            };
            while let Ok(request) = work.recv() {
                let result = objc2::rc::autoreleasepool(|_| source.apply(request));
                if done.send(result).is_err() {
                    break;
                }
            }
        });
        let weak = window.as_weak();
        window.on_pick_folder(move || {
            if let Some(w) = weak.upgrade() {
                let ui = w.global::<crate::SourceUi>();
                if ui.get_mode() != 3 && ui.get_mode() != 2 {
                    ui.set_mode(0);
                    let name = super::SOURCE_LABEL
                        .lock()
                        .ok()
                        .and_then(|v| v.as_ref().map(|(_, name)| name.clone()))
                        .unwrap_or_default();
                    ui.set_name(name.into());
                }
                ui.set_shown(!ui.get_shown());
            }
        });
        let ui = window.global::<crate::SourceUi>();
        ui.on_choose(pick);
        ui.on_resume(|| REQUEST.set(Some(Request::Resume)));

        let weak = window.as_weak();
        let busy = Cell::new(false);
        let next = Cell::new(Instant::now());
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(200),
            move || {
                if picking() || !crate::session::on_screen() {
                    return;
                }
                let Some(w) = weak.upgrade() else { return };
                let ui = w.global::<crate::SourceUi>();
                if let Ok(event) = rx.try_recv() {
                    busy.set(false);
                    if let Some(event) = event {
                        match event {
                            Event::Notify(mode, name) => {
                                ui.set_mode(mode);
                                ui.set_name(name.into());
                                ui.set_shown(true);
                            }
                            Event::Selected(path, saved) => {
                                ui.set_mode(if saved { 0 } else { 6 });
                                ui.set_name(super::source_name(&path).into());
                                ui.set_shown(!saved);
                                if let Ok(mut picked) = super::PICKED.lock() {
                                    *picked = Some(path);
                                }
                            }
                        }
                    }
                }
                if !busy.get() {
                    let request = REQUEST
                        .take()
                        .or_else(|| (Instant::now() >= next.get()).then_some(Request::Poll));
                    if let Some(request) = request {
                        next.set(Instant::now() + Duration::from_secs(2));
                        busy.set(tx.send(request).is_ok());
                    }
                }
            },
        );
        timer
    }

    /// The view controller the app's window shows, to present from.
    fn root_view_controller(mtm: MainThreadMarker) -> Option<Retained<UIViewController>> {
        let app = UIApplication::sharedApplication(mtm);
        for scene in app.connectedScenes().iter() {
            let Ok(scene) = scene.downcast::<UIWindowScene>() else {
                continue;
            };
            if let Some(vc) = scene.windows().iter().find_map(|w| w.rootViewController()) {
                return Some(vc);
            }
        }
        None
    }

    /// Opens the system's folder picker.
    fn pick() {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(root) = root_view_controller(mtm) else {
            REQUEST.set(Some(Request::Pick(None)));
            return;
        };
        if picking() || root.presentedViewController().is_some() {
            return;
        }
        // SAFETY: UTTypeFolder is a constant UIKit defines.
        let folder = unsafe { UTTypeFolder };
        let types = NSArray::from_slice(&[folder]);
        let picker =
            UIDocumentPickerViewController::initForOpeningContentTypes(mtm.alloc(), &types);
        // SAFETY: NSObject's init.
        let delegate: Retained<Delegate> = unsafe { msg_send![mtm.alloc::<Delegate>(), init] };
        picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        DELEGATE.with(|d| *d.borrow_mut() = Some(delegate));
        PICKER.set(Some(picker.clone()));
        root.presentViewController_animated_completion(&picker, true, None);
    }

    /// Asks iCloud Drive to bring `path` onto the iPad.
    pub fn download(path: &Path) {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        if let Err(e) =
            NSFileManager::defaultManager().startDownloadingUbiquitousItemAtURL_error(&url)
        {
            eprintln!(
                "iCloud download {}: {}",
                path.display(),
                e.localizedDescription()
            );
        }
    }
}

/// No picker on the desktop.
#[cfg(not(target_os = "ios"))]
pub fn monitor(_window: &crate::AppWindow) -> slint::Timer {
    slint::Timer::default()
}

/// No saved folder on the desktop.
#[cfg(not(target_os = "ios"))]
pub fn restore() -> Option<PathBuf> {
    None
}

/// On the desktop reading a file brings it down.
#[cfg(not(target_os = "ios"))]
pub fn download(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_icloud_placeholders() {
        let p = Path::new("/music/House/.Song One.mp3.icloud");
        assert_eq!(
            placeholder_for(p),
            Some(PathBuf::from("/music/House/Song One.mp3"))
        );
        assert_eq!(placeholder_for(Path::new("/music/.notes.txt.icloud")), None);
        assert_eq!(placeholder_for(Path::new("/music/Song.mp3")), None);
    }

    #[test]
    fn indexes_only_sidecars_and_tracks_in_the_selected_tree() {
        let dir = std::env::temp_dir().join(format!("fr-os-device-{}", std::process::id()));
        let contents = dir.join("Set/Contents");
        let track = contents.join("song.mp3");
        let playlist = contents.join("set.M3U8");
        let export = dir.join("Set/.PIONEER/rekordbox/exportLibrary.db");
        let old = export.with_file_name("export.pdb");
        let analysis = dir.join("Set/.PIONEER/USBANLZ/000/ANLZ0000.DAT");
        let engine = dir.join("Engine Library/Database2/m.db");
        let ignored = contents.join("unrelated.dat");
        for p in [
            &track, &playlist, &export, &old, &analysis, &engine, &ignored,
        ] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(export.parent().unwrap(), contents.join("link")).unwrap();
        let (audio, _, sidecars) = audio_files(&contents);
        assert_eq!(audio, std::slice::from_ref(&track));
        assert_eq!(sidecars, std::slice::from_ref(&playlist));
        let (audio, _, sidecars) = audio_files(&dir);
        assert_eq!(audio, [track]);
        let mut expected = vec![playlist, export, old, analysis, engine];
        expected.sort();
        assert_eq!(sidecars, expected);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn lists_placeholders_as_tracks_in_icloud() {
        let dir = std::env::temp_dir().join(format!("opendj-tablet-folder-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("here.mp3"), b"x").unwrap();
        std::fs::write(dir.join("sub/.away.flac.icloud"), b"x").unwrap();
        std::fs::write(dir.join(".DS_Store"), b"x").unwrap();
        std::fs::write(dir.join("sub/set.M3U8"), b"../here.mp3").unwrap();
        let (files, cloud, playlists) = audio_files(&dir);
        assert_eq!(playlists, vec![dir.join("sub/set.M3U8")]);
        assert_eq!(files, vec![dir.join("here.mp3"), dir.join("sub/away.flac")]);
        assert_eq!(cloud, vec![dir.join("sub/away.flac")]);
        assert!(is_here(&dir.join("here.mp3")));
        assert!(!is_here(&dir.join("sub/away.flac")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

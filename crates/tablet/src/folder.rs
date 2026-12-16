//! Two music sources and a separate Files grant for the FRipper queue.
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

/// Cached metadata only. Keep the two live security scopes on the worker.
#[derive(Clone, Default)]
struct Slot {
    root: Option<PathBuf>,
    name: String,
    #[cfg(target_os = "ios")]
    online: bool,
    #[cfg(target_os = "ios")]
    saved: bool,
}

type Slots = [Slot; 2];
static SLOTS: Mutex<Option<Slots>> = Mutex::new(None);

fn owner(slots: &Slots, path: &Path) -> Option<usize> {
    // Match whole path components, preferring a more specific nested grant.
    if path
        .components()
        .any(|part| part == std::path::Component::ParentDir)
    {
        return None;
    }
    slots
        .iter()
        .enumerate()
        .filter_map(|(i, slot)| {
            let root = slot.root.as_deref()?;
            path.starts_with(root)
                .then(|| (root.components().count(), i))
        })
        .max()
        .map(|(_, i)| i)
}

#[cfg(any(target_os = "ios", test))]
fn destination(slots: &Slots, target: usize, path: &Path) -> usize {
    slots
        .iter()
        .position(|slot| slot.root.as_deref() == Some(path))
        .unwrap_or(target)
}

/// The active library and the slot that should rescan after a remount.
/// An explicit local choice disables automatic switching.
#[cfg(any(target_os = "ios", test))]
fn startup(last: Option<&str>, online: [bool; 2]) -> (Option<usize>, Option<usize>) {
    let preferred = match last {
        Some("local") => return (None, None),
        Some("1") => 1,
        _ => 0,
    };
    let active = [preferred, 1 - preferred].into_iter().find(|&i| online[i]);
    (active, active.or(Some(preferred)))
}

pub fn slot_for(path: &Path) -> Option<usize> {
    owner(SLOTS.lock().ok()?.as_ref()?, path)
}

pub fn source_name(path: &Path) -> String {
    SLOTS
        .lock()
        .ok()
        .and_then(|cache| {
            let slots = cache.as_ref()?;
            Some(slots[owner(slots, path)?].name.clone())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| crate::folder_name(path))
}

/// Takes the folder the user just picked, if any.
pub fn take_picked() -> Option<PathBuf> {
    PICKED.lock().ok()?.take()
}

/// Whether this platform has a folder picker (the desktop uses
/// `OPENDJ_MUSIC`).
pub const CAN_PICK: bool = cfg!(target_os = "ios");

#[cfg(target_os = "ios")]
fn config_file(name: &str) -> Option<PathBuf> {
    Some(
        opendj_engine::paths::config_base()?
            .join(opendj_engine::paths::app_folder_name())
            .join(name),
    )
}

#[cfg(any(target_os = "ios", test))]
#[derive(Clone, Copy)]
enum Grant {
    Library(usize),
    Fripper,
}

#[cfg(any(target_os = "ios", test))]
impl Grant {
    // Slot zero retains the original single-source bookmark across updates.
    fn filename(self) -> &'static str {
        match self {
            Self::Library(0) => "tablet-folder.bookmark",
            Self::Library(_) => "tablet-folder-2.bookmark",
            Self::Fripper => "tablet-fripper.bookmark",
        }
    }

    #[cfg(target_os = "ios")]
    fn file(self) -> Option<PathBuf> {
        config_file(self.filename())
    }
}

// Only the queue worker owns its scope. Forget invalidates a pending restore
// or delayed Files callback even if the provider hasn't responded yet.
#[cfg(any(target_os = "ios", test))]
#[derive(Default)]
struct FripperState {
    path: Option<PathBuf>,
    notice: Option<String>,
    generation: u64,
}

#[cfg(any(target_os = "ios", test))]
impl FripperState {
    fn forget(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.path = None;
        self.notice = None;
    }

    fn finish(&mut self, generation: u64, result: Result<PathBuf, &str>) -> bool {
        if generation != self.generation {
            return false;
        }
        match result {
            Ok(path) => {
                self.path = Some(path);
                self.notice = None;
            }
            Err(message) => self.notice = Some(message.to_string()),
        }
        true
    }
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
pub use ios::{
    download, forget_fripper, fripper_folder, fripper_notice, monitor, pick_fripper, restore,
};

#[cfg(target_os = "ios")]
mod ios {
    use super::drive::{Change, Volumes, Watch};
    use super::{FripperState, Grant, Slot, Slots, SLOTS};
    use std::cell::{Cell, RefCell};
    use std::path::{Path, PathBuf};
    use std::sync::{mpsc, Mutex, OnceLock};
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
            fn did_pick(&self, picker: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
                if !take_picker(picker) {
                    return;
                }
                match PICK_TARGET.get() {
                    Grant::Library(slot) => REQUEST.set(Some(Request::Pick(
                        slot,
                        urls.firstObject().and_then(Access::open),
                    ))),
                    Grant::Fripper => queue_request(QueueRequest::Pick(
                        PICK_GENERATION.get(),
                        urls.firstObject(),
                    )),
                }
            }

            #[unsafe(method(documentPickerWasCancelled:))]
            fn cancelled(&self, picker: &UIDocumentPickerViewController) {
                if take_picker(picker) {
                    picker_cancelled();
                }
            }
        }
    );

    thread_local! {
        /// The picker holds its delegate weakly. UIKit callbacks and the Slint
        /// timer both run on the main thread.
        static DELEGATE: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
        static PICK_TARGET: Cell<Grant> = const { Cell::new(Grant::Library(0)) };
        static PICK_GENERATION: Cell<u64> = const { Cell::new(0) };
        static STARTUP: RefCell<Option<Sources>> = const { RefCell::new(None) };
        static REQUEST: RefCell<Option<Request>> = const { RefCell::new(None) };
        static PICKER: RefCell<Option<Retained<UIDocumentPickerViewController>>> = const { RefCell::new(None) };
    }

    fn take_picker(picker: &UIDocumentPickerViewController) -> bool {
        if PICKER.with_borrow(|p| p.as_deref().is_some_and(|v| std::ptr::eq(v, picker))) {
            PICKER.set(None);
            return true;
        }
        false
    }

    fn picker_cancelled() {
        if matches!(PICK_TARGET.get(), Grant::Fripper) {
            queue_error(PICK_GENERATION.get(), "FRipper folder selection cancelled.");
        }
    }

    /// Detect interactive dismissal too. Do not hold a RefCell borrow across UIKit.
    fn picking() -> bool {
        let Some(picker) = PICKER.with_borrow(Clone::clone) else {
            return false;
        };
        if picker.presentingViewController().is_some() {
            return true;
        }
        if take_picker(&picker) {
            picker_cancelled();
        }
        false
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
            unsafe {
                let external = flag(&self.url, NSURLVolumeIsRemovableKey) == Some(true)
                    || flag(&self.url, NSURLVolumeIsEjectableKey) == Some(true)
                    || flag(&self.url, NSURLVolumeIsInternalKey) == Some(false);
                let volume = text(NSURLVolumeLocalizedNameKey).or_else(|| text(NSURLVolumeNameKey));
                super::drive::label(external, volume, text(NSURLLocalizedNameKey))
            }
            .unwrap_or_else(|| crate::folder_name(&self.path))
        }

        fn readable(&self) -> bool {
            std::fs::read_dir(&self.path).is_ok()
        }

        fn save(&self, grant: Grant) -> bool {
            let Some(file) = grant.file() else {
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

        fn resolve(grant: Grant) -> Option<Self> {
            let bytes = std::fs::read(grant.file()?).ok()?;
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
                access.save(grant);
            }
            Some(access)
        }
    }

    enum QueueRequest {
        Pick(u64, Option<Retained<NSURL>>),
        Forget,
    }

    fn queue_state() -> std::sync::MutexGuard<'static, FripperState> {
        static STATE: OnceLock<Mutex<FripperState>> = OnceLock::new();
        STATE
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn queue_error(generation: u64, message: &str) {
        queue_state().finish(generation, Err(message));
    }

    // One serial worker so provider delays cannot block playback, USB monitoring
    // or the UI. Never hold the state lock across a provider or filesystem call.
    fn queue_worker() -> &'static mpsc::Sender<QueueRequest> {
        static WORKER: OnceLock<mpsc::Sender<QueueRequest>> = OnceLock::new();
        WORKER.get_or_init(|| {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let mut current = objc2::rc::autoreleasepool(|_| {
                    let generation = queue_state().generation;
                    if generation != 0 || !Grant::Fripper.file()?.is_file() {
                        return None;
                    }
                    let Some(access) = Access::resolve(Grant::Fripper) else {
                        queue_error(0, "Reconnect FRipper in Files and choose the folder again.");
                        return None;
                    };
                    let accepted = queue_state().finish(0, Ok(access.path.clone()));
                    accepted.then_some(access)
                });
                while let Ok(request) = rx.recv() {
                    objc2::rc::autoreleasepool(|_| match request {
                        QueueRequest::Forget => {
                            current = None;
                            if let Some(file) = Grant::Fripper.file() {
                                if let Err(e) = std::fs::remove_file(file) {
                                    if e.kind() != std::io::ErrorKind::NotFound {
                                        queue_state().notice = Some(
                                            "Could not forget the saved FRipper folder.".into(),
                                        );
                                    }
                                }
                            }
                        }
                        QueueRequest::Pick(generation, url) => {
                            if queue_state().generation != generation {
                                return;
                            }
                            let Some(access) = url.and_then(Access::open).filter(Access::readable)
                            else {
                                queue_error(
                                    generation,
                                    "Cannot open the FRipper folder. Check access in Files.",
                                );
                                return;
                            };
                            // Only replace an existing selection after the new
                            // grant has been persisted successfully.
                            if !access.save(Grant::Fripper) {
                                queue_error(
                                    generation,
                                    "Cannot save access to this FRipper folder.",
                                );
                                return;
                            }
                            let accepted =
                                queue_state().finish(generation, Ok(access.path.clone()));
                            if accepted {
                                current = Some(access);
                            }
                        }
                    });
                }
            });
            tx
        })
    }

    fn queue_request(request: QueueRequest) {
        if queue_worker().send(request).is_err() {
            queue_state().notice = Some("FRipper folder access stopped. Restart FR-OS.".into());
        }
    }

    /// First read starts a single background restore. Subsequent reads only
    /// copy the cached path, including when a network provider is offline.
    pub fn fripper_folder() -> Option<PathBuf> {
        queue_worker();
        queue_state().path.clone()
    }

    pub fn fripper_notice() -> Option<String> {
        queue_state().notice.take()
    }

    pub fn forget_fripper() {
        queue_state().forget();
        queue_request(QueueRequest::Forget);
    }

    pub fn pick_fripper() {
        queue_worker();
        let generation = queue_state().generation;
        if !present(Grant::Fripper, generation) {
            queue_error(
                generation,
                "Close other sheets before choosing a FRipper folder.",
            );
        }
    }

    pub fn restore() -> Option<PathBuf> {
        let sources = Sources::open();
        let path = sources.active.and_then(|i| sources.slots[i].root.clone());
        if let Ok(mut cache) = SLOTS.lock() {
            *cache = Some(sources.slots.clone());
        }
        STARTUP.set(Some(sources));
        path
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
        Pick(usize, Option<Access>),
        Select(usize),
        Local,
        Resume,
    }

    enum Event {
        Notify(i32, String),
        Selected(PathBuf, bool),
        Choose(usize),
    }

    // Only one thread accesses the grants. Selecting the other library
    // never closes the previous scope: decks may still be playing from it.
    #[derive(Default)]
    struct Sources {
        access: [Option<Access>; 2],
        watches: [Watch; 2],
        devices: Watch,
        slots: Slots,
        active: Option<usize>,
        wanted: Option<usize>,
    }

    fn label_file(i: usize) -> Option<PathBuf> {
        Some(Grant::Library(i).file()?.with_extension("name"))
    }

    fn preference() -> Option<PathBuf> {
        super::config_file("tablet-source-slot")
    }

    impl Sources {
        fn open() -> Self {
            let mut state = Self::default();
            let last = preference().and_then(|p| std::fs::read_to_string(p).ok());
            for i in 0..2 {
                if Grant::Library(i).file().is_some_and(|p| p.is_file()) {
                    state.slots[i].saved = true;
                    state.slots[i].name = label_file(i)
                        .and_then(|p| std::fs::read_to_string(p).ok())
                        .unwrap_or_default();
                    if !state.resolve(i) {
                        state.watches[i] = Watch::awaiting_restore();
                    }
                }
            }
            (state.active, state.wanted) = super::startup(
                last.as_deref(),
                [state.slots[0].online, state.slots[1].online],
            );
            state
        }

        fn install(&mut self, i: usize, access: Access, saved: bool) {
            let name = access.remember_label();
            if saved && name != self.slots[i].name {
                if let Some(path) = label_file(i) {
                    let _ = std::fs::write(path, &name);
                }
            }
            self.slots[i] = Slot {
                root: Some(access.path.clone()),
                name,
                online: true,
                saved,
            };
            self.access[i] = Some(access);
        }

        fn resolve(&mut self, i: usize) -> bool {
            let Some(access) = Access::resolve(Grant::Library(i)) else {
                return false;
            };
            if self.slots[1 - i].root.as_deref() == Some(&access.path) {
                return false;
            }
            self.install(i, access, true);
            true
        }

        fn selected(&mut self, index: Option<usize>) -> Event {
            self.active = index;
            self.wanted = index;
            if let Some(path) = preference() {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(
                    path,
                    match index {
                        Some(0) => "0",
                        Some(_) => "1",
                        None => "local",
                    },
                );
            }
            if let Some(i) = index {
                let slot = &self.slots[i];
                Event::Selected(
                    slot.root.clone().expect("selected a readable slot"),
                    slot.saved,
                )
            } else {
                Event::Selected(crate::local_music_folder(), true)
            }
        }

        fn select(&mut self, i: usize) -> Event {
            if self.access[i].is_none() && !self.slots[i].saved {
                return Event::Choose(i);
            }
            if !self.access[i].as_ref().is_some_and(Access::readable)
                && !(self.slots[i].saved && self.resolve(i))
            {
                self.slots[i].online = false;
                self.watches[i] = Watch::awaiting_restore();
                return Event::Notify(2, self.slots[i].name.clone());
            }
            self.slots[i].online = true;
            self.watches[i].reset();
            self.selected(Some(i))
        }

        fn apply(&mut self, request: Request) -> Option<Event> {
            match request {
                Request::Pick(target, access) => {
                    let Some(valid) = access.filter(Access::readable) else {
                        return Some(Event::Notify(4, String::new()));
                    };
                    // Picking an existing root again refreshes that slot,
                    // preserving the other bookmark and its active grant.
                    if valid.path == crate::local_music_folder() {
                        return Some(self.selected(None));
                    }
                    let i = super::destination(&self.slots, target, &valid.path);
                    // Temporary access leaves the previous saved grant intact.
                    let saved = valid.save(Grant::Library(i));
                    self.install(i, valid, saved);
                    self.watches[i].reset();
                    return Some(self.selected(Some(i)));
                }
                Request::Select(i) => return Some(self.select(i)),
                Request::Local => return Some(self.selected(None)),
                Request::Resume => {
                    return Some(match self.active.or(self.wanted) {
                        Some(i) => self.select(i),
                        None => self.selected(None),
                    })
                }
                Request::Poll => {}
            }

            let device = self.devices.update(volumes(), None);
            let mut event = None;
            let mut changed = false;
            for i in 0..2 {
                if self.access[i].is_none() && self.slots[i].saved {
                    self.resolve(i);
                }
                let readable = self.access[i]
                    .as_ref()
                    .map(Access::readable)
                    .or(self.slots[i].saved.then_some(false));
                match self.watches[i].update(None, readable) {
                    Some(Change::Unavailable) => {
                        self.slots[i].online = false;
                        if self.slots[i].saved {
                            self.access[i] = None;
                        }
                        if self.wanted == Some(i) {
                            event = Some(Event::Notify(2, self.slots[i].name.clone()));
                        }
                        changed = true;
                    }
                    Some(Change::Recovered) => {
                        self.slots[i].online = true;
                        if self.wanted == Some(i) {
                            event = Some(self.selected(Some(i)));
                        }
                        changed = true;
                    }
                    _ => (),
                }
            }
            if changed {
                return event;
            }
            match device {
                Some(Change::Attached(name)) if !self.slots.iter().any(|s| s.name == name) => {
                    Some(Event::Notify(1, name))
                }
                Some(Change::Removed(name)) if !self.slots.iter().any(|s| s.name == name) => {
                    Some(Event::Notify(5, name))
                }
                _ => None,
            }
        }
    }

    fn publish(ui: &crate::SourceUi<'_>, active: Option<usize>, slots: Slots) {
        // Keep cached counts for unchanged grants and transient ejects.
        // Release the mutex before Slint can call back into slot_for.
        let previous = SLOTS
            .lock()
            .ok()
            .and_then(|mut cache| cache.replace(slots.clone()));
        if let Some(old) = previous {
            let changed = |i: usize| old[i].name != slots[i].name || old[i].root != slots[i].root;
            if changed(0) {
                ui.set_usb1_tracks(-1);
                ui.set_usb1_playlists(-1);
            }
            if changed(1) {
                ui.set_usb2_tracks(-1);
                ui.set_usb2_playlists(-1);
            }
        }
        ui.set_active_slot(active.map_or(-1, |i| i as i32));
        ui.set_usb1_name(slots[0].name.clone().into());
        ui.set_usb2_name(slots[1].name.clone().into());
        ui.set_usb1_online(slots[0].online);
        ui.set_usb2_online(slots[1].online);
    }

    /// Probe both slots on a single worker, with at most one probe in flight.
    pub fn monitor(window: &crate::AppWindow) -> slint::Timer {
        use slint::ComponentHandle;
        let (tx, work) = std::sync::mpsc::channel();
        let (done, rx) = std::sync::mpsc::channel();
        let mut sources = STARTUP.take().unwrap_or_default();
        let ui = window.global::<crate::SourceUi>();
        publish(&ui, sources.active, sources.slots.clone());
        std::thread::spawn(move || {
            while let Ok(request) = work.recv() {
                let event = objc2::rc::autoreleasepool(|_| sources.apply(request));
                if done
                    .send((sources.active, sources.slots.clone(), event))
                    .is_err()
                {
                    break;
                }
            }
        });
        let weak = window.as_weak();
        window.on_pick_folder(move || {
            if let Some(w) = weak.upgrade() {
                let ui = w.global::<crate::SourceUi>();
                if !ui.get_shown() {
                    ui.set_mode(0);
                    ui.set_highlight(ui.get_active_slot());
                    ui.set_name(match ui.get_active_slot() {
                        0 => ui.get_usb1_name(),
                        1 => ui.get_usb2_name(),
                        _ => "On My iPad".into(),
                    });
                }
                ui.set_shown(!ui.get_shown());
            }
        });
        ui.on_choose_slot(|i| {
            if (0..2).contains(&i) {
                pick(i as usize);
            }
        });
        ui.on_select_slot(|i| match i {
            0 | 1 => REQUEST.set(Some(Request::Select(i as usize))),
            -1 => REQUEST.set(Some(Request::Local)),
            _ => (),
        });
        let weak = window.as_weak();
        ui.on_choose(move || {
            if let Some(w) = weak.upgrade() {
                let ui = w.global::<crate::SourceUi>();
                let i = if ui.get_mode() == 1 && ui.get_usb1_online() && !ui.get_usb2_online() {
                    1
                } else {
                    ui.get_active_slot().clamp(0, 1) as usize
                };
                pick(i);
            }
        });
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
                if let Ok((active, slots, event)) = rx.try_recv() {
                    busy.set(false);
                    publish(&ui, active, slots);
                    match event {
                        Some(Event::Notify(mode, name)) => {
                            ui.set_mode(mode);
                            ui.set_name(name.into());
                            ui.set_shown(true);
                        }
                        Some(Event::Selected(path, saved)) => {
                            ui.set_mode(if saved { 0 } else { 6 });
                            ui.set_name(super::source_name(&path).into());
                            ui.set_shown(!saved);
                            if let Ok(mut picked) = super::PICKED.lock() {
                                *picked = Some(path);
                            }
                        }
                        Some(Event::Choose(i)) => pick(i),
                        None => (),
                    }
                }
                if !busy.get() && !picking() {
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
    fn pick(slot: usize) {
        present(Grant::Library(slot), 0);
    }

    fn present(target: Grant, generation: u64) -> bool {
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        let Some(root) = root_view_controller(mtm) else {
            if let Grant::Library(slot) = target {
                REQUEST.set(Some(Request::Pick(slot, None)));
            }
            return false;
        };
        if picking() || root.presentedViewController().is_some() {
            return false;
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
        PICK_TARGET.set(target);
        PICK_GENERATION.set(generation);
        PICKER.set(Some(picker.clone()));
        root.presentViewController_animated_completion(&picker, true, None);
        true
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

#[cfg(not(target_os = "ios"))]
pub fn pick_fripper() {}

#[cfg(not(target_os = "ios"))]
pub fn forget_fripper() {}

#[cfg(not(target_os = "ios"))]
pub fn fripper_folder() -> Option<PathBuf> {
    None
}

#[cfg(not(target_os = "ios"))]
pub fn fripper_notice() -> Option<String> {
    None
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
    fn fripper_has_its_own_bookmark_even_with_a_shared_root() {
        assert_eq!(Grant::Library(0).filename(), "tablet-folder.bookmark");
        assert_eq!(Grant::Library(1).filename(), "tablet-folder-2.bookmark");
        for slot in 0..2 {
            assert_ne!(Grant::Library(slot).filename(), Grant::Fripper.filename());
        }
        let root = PathBuf::from("/shared");
        let slots = [
            Slot {
                root: Some(root.clone()),
                ..Default::default()
            },
            Slot::default(),
        ];
        let mut queue = FripperState::default();
        assert!(queue.finish(0, Ok(root.clone())));
        assert!(queue.finish(0, Err("cancelled")));
        assert_eq!(queue.notice.take().as_deref(), Some("cancelled"));
        assert_eq!(queue.path.as_ref(), Some(&root));
        queue.forget();
        assert!(!queue.finish(0, Ok(root.clone())));
        assert!(!queue.finish(0, Err("late error")));
        assert!(queue.path.is_none() && queue.notice.is_none());
        assert_eq!(owner(&slots, &root), Some(0));
        assert!(queue.finish(1, Ok("/new".into())));
        assert_eq!(queue.path.as_deref(), Some(Path::new("/new")));
    }

    #[test]
    fn dual_slot_lookup_uses_the_grant_not_the_display_name() {
        let slots = ["A", "AB"].map(|root| Slot {
            root: Some(PathBuf::from("/usb").join(root)),
            name: "UNTITLED".into(),
            ..Default::default()
        });
        assert_eq!(owner(&slots, Path::new("/usb/A")), Some(0));
        assert_eq!(
            owner(&slots, Path::new("/usb/AB/Contents/DJ/track.wav")),
            Some(1)
        );
        assert_eq!(owner(&slots, Path::new("/usb/ABC")), None);
        assert_eq!(owner(&slots, Path::new("/usb/A/../AB")), None);
        assert_eq!(destination(&slots, 1, Path::new("/usb/A")), 0);
        assert_eq!(destination(&slots, 1, Path::new("/usb/A/Contents")), 1);
        let mut nested = slots;
        nested[1].root = Some("/usb/A/Contents".into());
        assert_eq!(
            owner(&nested, Path::new("/usb/A/Contents/track.wav")),
            Some(1)
        );
        assert_eq!(owner(&nested, Path::new("/usb/A/track.wav")), Some(0));
    }

    #[test]
    fn restore_prefers_the_last_slot_and_never_steals_another_library() {
        assert_eq!(startup(None, [true, true]), (Some(0), Some(0)));
        assert_eq!(startup(Some("1"), [true, true]), (Some(1), Some(1)));
        assert_eq!(startup(Some("local"), [true, true]), (None, None));
        assert_eq!(startup(Some("1"), [false, false]), (None, Some(1)));
        assert_eq!(startup(Some("0"), [false, true]), (Some(1), Some(1)));
    }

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

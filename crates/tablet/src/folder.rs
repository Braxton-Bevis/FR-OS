//! Two independent Files grants, one active library and its iCloud tracks.
//!
//! An iPadOS app sees only its own Documents folder, unless the user picks
//! another with the system's folder picker. The pick grants access to the
//! folder and everything in it, and a bookmark of it keeps that access
//! across launches. A folder in iCloud Drive holds tracks that may not be
//! on the iPad yet: they are listed by name and downloaded in the
//! background.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Foreground choices open Browse. An automatic rescan must leave the
/// performance screen alone.
pub struct Picked {
    pub path: PathBuf,
    pub automatic: bool,
}
static PICKED: Mutex<Option<Picked>> = Mutex::new(None);

/// Cached metadata only. Keep the two live security scopes on the worker.
#[derive(Clone, Default)]
struct Slot {
    root: Option<PathBuf>,
    name: String,
    online: bool,
    generation: u64,
    #[cfg(any(target_os = "ios", test))]
    saved: bool,
}

type Slots = [Slot; 2];
static SLOTS: Mutex<Option<Slots>> = Mutex::new(None);

fn owner(slots: &Slots, path: &Path) -> Option<usize> {
    // Match whole components. A stale path must never mask a live grant
    // on a reused mount. Within live grants prefer the most specific one.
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
                .then(|| (slot.online, root.components().count(), i))
        })
        .max()
        .map(|(_, _, i)| i)
}

#[cfg(any(target_os = "ios", test))]
fn destination(slots: &Slots, target: usize, path: &Path) -> usize {
    slots
        .iter()
        .position(|slot| slot.online && slot.root.as_deref() == Some(path))
        .unwrap_or(target)
}

/// Only offer an unassigned slot on an unsolicited connection notice.
/// An offline bookmark still belongs to the user who assigned it.
#[cfg(any(target_os = "ios", test))]
fn free_slot(slots: &Slots) -> Option<usize> {
    slots
        .iter()
        .position(|s| !s.online && !s.saved && s.root.is_none())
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

/// A mount point can be reused for another disk. Never reuse scans or
/// cached browser rows from an earlier grant on the same path.
pub fn generation(slot: usize) -> u64 {
    SLOTS
        .lock()
        .ok()
        .and_then(|slots| Some(slots.as_ref()?.get(slot)?.generation))
        .unwrap_or(0)
}

/// Only roots currently granted by the system picker. Rechecked before publication.
pub fn granted(slot: usize) -> Option<PathBuf> {
    let guard = SLOTS.lock().ok()?;
    let item = guard.as_ref()?.get(slot)?;
    #[cfg(target_os = "ios")]
    if !item.online {
        return None;
    }
    item.root.clone()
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
pub fn take_picked() -> Option<Picked> {
    PICKED.lock().ok()?.take()
}

/// Whether this platform has a folder picker (the desktop uses
/// `OPENDJ_MUSIC`).
pub const CAN_PICK: bool = cfg!(target_os = "ios");

/// Slot zero keeps the original single-source bookmark across updates.
#[cfg(target_os = "ios")]
fn config_file(name: &str) -> Option<PathBuf> {
    Some(
        opendj_engine::paths::config_base()?
            .join(opendj_engine::paths::app_folder_name())
            .join(name),
    )
}

#[cfg(target_os = "ios")]
fn bookmark_file(slot: usize) -> Option<PathBuf> {
    config_file(if slot == 0 {
        "tablet-folder.bookmark"
    } else {
        "tablet-folder-2.bookmark"
    })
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
                if depth == 0
                    && e.file_name() == "DJ USB Exports"
                    && dir == crate::local_music_folder()
                {
                    continue;
                }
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
                let database = (name == "library.json"
                    && d.file_name()
                        .is_some_and(|n| n.eq_ignore_ascii_case("FR-OS")))
                    || matches!(name.as_str(), "export.pdb" | "exportlibrary.db" | "m.db");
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
pub use ios::{download, monitor};

#[cfg(target_os = "ios")]
mod ios {
    use super::drive::{Change, Volumes, Watch};
    use super::{Slot, Slots, SLOTS};
    use std::cell::{Cell, RefCell};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, Bool, ProtocolObject};
    use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
    use objc2_foundation::{
        NSArray, NSData, NSFileManager, NSNumber, NSObject, NSObjectProtocol, NSString,
        NSURLBookmarkCreationOptions, NSURLBookmarkResolutionOptions, NSURLLocalizedNameKey,
        NSURLVolumeIsEjectableKey, NSURLVolumeIsInternalKey, NSURLVolumeIsRemovableKey,
        NSURLVolumeLocalizedNameKey, NSURLVolumeNameKey, NSURLVolumeUUIDStringKey, NSURL,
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
                    PICK_SLOT.get(),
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
        static PICK_SLOT: Cell<usize> = const { Cell::new(0) };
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
        identity: Option<(u64, u64)>,
        volume: Option<String>,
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
            Some(Self {
                url,
                path,
                scoped,
                identity: None,
                volume: None,
            })
        }

        fn directory_id(&self) -> Option<(u64, u64)> {
            use std::os::unix::fs::MetadataExt;
            let metadata = std::fs::metadata(&self.path).ok()?;
            metadata.is_dir().then(|| (metadata.dev(), metadata.ino()))
        }

        fn volume_id(&self) -> Option<String> {
            // A retained URL caches resource values across an unplug. Read
            // through a fresh URL while the original scope is still held.
            let url = NSURL::fileURLWithPath(&NSString::from_str(&self.path.to_string_lossy()));
            let mut value = None;
            // SAFETY: Foundation documents a nullable NSString for this key.
            unsafe { url.getResourceValue_forKey_error(&mut value, NSURLVolumeUUIDStringKey) }
                .ok()?;
            value?
                .downcast::<NSString>()
                .ok()
                .map(|s| s.to_string())
                .filter(|id| !id.is_empty())
        }

        /// Always run file-provider probes on the source worker after a pick.
        fn checked(mut self, expected: Option<&str>) -> Option<Self> {
            self.identity = Some(self.directory_id()?);
            self.volume = self.volume_id();
            if !super::drive::matches_volume(expected, self.volume.as_deref()) {
                return None;
            }
            std::fs::read_dir(&self.path).ok()?;
            Some(self)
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
            self.identity.is_some()
                && self.identity == self.directory_id()
                && (self.volume.is_none() || self.volume == self.volume_id())
                && std::fs::read_dir(&self.path).is_ok()
        }

        fn save(&self, slot: usize) -> bool {
            let Some(file) = super::bookmark_file(slot) else {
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
            let bytes = super::drive::bookmark(&data.to_vec(), self.volume.as_deref());
            let path = NSString::from_str(&file.to_string_lossy());
            std::fs::create_dir_all(file.parent().unwrap_or(Path::new("."))).is_ok()
                && NSData::with_bytes(&bytes).writeToFile_atomically(&path, true)
        }

        fn resolve(slot: usize) -> Option<(Self, bool)> {
            let bytes = std::fs::read(super::bookmark_file(slot)?).ok()?;
            let (expected, payload) = super::drive::unpack(&bytes)?;
            let data = NSData::with_bytes(payload);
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
            let access = Self::open(url)?.checked(expected)?;
            let refresh = stale.as_bool() || (expected.is_none() && access.volume.is_some());
            Some((access, refresh))
        }
    }

    fn flag(url: &NSURL, key: &NSString) -> Option<bool> {
        let mut value = None;
        // SAFETY: the given NSURL resource keys return boolean NSNumbers.
        unsafe { url.getResourceValue_forKey_error(&mut value, key) }.ok()?;
        Some(value?.downcast::<NSNumber>().ok()?.boolValue())
    }

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {}

    /// The Files API does not enumerate mounts on iOS. On supported iOS 17+
    /// hardware AVFoundation can report connected-device display metadata.
    /// No capture permissions are requested and no paths come from this API.
    fn volumes() -> Option<Volumes> {
        let class = AnyClass::get(c"AVExternalStorageDeviceDiscoverySession")?;
        // SAFETY: the class and these two class methods shipped together
        // in iOS 17. sharedSession is nullable on unsupported hardware.
        let supported: bool = unsafe { msg_send![class, isSupported] };
        if !supported {
            return None;
        }
        // SAFETY: sharedSession returns an AVExternalStorageDeviceDiscoverySession.
        let session: Option<Retained<NSObject>> = unsafe { msg_send![class, sharedSession] };
        let session = session?;
        // SAFETY: the public property is NSArray<AVExternalStorageDevice *>.
        let devices: Retained<NSArray<NSObject>> =
            unsafe { msg_send![&*session, externalStorageDevices] };
        let mut visible = Volumes::new();
        for (index, device) in devices.iter().enumerate() {
            // SAFETY: each device is an AVExternalStorageDevice. Its name
            // and identifier may be nil while connection details load.
            let (connected, name, uuid): (
                bool,
                Option<Retained<NSString>>,
                Option<Retained<NSObject>>,
            ) = unsafe {
                (
                    msg_send![&*device, isConnected],
                    msg_send![&*device, displayName],
                    msg_send![&*device, uuid],
                )
            };
            if !connected {
                continue;
            }
            let name = name
                .map(|s| s.to_string())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "External drive".into());
            let id = if let Some(uuid) = uuid {
                // SAFETY: the uuid property is an NSUUID with a non-null UUIDString.
                let text: Retained<NSString> = unsafe { msg_send![&*uuid, UUIDString] };
                text.to_string()
            } else {
                // Preserve the count while metadata is loading. This key
                // never leaves the snapshot comparison or selects a slot.
                format!("pending-{index}")
            };
            visible.insert(id, name);
        }
        Some(visible)
    }

    enum Request {
        Poll,
        Pick(usize, Option<Access>),
        Select(usize),
        Local,
    }

    enum Event {
        Notify(i32, String, Option<usize>),
        Selected(super::Picked, bool),
        Choose(usize),
    }

    // Only one thread accesses the grants. Selecting the other library
    // never closes the previous scope: decks may still be playing from it.
    #[derive(Default)]
    struct Sources {
        access: [Option<Access>; 2],
        watches: [Watch; 2],
        devices: Watch,
        observed_devices: bool,
        slots: Slots,
        active: Option<usize>,
        wanted: Option<usize>,
    }

    fn label_file(i: usize) -> Option<PathBuf> {
        Some(super::bookmark_file(i)?.with_extension("name"))
    }

    fn preference() -> Option<PathBuf> {
        super::config_file("tablet-source-slot")
    }

    impl Sources {
        fn open() -> Self {
            let mut state = Self::default();
            let last = preference().and_then(|p| std::fs::read_to_string(p).ok());
            for i in 0..2 {
                if super::bookmark_file(i).is_some_and(|p| p.is_file()) {
                    state.slots[i].saved = true;
                    state.slots[i].name = label_file(i)
                        .and_then(|p| std::fs::read_to_string(p).ok())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "Remembered folder".into());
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
                generation: self.slots[i].generation.wrapping_add(1),
            };
            self.access[i] = Some(access);
        }

        fn resolve(&mut self, i: usize) -> bool {
            let Some((access, refresh)) = Access::resolve(i) else {
                return false;
            };
            if super::destination(&self.slots, i, &access.path) != i {
                return false;
            }
            if refresh {
                access.save(i);
            }
            self.install(i, access, true);
            true
        }

        fn selected(&mut self, index: Option<usize>, automatic: bool) -> Event {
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
                    super::Picked {
                        path: slot.root.clone().expect("selected a readable slot"),
                        automatic,
                    },
                    slot.saved,
                )
            } else {
                Event::Selected(
                    super::Picked {
                        path: crate::local_music_folder(),
                        automatic,
                    },
                    true,
                )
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
                if self.slots[i].saved {
                    self.access[i] = None;
                }
                self.watches[i] = Watch::awaiting_restore();
                return Event::Notify(2, self.slots[i].name.clone(), Some(i));
            }
            self.slots[i].online = true;
            self.watches[i].reset();
            self.selected(Some(i), false)
        }

        fn apply(&mut self, request: Request) -> Option<Event> {
            match request {
                Request::Pick(target, access) => {
                    let Some(valid) = access.and_then(|a| a.checked(None)) else {
                        return Some(Event::Notify(4, String::new(), Some(target)));
                    };
                    // Picking an existing root again refreshes that slot,
                    // preserving the other bookmark and its active grant.
                    if valid.path == crate::local_music_folder() {
                        return Some(self.selected(None, false));
                    }
                    let other = 1 - target;
                    if self.slots[other].root.as_deref() == Some(&valid.path)
                        && !self.access[other].as_ref().is_some_and(Access::readable)
                    {
                        self.slots[other].online = false;
                        self.watches[other] = Watch::awaiting_restore();
                        if self.slots[other].saved {
                            self.access[other] = None;
                        }
                    }
                    let i = super::destination(&self.slots, target, &valid.path);
                    // Temporary access leaves the previous saved grant intact.
                    let saved = valid.save(i);
                    self.install(i, valid, saved);
                    self.watches[i].reset();
                    return Some(self.selected(Some(i), false));
                }
                Request::Select(i) => return Some(self.select(i)),
                Request::Local => return Some(self.selected(None, false)),
                Request::Poll => {}
            }

            let snapshot = volumes();
            let initial = !self.observed_devices;
            self.observed_devices |= snapshot.is_some();
            let device = self.devices.update(snapshot, None);
            let mut event = None;
            let mut changed = false;
            for i in 0..2 {
                let readable = if let Some(access) = self.access[i].as_ref() {
                    Some(access.readable())
                } else if self.slots[i].saved {
                    // resolve already checked both identity and readability.
                    Some(self.resolve(i))
                } else {
                    None
                };
                match self.watches[i].update(None, readable) {
                    Some(Change::Unavailable) => {
                        self.slots[i].online = false;
                        if self.slots[i].saved {
                            self.access[i] = None;
                        }
                        if self.wanted == Some(i) {
                            event = Some(Event::Notify(2, self.slots[i].name.clone(), Some(i)));
                        }
                        changed = true;
                    }
                    Some(Change::Recovered) => {
                        self.slots[i].online = true;
                        if self.wanted == Some(i) {
                            event = Some(self.selected(Some(i), true));
                        } else if event.is_none() {
                            event = Some(Event::Notify(3, self.slots[i].name.clone(), Some(i)));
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
                Some(Change::Attached(name))
                    if !initial || !self.slots.iter().any(|s| s.online) =>
                {
                    Some(Event::Notify(1, name, super::free_slot(&self.slots)))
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
            let changed = |i: usize| old[i].generation != slots[i].generation;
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
        ui.set_free_slot(super::free_slot(&slots).map_or(-1, |i| i as i32));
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
        let ui = window.global::<crate::SourceUi>();
        publish(&ui, None, Slots::default());
        std::thread::spawn(move || {
            // Resolving bookmarks and checking folder access can require
            // a file provider round trip. Keep it off the main thread.
            let mut sources = objc2::rc::autoreleasepool(|_| {
                if std::env::var_os("OPENDJ_MUSIC").is_some_and(|p| !p.is_empty()) {
                    Sources::default()
                } else {
                    Sources::open()
                }
            });
            let initial = sources.active.and_then(|i| {
                let slot = &sources.slots[i];
                Some(Event::Selected(
                    super::Picked {
                        path: slot.root.clone()?,
                        automatic: true,
                    },
                    slot.saved,
                ))
            });
            if done
                .send((
                    sources.active,
                    sources.slots.clone(),
                    initial,
                    true,
                    String::new(),
                ))
                .is_err()
            {
                return;
            }
            while let Ok(request) = work.recv() {
                let poll = matches!(request, Request::Poll);
                let event = objc2::rc::autoreleasepool(|_| sources.apply(request));
                if done
                    .send((
                        sources.active,
                        sources.slots.clone(),
                        event,
                        poll,
                        sources.devices.detected(),
                    ))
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
                if !ui.get_shown() || ui.get_mode() != 0 {
                    ui.set_shown(true);
                    ui.set_mode(0);
                    ui.set_highlight(if ui.get_active_slot() < 0 {
                        ui.get_free_slot()
                    } else {
                        ui.get_active_slot()
                    });
                    ui.set_name(match ui.get_active_slot() {
                        0 => ui.get_usb1_name(),
                        1 => ui.get_usb2_name(),
                        _ => "On this device".into(),
                    });
                } else {
                    ui.set_shown(false);
                }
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
        let busy = Cell::new(true);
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
                if let Ok((active, slots, event, poll, detected)) = rx.try_recv() {
                    busy.set(false);
                    publish(&ui, active, slots);
                    ui.set_detected(detected.into());
                    let manual = ui.get_shown() && ui.get_mode() == 0;
                    match event {
                        Some(Event::Notify(_, _, _))
                            if poll && (manual || REQUEST.with_borrow(Option::is_some)) =>
                        {
                            ()
                        }
                        Some(Event::Notify(mode, name, slot)) => {
                            ui.set_mode(mode);
                            ui.set_highlight(slot.map_or(-1, |i| i as i32));
                            ui.set_name(name.into());
                            ui.set_shown(true);
                        }
                        Some(Event::Selected(selection, saved)) => {
                            if !selection.automatic || (!manual && ui.get_mode() == 2) {
                                ui.set_mode(if saved { 0 } else { 6 });
                                ui.set_highlight(ui.get_active_slot());
                                ui.set_name(super::source_name(&selection.path).into());
                                ui.set_shown(!saved);
                            }
                            if let Ok(mut picked) = super::PICKED.lock() {
                                *picked = Some(selection);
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
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(root) = root_view_controller(mtm) else {
            REQUEST.set(Some(Request::Pick(slot, None)));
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
        PICK_SLOT.set(slot);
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

/// On the desktop reading a file brings it down.
#[cfg(not(target_os = "ios"))]
pub fn download(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dual_slot_lookup_uses_the_grant_not_the_display_name() {
        let slots = ["A", "AB"].map(|root| Slot {
            root: Some(PathBuf::from("/usb").join(root)),
            name: "UNTITLED".into(),
            online: true,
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
    fn a_reused_mount_point_does_not_redirect_to_an_offline_slot() {
        let path = Path::new("/provider/volume");
        let mut slots = Slots::default();
        slots[1].saved = true;
        slots[1].root = Some(path.into());
        assert_eq!(free_slot(&slots), Some(0));
        assert_eq!(destination(&slots, 0, path), 0);
        slots[0].online = true;
        slots[0].root = Some(path.into());
        assert_eq!(free_slot(&slots), None);
        assert_eq!(owner(&slots, &path.join("song.mp3")), Some(0));
        assert_eq!(destination(&slots, 1, path), 0);
        slots[1].root = Some(path.join("Contents"));
        assert_eq!(owner(&slots, &path.join("Contents/song.mp3")), Some(0));
    }

    #[test]
    fn a_saved_slot_is_reserved_even_before_its_root_can_be_resolved() {
        let mut slots = Slots::default();
        assert_eq!(free_slot(&slots), Some(0));
        slots[0].saved = true;
        assert_eq!(free_slot(&slots), Some(1));
        slots[1].saved = true;
        assert_eq!(free_slot(&slots), None);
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

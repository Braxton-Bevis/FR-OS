//! Native Windows source selection. All folder probes, dialogs and identity
//! checks run on one worker, never on the UI or audio thread.
use super::{Picked, Slot, Slots};
use serde::{Deserialize, Serialize};
use slint::ComponentHandle;
use std::{
    fs::{self, OpenOptions},
    io,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::mpsc::{channel, RecvTimeoutError},
    time::Duration,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetFileInformationByHandle, GetLogicalDrives, BY_HANDLE_FILE_INFORMATION,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES,
};

/// Drive letters are recycled. Compare both volume and object IDs before
/// restoring a folder or committing a DJ USB export.
pub(crate) fn file_id(path: &Path) -> io::Result<(u64, u64)> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the handle is open for this call. The API initializes the
    // structure on success and we return immediately on failure.
    let info = unsafe {
        if GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) == 0 {
            return Err(io::Error::last_os_error());
        }
        info.assume_init()
    };
    Ok((
        u64::from(info.dwVolumeSerialNumber),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}

#[derive(Clone, Serialize, Deserialize)]
struct Folder {
    path: PathBuf,
    id: (u64, u64),
}

impl Folder {
    fn open(path: PathBuf) -> Option<Self> {
        if !path.is_absolute() || fs::read_dir(&path).is_err() {
            return None;
        }
        let id = file_id(&path).ok()?;
        Some(Self { path, id })
    }

    fn readable(&self) -> bool {
        file_id(&self.path).ok() == Some(self.id) && fs::read_dir(&self.path).is_ok()
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Sources {
    folders: [Option<Folder>; 2],
    active: Option<usize>,
    #[serde(skip)]
    slots: Slots,
    #[serde(skip)]
    offered: Option<(usize, u8)>,
}

enum Request {
    Choose(usize),
    Select(Option<usize>),
}

#[derive(Default)]
struct Update {
    selected: Option<Picked>,
    notice: Option<(usize, i32)>,
}

// Snapshot mount letters on the existing source worker. A new letter
// only offers a picker. No track scan, slot assignment or source switch
// takes place before an explicit selection.
fn drive_mask() -> Option<u32> {
    // SAFETY: GetLogicalDrives takes no arguments and returns a bit mask.
    let bits = unsafe { GetLogicalDrives() };
    (bits != 0).then_some(bits)
}

fn removable(index: u8) -> bool {
    const DRIVE_REMOVABLE: u32 = 2;
    let root = [u16::from(b'A' + index), b':' as u16, b'\\' as u16, 0];
    // SAFETY: a drive root with its required slash and UTF-16 terminator.
    unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOVABLE }
}

fn new_drive(before: u32, now: u32, is_removable: impl Fn(u8) -> bool) -> Option<u8> {
    let added = now & !before;
    (0_u8..26).find(|&index| added & (1_u32 << index) != 0 && is_removable(index))
}

impl Sources {
    fn load() -> Self {
        if std::env::var_os("OPENDJ_MUSIC").is_some_and(|p| !p.is_empty()) {
            return Self::default();
        }
        let mut value: Self = super::config_file("tablet-windows-sources.json")
            .and_then(|p| fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        value.active = value
            .active
            .filter(|&i| i < 2 && value.folders[i].is_some());
        for i in 0..2 {
            if let Some(f) = &value.folders[i] {
                value.slots[i] = Slot {
                    root: Some(f.path.clone()),
                    name: format!("USB {}", i + 1),
                    saved: true,
                    ..Slot::default()
                };
            }
        }
        value
    }

    fn save(&self) -> bool {
        let Some(path) = super::config_file("tablet-windows-sources.json") else {
            return false;
        };
        let Ok(bytes) = serde_json::to_vec(self) else {
            return false;
        };
        let tmp = path.with_extension("tmp");
        path.parent().is_some_and(|p| fs::create_dir_all(p).is_ok())
            && fs::write(&tmp, bytes).is_ok()
            && fs::rename(tmp, path).is_ok()
    }

    fn poll(&mut self) -> Option<Update> {
        let mut result = Update::default();
        let mut changed = false;
        for (i, folder) in self.folders.iter().enumerate() {
            let Some(folder) = folder else { continue };
            let slot = &mut self.slots[i];
            let online = folder.readable();
            if slot.online == online {
                continue;
            }
            slot.online = online;
            slot.generation = slot.generation.wrapping_add(1);
            changed = true;
            if self.active == Some(i) {
                if online {
                    result.selected = Some(Picked {
                        path: folder.path.clone(),
                        automatic: true,
                    });
                } else {
                    result.notice = Some((i, 5));
                }
            }
        }
        changed.then_some(result)
    }

    fn poll_drives(&mut self, last: &mut Option<u32>) -> Option<Update> {
        let update = self.poll();
        let Some(mask) = drive_mask() else {
            return update;
        };
        let previous = last.replace(mask);
        if self.offered.is_some_and(|(_, i)| mask & (1_u32 << i) == 0) {
            self.offered = None;
        }
        // A saved drive resuming takes priority over a new offer. Ignore
        // already connected devices on startup and failed system probes.
        if update.is_some() {
            return update;
        }
        let index = new_drive(previous?, mask, removable)?;
        let slot = super::free_slot(&self.slots)?;
        self.offered = Some((slot, index));
        Some(Update {
            selected: None,
            notice: Some((slot, 1)),
        })
    }

    fn select(&mut self, request: Request) -> Option<Update> {
        let mut result = Update::default();
        let mut slot = match request {
            Request::Choose(i) | Request::Select(Some(i)) => Some(i),
            Request::Select(None) => None,
        };
        if let Some(i) = slot {
            if matches!(request, Request::Choose(_)) || self.folders[i].is_none() {
                let mut dialog = rfd::FileDialog::new()
                    .set_title(format!("Choose the folder for USB {}", i + 1));
                if let Some((slot, index)) = self.offered {
                    if slot == i && self.folders[i].is_none() && removable(index) {
                        dialog = dialog.set_directory(format!("{}:\\", char::from(b'A' + index)));
                    }
                }
                let path = dialog.pick_folder()?;
                self.offered = None;
                if path == crate::local_music_folder() {
                    slot = None;
                } else if let Some(folder) = Folder::open(path) {
                    let target = super::destination(&self.slots, i, &folder.path);
                    self.slots[target] = Slot {
                        root: Some(folder.path.clone()),
                        name: format!("USB {}", target + 1),
                        online: true,
                        saved: true,
                        generation: self.slots[target].generation.wrapping_add(1),
                    };
                    self.folders[target] = Some(folder);
                    slot = Some(target);
                } else {
                    result.notice = Some((i, 4));
                    return Some(result);
                }
            } else if !self.folders[i].as_ref()?.readable() {
                self.slots[i].online = false;
                result.notice = Some((i, 2));
                return Some(result);
            } else {
                self.slots[i].online = true;
            }
        }
        self.active = slot;
        result.selected = Some(Picked {
            path: match slot {
                Some(i) => self.folders[i].as_ref()?.path.clone(),
                None => crate::local_music_folder(),
            },
            automatic: false,
        });
        if !self.save() {
            result.notice = slot.map(|i| (i, 6));
        }
        Some(result)
    }
}

pub fn monitor(window: &crate::AppWindow) -> slint::Timer {
    let ui = window.global::<crate::SourceUi>();
    ui.set_windows(true);
    super::publish(&ui, None, Slots::default());
    super::bind_source_button(window);
    let (commands, work) = channel();
    let (done, results) = channel();
    let picker = commands.clone();
    ui.on_choose_slot(move |slot| {
        if (0..2).contains(&slot) {
            let _ = picker.send(Request::Choose(slot as usize));
        }
    });
    ui.on_select_slot(move |slot| {
        if (-1..2).contains(&slot) {
            let _ = commands.send(Request::Select(usize::try_from(slot).ok()));
        }
    });
    std::thread::spawn(move || {
        let mut mounted = drive_mask();
        let mut sources = Sources::load();
        let mut update = sources.poll().unwrap_or_default();
        loop {
            if done
                .send((sources.active, sources.slots.clone(), update))
                .is_err()
            {
                break;
            }
            update = loop {
                let change = match work.recv_timeout(Duration::from_secs(2)) {
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => sources.poll_drives(&mut mounted),
                    Ok(request) => sources.select(request),
                };
                if let Some(update) = change {
                    break update;
                }
            };
        }
    });
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(120),
        move || {
            let Some(w) = weak.upgrade() else { return };
            let ui = w.global::<crate::SourceUi>();
            while let Ok((active, slots, update)) = results.try_recv() {
                super::publish(&ui, active, slots);
                if let Some(pick) = update.selected {
                    if !pick.automatic || matches!(ui.get_mode(), 2 | 5) {
                        ui.set_shown(false);
                    }
                    if let Ok(mut picked) = super::PICKED.lock() {
                        *picked = Some(pick);
                    }
                }
                if let Some((slot, mode)) = update.notice {
                    if mode == 1 && ui.get_shown() {
                        continue;
                    }
                    ui.set_mode(mode);
                    ui.set_highlight(slot as i32);
                    ui.set_name(format!("USB {}", slot + 1).into());
                    ui.set_shown(true);
                }
            }
        },
    );
    timer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_removable_letters_offer_a_folder_picker() {
        let old = 0b100;
        assert_eq!(new_drive(old, old, |_| panic!("unchanged")), None);
        assert_eq!(new_drive(old, 0, |_| panic!("removed")), None);
        assert_eq!(new_drive(old, 0b1100, |_| false), None);
        assert_eq!(new_drive(old, 0b11100, |index| index == 4), Some(4));
        assert_eq!(new_drive(0, 1 << 25, |_| true), Some(25));
    }

    #[test]
    fn missing_or_replaced_folder_is_not_restored_until_the_original_returns() {
        let base = tempfile::tempdir().unwrap();
        let folder = base.path().join("music");
        let parked = base.path().join("parked");
        fs::create_dir(&folder).unwrap();
        let mut sources = Sources::default();
        sources.folders[1] = Some(Folder::open(folder.clone()).unwrap());
        sources.active = Some(1);
        let pick = sources.poll().unwrap().selected.unwrap();
        assert!(pick.automatic && pick.path == folder);
        fs::rename(&folder, &parked).unwrap();
        fs::create_dir(&folder).unwrap();
        assert_eq!(sources.poll().unwrap().notice, Some((1, 5)));
        assert!(sources.poll().is_none());
        fs::remove_dir(&folder).unwrap();
        fs::rename(&parked, &folder).unwrap();
        assert_eq!(sources.poll().unwrap().selected.unwrap().path, folder);
    }
}

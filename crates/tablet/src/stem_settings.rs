//! Platform-specific stem preferences. Only the app thread touches the settings file.
use crate::{settings, AppWindow};
#[cfg(target_os = "ios")]
use opendj_engine::separation::mobile::StemOptions;
use serde_json::json;
use slint::ComponentHandle;

#[cfg(target_os = "ios")]
fn memory() -> u64 {
    let mut bytes = 0_u64;
    let mut size = std::mem::size_of_val(&bytes);
    // SAFETY: hw.memsize is a read-only uint64_t. The OS receives the size
    // of the local buffer, no new value, and a NUL-terminated constant.
    let result = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&mut bytes as *mut u64).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if result == 0 && size == 8 {
        bytes
    } else {
        0
    }
}

#[cfg(target_os = "ios")]
fn apply(w: &AppWindow, choice: i32, whole: bool, cpu: bool) {
    let choice = if (0..=2).contains(&choice) { choice } else { 0 };
    let studio = choice == 2 || (choice == 0 && w.get_auto_studio());
    StemOptions {
        studio,
        whole_track: whole,
        cpu,
    }
    .install();
    w.set_stem_quality(choice);
    w.set_whole_stems(whole);
    w.set_cpu_stems(cpu);
}

#[cfg(target_os = "ios")]
pub fn bind(w: &AppWindow) {
    // Both M5 Pro tablet configurations qualify. Keep the leaner path on
    // smaller devices and when the hardware query is unavailable.
    w.set_mobile_stems(true);
    w.set_auto_studio(memory() >= 10 << 30);
    let v = &settings::load()["stems"];
    let choice = match v["quality"].as_str() {
        Some("hq") => 1,
        Some("studio") => 2,
        _ => 0,
    };
    apply(
        w,
        choice,
        v["whole"].as_bool().unwrap_or(false),
        v["cpu"].as_bool().unwrap_or(false),
    );
    let weak = w.as_weak();
    w.on_pick_stems(move |quality, whole, cpu| {
        if let Some(w) = weak.upgrade() {
            apply(&w, quality, whole, cpu);
            let mode = ["auto", "hq", "studio"][w.get_stem_quality() as usize];
            settings::save(|v| v["stems"] = json!({"quality": mode,"whole":whole,"cpu":cpu}));
        }
    });
}

#[cfg(windows)]
pub fn bind(w: &AppWindow) {
    fn apply(w: &AppWindow, whole: bool, cpu: bool) {
        opendj_engine::separation::set_windows_hq(whole, cpu);
        w.set_whole_stems(whole);
        w.set_cpu_stems(cpu);
    }
    w.set_mobile_stems(true);
    let v = &settings::load()["windows_stems"];
    apply(
        w,
        v["whole"].as_bool().unwrap_or(false),
        v["cpu"].as_bool().unwrap_or(false),
    );
    let weak = w.as_weak();
    w.on_pick_stems(move |_, whole, cpu| {
        if let Some(w) = weak.upgrade() {
            apply(&w, whole, cpu);
            settings::save(|v| v["windows_stems"] = json!({"whole":whole,"cpu":cpu}));
        }
    });
}

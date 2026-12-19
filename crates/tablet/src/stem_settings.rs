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

const MODES: [&str; 4] = ["fast", "hq", "studio", "auto"];

fn supported(index: i32, windows: bool) -> i32 {
    match index {
        1 => 1,
        2 | 3 if !windows => index,
        _ => 0,
    }
}

fn restore(v: &serde_json::Value, windows: bool) -> i32 {
    // Older "quality" values only chose between HQ profiles. They
    // aren't consent to opt out of the restored Fast default.
    let index = MODES
        .iter()
        .position(|name| v["method"].as_str() == Some(*name))
        .unwrap_or_default();
    supported(index as i32, windows)
}

fn apply(w: &AppWindow, choice: i32, whole: bool, cpu: bool) {
    let choice = supported(choice, cfg!(windows));
    opendj_engine::separation::set_fast_only(choice == 0);
    #[cfg(target_os = "ios")]
    StemOptions {
        studio: choice == 2 || (choice == 3 && w.get_auto_studio()),
        whole_track: whole,
        cpu,
    }
    .install();
    #[cfg(windows)]
    opendj_engine::separation::set_windows_hq(whole, cpu);
    w.set_stem_quality(choice);
    w.set_whole_stems(whole);
    w.set_cpu_stems(cpu);
}

pub fn bind(w: &AppWindow) {
    let key = if cfg!(windows) {
        "windows_stems"
    } else {
        "stems"
    };
    w.set_mobile_stems(true);
    #[cfg(target_os = "ios")]
    w.set_auto_studio(memory() >= 10 << 30);
    let v = &settings::load()[key];
    apply(
        w,
        restore(v, cfg!(windows)),
        v["whole"].as_bool().unwrap_or(false),
        v["cpu"].as_bool().unwrap_or(false),
    );
    let weak = w.as_weak();
    w.on_pick_stems(move |quality, whole, cpu| {
        if let Some(w) = weak.upgrade() {
            apply(&w, quality, whole, cpu);
            let mode = MODES[w.get_stem_quality() as usize];
            settings::save(|v| v[key] = json!({"method":mode,"whole":whole,"cpu":cpu}));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_players_start_fast_even_after_an_hq_only_install() {
        for windows in [false, true] {
            for old in [
                json!(null),
                json!({"quality":"studio", "cpu":true}),
                json!({"quality":"hq", "whole":true}),
                json!({"method":"unknown"}),
            ] {
                assert_eq!(restore(&old, windows), 0);
            }
            assert_eq!(restore(&json!({"method":"hq"}), windows), 1);
            assert_eq!(restore(&json!({"method":"fast"}), windows), 0);
            assert_eq!(supported(-1, windows), 0);
        }
        for (name, index) in [("studio", 2), ("auto", 3)] {
            assert_eq!(restore(&json!({"method":name}), false), index);
            assert_eq!(restore(&json!({"method":name}), true), 0);
        }
    }
}

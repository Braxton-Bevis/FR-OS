//! The iPadOS audio session.
//!
//! cpal plays through the session but leaves its category alone. The
//! default category stops at the screen lock and follows the ringer
//! switch, so this sets Playback; and it asks for every output channel the
//! route has, so a controller with its own sound card (the DDJ-FLX4 has
//! four) gets the master on 1-2 and the headphones on 3-4.
//!
//! A phone call, FaceTime or Siri interrupts the session and stops the
//! output; when the interruption ends the session is made active again
//! and the app reopens the outputs (see [`take_resumed`]). While the app is
//! on screen the screen stays awake, as a set can run longer than the
//! auto-lock.

use std::sync::atomic::{AtomicBool, Ordering};

/// An interruption ended and the outputs haven't been reopened yet.
static RESUME: AtomicBool = AtomicBool::new(false);

/// Sets the session up, before any audio starts.
#[cfg(target_os = "ios")]
pub fn start() {
    use objc2_avf_audio::{AVAudioSession, AVAudioSessionCategoryPlayback};
    // SAFETY: the shared session is a process-wide singleton, and these
    // calls only configure it, on the main thread.
    unsafe {
        let session = AVAudioSession::sharedInstance();
        if let Some(playback) = AVAudioSessionCategoryPlayback {
            if let Err(e) = session.setCategory_error(playback) {
                eprintln!("audio session category: {}", e.localizedDescription());
            }
        }
        // The buffer picked in the AUDIO menu (512 frames, about 11 ms, at
        // first) is asked for in `set_buffer`, as the outputs open.
        if let Err(e) = session.setActive_error(true) {
            eprintln!("audio session: {}", e.localizedDescription());
        }
    }
    watch_interruptions();
}

/// Listens for the session's interruptions (a call, Siri) and marks the
/// end of each, for [`take_resumed`].
#[cfg(target_os = "ios")]
fn watch_interruptions() {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_avf_audio::{
        AVAudioSessionInterruptionNotification, AVAudioSessionInterruptionType,
        AVAudioSessionInterruptionTypeKey,
    };
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSNumber};

    // SAFETY: reads the system's notification name and key constants.
    let (Some(name), Some(key)) = (unsafe { AVAudioSessionInterruptionNotification }, unsafe {
        AVAudioSessionInterruptionTypeKey
    }) else {
        return;
    };
    let block = RcBlock::new(move |note: NonNull<NSNotification>| {
        // SAFETY: the notification centre passes a live notification.
        let note = unsafe { note.as_ref() };
        let kind = note
            .userInfo()
            .and_then(|info| info.objectForKey(key))
            .and_then(|v| v.downcast::<NSNumber>().ok())
            .map(|n| n.unsignedIntegerValue());
        if kind == Some(AVAudioSessionInterruptionType::Ended.0) {
            RESUME.store(true, Ordering::Release);
        }
    });
    // SAFETY: no object filter or queue (the block runs on the posting
    // thread), and the block only sets an atomic. The observer stays for
    // the app's life.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            None,
            &block,
        )
    };
    std::mem::forget(observer);
}

/// Whether an interruption has ended since the last call and the session
/// is active again: the outputs should then be reopened. While the session
/// can't be made active yet (the call still on), it is tried again on the
/// next call.
#[cfg(target_os = "ios")]
pub fn take_resumed() -> bool {
    use objc2_avf_audio::AVAudioSession;
    if !RESUME.load(Ordering::Acquire) {
        return false;
    }
    // SAFETY: as in `start`.
    let active = unsafe { AVAudioSession::sharedInstance().setActive_error(true) };
    match active {
        Ok(()) => {
            RESUME.store(false, Ordering::Release);
            true
        }
        Err(e) => {
            eprintln!(
                "audio session after an interruption: {}",
                e.localizedDescription()
            );
            false
        }
    }
}

/// Keeps the screen from dimming and locking while the app is open. Set
/// again on each call, as iPadOS may reset it while the app is away.
#[cfg(target_os = "ios")]
pub fn keep_awake() {
    use objc2_foundation::MainThreadMarker;
    use objc2_ui_kit::UIApplication;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = UIApplication::sharedApplication(mtm);
    if !app.isIdleTimerDisabled() {
        app.setIdleTimerDisabled(true);
    }
}

/// Compare actual ports and sample rates, even on a stereo-to-stereo switch.
/// Speaker routing is temporary and the system can revoke it at any time.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Output {
    pub channels: u16,
    pub name: String,
    pub speaker_override: bool,
    pub speaker: bool,
    uid: String,
    sample_rate: u32,
}

impl Output {
    pub fn speaker_notice(&self) -> &'static str {
        if self.speaker_override && !self.speaker {
            "Another output is active. Tap the speaker option to retry."
        } else if self.speaker {
            "Speakers play the master mix only."
        } else if self.channels == 0 {
            "No active output. Check the audio route in Control Center."
        } else {
            "Auto follows the output selected in Control Center."
        }
    }
}

#[cfg(target_os = "ios")]
pub fn output() -> Output {
    use objc2_avf_audio::{
        AVAudioSession, AVAudioSessionCategoryPlayAndRecord, AVAudioSessionPortBuiltInSpeaker,
    };
    // SAFETY: the UI thread reads the session and retained route descriptions.
    unsafe {
        let session = AVAudioSession::sharedInstance();
        let port = session.currentRoute().outputs().firstObject();
        let speaker = port.as_ref().is_some_and(|p| {
            AVAudioSessionPortBuiltInSpeaker.is_some_and(|kind| &*p.portType() == kind)
        });
        let speaker_override =
            AVAudioSessionCategoryPlayAndRecord.is_some_and(|cat| &*session.category() == cat);
        // Request every USB pair, but never expose the built-in drivers as
        // separate master and headphone buses.
        let most = session.maximumOutputNumberOfChannels();
        if !speaker && most > session.outputNumberOfChannels() {
            let _ = session.setPreferredOutputNumberOfChannels_error(most);
        }
        let channels = session.outputNumberOfChannels().clamp(0, u16::MAX as isize) as u16;
        Output {
            channels: if speaker { channels.min(2) } else { channels },
            name: if speaker {
                "Built-in speakers".to_string()
            } else {
                port.as_ref()
                    .map(|p| p.portName().to_string())
                    .unwrap_or_default()
            },
            speaker,
            speaker_override,
            uid: port.map(|p| p.UID().to_string()).unwrap_or_default(),
            sample_rate: session.sampleRate().round() as u32,
        }
    }
}

/// AVAudioSession's speaker override is valid only in PlayAndRecord.
/// There are no input streams. Auto returns to the Playback category.
/// Never force the speaker on a subsequent launch or accessory change.
#[cfg(target_os = "ios")]
pub fn request_speaker(on: bool) -> Result<(), String> {
    use objc2_avf_audio::{
        AVAudioSession, AVAudioSessionCategoryPlayAndRecord, AVAudioSessionCategoryPlayback,
        AVAudioSessionPortOverride,
    };
    // SAFETY: the app thread owns changes to the shared session.
    unsafe {
        let session = AVAudioSession::sharedInstance();
        let playback = AVAudioSessionCategoryPlayback.ok_or("Playback category unavailable")?;
        let automatic = || {
            if AVAudioSessionCategoryPlayAndRecord.is_some_and(|cat| &*session.category() == cat) {
                let _ = session.overrideOutputAudioPort_error(AVAudioSessionPortOverride::None);
            }
            session.setCategory_error(playback)?;
            session.setActive_error(true)
        };
        if !on {
            return automatic().map_err(|e| e.localizedDescription().to_string());
        }
        let category = AVAudioSessionCategoryPlayAndRecord.ok_or("Speaker override unavailable")?;
        let result = session
            .setCategory_error(category)
            .and_then(|_| session.setActive_error(true))
            .and_then(|_| {
                session.overrideOutputAudioPort_error(AVAudioSessionPortOverride::Speaker)
            });
        if let Err(error) = result {
            let _ = automatic();
            return Err(format!(
                "Speaker unavailable. {}",
                error.localizedDescription()
            ));
        }
        Ok(())
    }
}

/// Ask for the requested frame count at the active route's sample rate.
#[cfg(target_os = "ios")]
pub fn set_buffer(frames: u32) {
    use objc2_avf_audio::AVAudioSession;
    // SAFETY: as in `start`.
    unsafe {
        let session = AVAudioSession::sharedInstance();
        let rate = session.sampleRate();
        if rate > 0.0 {
            let _ = session.setPreferredIOBufferDuration_error(f64::from(frames) / rate);
        }
    }
}

#[cfg(not(target_os = "ios"))]
pub fn request_speaker(_on: bool) -> Result<(), String> {
    Err("Choose the output in system settings.".into())
}

#[cfg(not(target_os = "ios"))]
pub fn set_buffer(_frames: u32) {}

/// On the desktop the system's sound settings apply as they are.
#[cfg(not(target_os = "ios"))]
pub fn start() {
    // Prime the WASAPI list before the engine starts. Using the system
    // list avoids opening every installed ASIO driver during performance.
    #[cfg(windows)]
    opendj_engine::scan_devices(opendj_engine::DeviceScan::System);
}

/// On the desktop nothing interrupts the outputs.
#[cfg(not(target_os = "ios"))]
pub fn take_resumed() -> bool {
    RESUME.swap(false, Ordering::AcqRel)
}

/// On the desktop the system's own power settings apply.
#[cfg(not(target_os = "ios"))]
pub fn keep_awake() {}

/// Windows follows the current WASAPI endpoint. The tablet's normal
/// device-change path releases the carrier bus if the endpoint changes.
#[cfg(windows)]
pub fn output() -> Output {
    opendj_engine::rescan_devices(opendj_engine::DeviceScan::System);
    let name = opendj_engine::default_output_device().unwrap_or_default();
    let channels = opendj_engine::output_devices()
        .into_iter()
        .find(|dev| dev.name == name)
        .map_or(2, |dev| dev.channels);
    Output {
        channels,
        uid: name.clone(),
        name,
        sample_rate: 0,
        speaker: false,
        speaker_override: false,
    }
}

/// Other desktop test harnesses can set `OPENDJ_CHANNELS`.
#[cfg(not(any(target_os = "ios", windows)))]
pub fn output() -> Output {
    Output {
        channels: std::env::var("OPENDJ_CHANNELS")
            .ok()
            .and_then(|c| c.parse().ok())
            .unwrap_or(2),
        name: "Default output".into(),
        uid: String::new(),
        sample_rate: 0,
        speaker: false,
        speaker_override: false,
    }
}

/// Whether the app is on screen. iPadOS stops an app that draws with the
/// GPU while in the background (the music keeps playing there), so the
/// frame timer skips drawing until it is back.
#[cfg(target_os = "ios")]
pub fn on_screen() -> bool {
    use objc2_foundation::MainThreadMarker;
    use objc2_ui_kit::{UIApplication, UIApplicationState};
    let Some(mtm) = MainThreadMarker::new() else {
        return true;
    };
    UIApplication::sharedApplication(mtm).applicationState() != UIApplicationState::Background
}

/// On the desktop a hidden window just isn't drawn.
#[cfg(not(target_os = "ios"))]
pub fn on_screen() -> bool {
    true
}

#[cfg(all(test, not(target_os = "ios")))]
mod tests {
    use super::*;

    #[test]
    fn stereo_output_change_and_unavailable_override_are_visible() {
        let mut first = output();
        first.channels = 2;
        first.uid = "USB".into();
        let mut next = first.clone();
        next.uid = "Headphones".into();
        assert_ne!(first, next);
        next.speaker_override = true;
        assert!(next.speaker_notice().contains("retry"));
        next.speaker = true;
        assert!(next.speaker_notice().contains("master mix only"));
        next.speaker_override = false;
        assert!(!next.speaker_notice().contains("retry"));
    }
}

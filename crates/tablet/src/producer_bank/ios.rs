//! iOS Files import. The picker runs on UIKit's thread. Coordinated file
//! access, decoding and offline preset rendering run on one temporary worker.
use super::{convert, dispatch, folder, Clip, Reply, ReplyTx, UNAVAILABLE};
use block2::StackBlock;
use objc2::{
    define_class, msg_send,
    rc::{autoreleasepool, Retained},
    runtime::ProtocolObject,
    AnyThread, MainThreadMarker, MainThreadOnly,
};
use objc2_avf_audio::{
    AVAudioEngine, AVAudioEngineManualRenderingMode, AVAudioEngineManualRenderingStatus,
    AVAudioFormat, AVAudioPCMBuffer, AVAudioUnitSampler,
};
use objc2_foundation::{
    NSArray, NSError, NSFileCoordinator, NSFileCoordinatorReadingOptions, NSObject,
    NSObjectProtocol, NSString, NSURL,
};
use objc2_ui_kit::{UIDocumentPickerDelegate, UIDocumentPickerViewController};
use objc2_uniform_type_identifiers::{UTType, UTTypeAudio};
use std::{cell::RefCell, path::PathBuf, ptr::NonNull};

define_class!(
    // SAFETY: NSObject has no subclassing requirements. All calls are on UIKit's thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "FRAZKeyboardPickerDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl UIDocumentPickerDelegate for Delegate {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn did_pick(&self, picker: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            if let Some(tx) = finish(picker) {
                if let Some(url) = urls.firstObject() {
                    dispatch(tx, move || autoreleasepool(|_| import(&url)));
                } else {
                    let _ = tx.send(Ok(Reply::Cancelled));
                }
            }
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, picker: &UIDocumentPickerViewController) {
            if let Some(tx) = finish(picker) {
                let _ = tx.send(Ok(Reply::Cancelled));
            }
        }
    }
);

struct Session {
    picker: Retained<UIDocumentPickerViewController>,
    // UIKit's delegate reference is weak.
    _delegate: Retained<Delegate>,
    tx: ReplyTx,
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

fn finish(picker: &UIDocumentPickerViewController) -> Option<ReplyTx> {
    SESSION.with_borrow_mut(|slot| {
        if std::ptr::eq(&*slot.as_ref()?.picker, picker) {
            slot.take().map(|s| s.tx)
        } else {
            None
        }
    })
}

pub(super) fn check_picker() {
    // Dismissing a sheet by swiping doesn't always call the delegate.
    SESSION.with_borrow_mut(|slot| {
        if slot
            .as_ref()
            .is_some_and(|s| s.picker.presentingViewController().is_none())
        {
            if let Some(s) = slot.take() {
                let _ = s.tx.send(Ok(Reply::Cancelled));
            }
        }
    });
}

pub(super) fn pick(tx: ReplyTx) {
    let Some((mtm, root)) = MainThreadMarker::new()
        .and_then(|mtm| crate::folder::root_view_controller(mtm).map(|root| (mtm, root)))
    else {
        let _ = tx.send(Err("Can't open Files".into()));
        return;
    };
    if root.presentedViewController().is_some() || SESSION.with_borrow(Option::is_some) {
        let _ = tx.send(Err("Close the other picker first".into()));
        return;
    }
    let sf2 = UTType::typeWithFilenameExtension(&NSString::from_str("sf2"));
    let dls = UTType::typeWithFilenameExtension(&NSString::from_str("dls"));
    // SAFETY: the system audio type is an immutable constant.
    let mut types = vec![unsafe { UTTypeAudio }];
    types.extend(sf2.as_deref());
    types.extend(dls.as_deref());
    let picker = UIDocumentPickerViewController::initForOpeningContentTypes(
        mtm.alloc(),
        &NSArray::from_slice(&types),
    );
    // SAFETY: NSObject's init.
    let delegate: Retained<Delegate> = unsafe { msg_send![mtm.alloc::<Delegate>(), init] };
    picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    SESSION.set(Some(Session {
        picker: picker.clone(),
        _delegate: delegate,
        tx,
    }));
    root.presentViewController_animated_completion(&picker, true, None);
}

struct Scope<'a>(&'a NSURL);
impl Drop for Scope<'_> {
    fn drop(&mut self) {
        // SAFETY: created only after a successful start.
        unsafe { self.0.stopAccessingSecurityScopedResource() };
    }
}

fn import(url: &NSURL) -> Result<Reply, String> {
    if !url.isFileURL() {
        return Err(UNAVAILABLE.into());
    }
    let (name, clip) = {
        // SAFETY: selected by the user through UIDocumentPicker. Files in
        // the app's own Documents can be read without a security scope.
        let _scope = unsafe { url.startAccessingSecurityScopedResource() }.then(|| Scope(url));
        let output = RefCell::new(Err("File unavailable · check download".to_string()));
        {
            let access = StackBlock::new(|u: NonNull<NSURL>| {
                // SAFETY: the coordinated URL is valid only in this accessor.
                let u = unsafe { u.as_ref() };
                *output.borrow_mut() = u
                    .path()
                    .ok_or_else(|| UNAVAILABLE.to_string())
                    .and_then(|p| convert::read(&PathBuf::from(p.to_string()), || render(u)));
            });
            NSFileCoordinator::new().coordinateReadingItemAtURL_options_error_byAccessor(
                url,
                NSFileCoordinatorReadingOptions::WithoutChanges,
                None,
                &access,
            );
        }
        output.into_inner()?
    };
    let name = convert::save(&folder()?, &name, &clip)?;
    Ok(Reply::Add(name, clip))
}

/// Render one melodic program at C4. Keep the offline graph entirely
/// separate from live audio, then reuse normal keyboard sample playback.
fn render(url: &NSURL) -> Result<Clip, String> {
    const FAILED: &str = "Can't render preset 0";
    const FRAMES: u32 = 2048;
    // SAFETY: manual mode is set before connecting nodes, with the same
    // standard noninterleaved stereo Float32 format for every buffer.
    // All engine and sampler access stays on this worker.
    unsafe {
        let engine = AVAudioEngine::new();
        let format = AVAudioFormat::initStandardFormatWithSampleRate_channels(
            AVAudioFormat::alloc(),
            44_100.,
            2,
        )
        .ok_or(FAILED)?;
        engine
            .enableManualRenderingMode_format_maximumFrameCount_error(
                AVAudioEngineManualRenderingMode::Offline,
                &format,
                FRAMES,
            )
            .map_err(|_| FAILED)?;
        let sampler = AVAudioUnitSampler::new();
        engine.attachNode(&sampler);
        engine.connect_to_format(&sampler, &engine.mainMixerNode(), Some(&format));
        sampler
            .loadSoundBankInstrumentAtURL_program_bankMSB_bankLSB_error(url, 0, 0x79, 0)
            .map_err(|_| "Can't load melodic preset 0")?;
        let buffer = AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(
            AVAudioPCMBuffer::alloc(),
            &format,
            FRAMES,
        )
        .ok_or(FAILED)?;
        let mut data = Vec::with_capacity(120 * FRAMES as usize);
        engine.startAndReturnError().map_err(|_| FAILED)?;
        sampler.startNote_withVelocity_onChannel(60, 100, 0);
        for n in 0..120 {
            if n == 90 {
                sampler.stopNote_onChannel(60, 0);
            }
            // objc2 doesn't generate this non-BOOL method with NSError**.
            let status: AVAudioEngineManualRenderingStatus = msg_send![
                &*engine, renderOffline: FRAMES, toBuffer: &*buffer,
                error: std::ptr::null_mut::<*mut NSError>()
            ];
            let channels = buffer.floatChannelData();
            if status != AVAudioEngineManualRenderingStatus::Success
                || buffer.frameLength() != FRAMES
                || channels.is_null()
            {
                engine.stop();
                return Err(FAILED.into());
            }
            // Each channel has FRAMES initialized floats until the next render.
            let left = std::slice::from_raw_parts((*channels).as_ptr(), FRAMES as usize);
            let right = std::slice::from_raw_parts((*channels.add(1)).as_ptr(), FRAMES as usize);
            data.extend(left.iter().zip(right).map(|(l, r)| l * 0.5 + r * 0.5));
        }
        engine.stop();
        convert::prepare(44_100, data)
    }
}

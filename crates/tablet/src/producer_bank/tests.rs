use super::*;
use tempfile::tempdir;

fn clip() -> Clip {
    convert::prepare(8_000, vec![0.125; 500]).unwrap()
}

fn audio(path: &Path, frames: usize) {
    let mut out = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 2,
            sample_rate: 8_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for _ in 0..frames {
        out.write_sample(8_192i16).unwrap();
        out.write_sample(0i16).unwrap();
    }
    out.finalize().unwrap();
}

#[test]
fn stereo_is_downmixed_once_with_fades_and_an_exact_time_limit() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("Warm C4.wav");
    audio(&file, 80_000);
    let (name, sound) = convert::read(&file, || panic!()).unwrap();
    assert_eq!(name, "Warm C4");
    assert_eq!(sound.rate, 8_000);
    assert_eq!(sound.data.len(), 80_000);
    assert_eq!(sound.data[0], 0.);
    assert!((sound.data[1_000] - 0.25).abs() < 0.0001);
    assert_eq!(sound.data[79_999], 0.);
    audio(&file, 80_001);
    assert!(convert::read(&file, || panic!()).is_err());
}

#[test]
fn bounded_files_and_sound_bank_headers() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("Horn.SF2");
    fs::write(&file, b"RIFF\x08\0\0\0sfbkLIST").unwrap();
    let (name, _) = convert::read(&file, || Ok(clip())).unwrap();
    assert_eq!(name, "Horn · P0");
    fs::write(&file, b"RIFF\x08\0\0\0DLS LIST").unwrap();
    assert!(convert::read(&file, || panic!()).is_err());
    fs::write(&file, b"RIFF\x20\0\0\0sfbkLIST").unwrap();
    assert!(convert::read(&file, || panic!()).is_err());
    fs::File::create(&file)
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    assert!(convert::read(&file, || panic!()).is_err());
    let file = dir.path().join("Huge.wav");
    fs::File::create(&file)
        .unwrap()
        .set_len(16 * 1024 * 1024 + 1)
        .unwrap();
    assert!(convert::read(&file, || panic!()).is_err());
    assert!(convert::read(dir.path(), || panic!()).is_err());
}

#[test]
fn roundtrip_names_are_private_and_never_overwrite_an_existing_sound() {
    let dir = tempdir().unwrap();
    let path = dir.path();
    let a = clip();
    let b = convert::prepare(44_100, vec![2.; 1_000]).unwrap();
    assert!((b.data[500] - 0.88).abs() < 1e-5);
    assert_eq!(convert::save(path, "../Bell\n", &a).unwrap(), "Bell");
    assert_eq!(convert::save(path, "Bell", &b).unwrap(), "Bell (2)");
    assert_eq!(convert::save(path, " /.: ", &b).unwrap(), "Sample");
    fs::write(path.join("Other.wav"), []).unwrap();
    fs::create_dir(path.join("Folder.frsound")).unwrap();
    assert_eq!(files(path).unwrap(), ["Bell", "Bell (2)", "Sample"]);
    let saved = path.join("Bell.frsound");
    assert!(!opendj_engine::scan::is_audio(&saved));
    let restored = read_sound(&saved).unwrap();
    assert_eq!(a.rate, restored.rate);
    assert_eq!(a.data, restored.data);
    assert_eq!(
        read_sound(&path.join("Bell (2).frsound")).unwrap().data,
        b.data
    );
}

#[test]
fn reject_silence_and_corrupt_data() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("Unsafe.frsound");
    for x in [0., f32::NAN, f32::INFINITY] {
        assert!(convert::prepare(44_100, vec![x; 1_000]).is_err());
    }
    for (rate, value) in [(44_100u32, f32::NAN), (8_000, -1.1), (0, 0.1)] {
        let mut bytes = FORMAT.to_vec();
        bytes.extend(rate.to_le_bytes());
        for _ in 0..500 {
            bytes.extend(value.to_le_bytes());
        }
        fs::write(&path, bytes).unwrap();
        assert!(read_sound(&path).is_err());
    }
    fs::write(&path, b"FRK1").unwrap();
    assert!(read_sound(&path).is_err());
    fs::write(&path, b"BAD!\0\0\0\0\0\0\0\0").unwrap();
    assert!(read_sound(&path).is_err());
}

#[test]
fn late_jobs_do_not_replace_a_different_patch_or_a_disabled_instrument() {
    let mut bank = Bank::default();
    let tx = bank.begin();
    bank.cancel();
    assert!(bank.busy());
    tx.send(Ok(Reply::Add("Rhodes".into(), clip()))).unwrap();
    assert!(matches!(
        bank.receive(true, |_| panic!()),
        Some(Ok(Change::List))
    ));
    assert_eq!(bank.names(), ["Rhodes"]);
    assert!(!bank.busy());
    bank.begin().send(Ok(Reply::Load(0, clip()))).unwrap();
    assert!(matches!(
        bank.receive(false, |_| panic!()),
        Some(Ok(Change::List))
    ));
    bank.begin().send(Ok(Reply::Load(0, clip()))).unwrap();
    assert!(matches!(
        bank.receive(true, |_| true),
        Some(Ok(Change::Loaded(0)))
    ));
    bank.begin().send(Ok(Reply::Cancelled)).unwrap();
    assert!(matches!(
        bank.receive(true, |_| panic!()),
        Some(Ok(Change::List))
    ));
    bank.begin().send(Ok(Reply::Removed(0))).unwrap();
    assert!(matches!(
        bank.receive(true, |_| panic!()),
        Some(Ok(Change::Removed(0)))
    ));
    assert!(bank.names().is_empty());
}

#[cfg(unix)]
#[test]
fn library_does_not_follow_replaced_sound_links() {
    let dir = tempdir().unwrap();
    convert::save(dir.path(), "Real", &clip()).unwrap();
    let original = dir.path().join("Real.frsound");
    let fake = dir.path().join("Fake.frsound");
    std::os::unix::fs::symlink(&original, &fake).unwrap();
    assert_eq!(files(dir.path()).unwrap(), ["Real"]);
    assert!(read_sound(&fake).is_err());
    assert!(convert::read(&fake, || panic!()).is_err());
    assert!(read_sound(&original).is_ok());
}

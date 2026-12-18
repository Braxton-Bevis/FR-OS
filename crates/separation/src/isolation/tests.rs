use super::*;

fn signal(n: usize, seed: u32) -> Vec<f32> {
    let mut state = seed;
    (0..n)
        .map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state as i32) as f32 / (i32::MAX as f32)
        })
        .collect()
}

fn close(a: &[f32], b: &[f32]) {
    assert_eq!(a.len(), b.len());
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        assert!((x - y).abs() < 3e-6, "sample {i}: {x} vs {y}");
    }
}

#[test]
fn centered_stft_and_overlap_restore_stereo_including_edges() {
    for n in [1, HOP + 7, BLOCK + STEP + 13] {
        let l = signal(n, 18);
        let r = signal(n, 44);
        let mut progress = vec![];
        let [left, right] = blend(
            [&l, &r],
            &mut |i, count| progress.push((i, count)),
            &|| true,
            |input, output| {
                assert_eq!(input.len(), 801 * 1025 * 4);
                output.copy_from_slice(input);
                Ok(())
            },
        )
        .unwrap();
        close(&left, &l);
        close(&right, &r);
        assert_eq!(
            progress,
            if n < BLOCK {
                vec![(1, 1)]
            } else {
                vec![(1, 3), (2, 3), (3, 3)]
            }
        );
    }
}

#[test]
fn prediction_errors_and_cancellation_reject_the_whole_result() {
    let samples = [&[1.][..]; 2];
    let failed = blend(samples, &mut |_, _| {}, &|| true, |_, out| {
        out[0] = f32::NAN;
        Ok(())
    });
    assert!(failed.is_err());
    let stopped = blend(samples, &mut |_, _| {}, &|| false, |_, _| unreachable!());
    assert_eq!(stopped.unwrap_err(), STOPPED);
}

#[test]
fn projection_uses_the_same_power_ratio_on_both_channels() {
    for n in [1, HOP - 1, HOP, HOP * 11, HOP * 11 + 71] {
        let mono = signal(n, 555);
        let double: Vec<_> = mono.iter().map(|x| x * 2.).collect();
        let left: Vec<_> = mono.iter().map(|x| x * 3.).collect();
        let voice = [mono.clone(), double.clone()];
        let mut stems = vec![[vec![0.; n], vec![0.; n]]; 4];
        // Only the left estimates have energy. The right residual must
        // still be divided in the same 1:4 power ratio as on the left.
        stems[0][0] = mono.clone();
        stems[1][0] = double.clone();
        fuse([&left, &mono], voice.clone(), &mut stems, &|| true).unwrap();
        assert_eq!(stems[3], voice);
        close(&stems[0][0], &mono);
        close(&stems[1][0], &double);
        close(
            &stems[0][1],
            &mono.iter().map(|x| x * 0.2).collect::<Vec<_>>(),
        );
        close(
            &stems[1][1],
            &mono.iter().map(|x| x * 0.8).collect::<Vec<_>>(),
        );
        close(&stems[2][1], &vec![0.; n]);
    }
}

#[test]
fn silent_estimates_send_all_residual_to_other() {
    let n = 4821;
    let backing = [signal(n, 1), signal(n, 2)];
    let voice = [signal(n, 3), signal(n, 4)];
    let mut stems = vec![[vec![0.; n], vec![0.; n]]; 4];
    fuse(
        [&backing[0], &backing[1]],
        voice.clone(),
        &mut stems,
        &|| true,
    )
    .unwrap();
    assert_eq!(stems[2], backing);
    assert_eq!(stems[3], voice);
    assert!(fuse(
        [&backing[0], &backing[1]],
        stems[3].clone(),
        &mut stems[..3],
        &|| true
    )
    .is_err());
}

/// A deterministic network with different filters for each stereo source.
/// Returning non-additive estimates also exercises the linked correction.
struct TestNet;

impl crate::htdemucs::SegmentNet for TestNet {
    fn separate_segment(
        &self,
        left: &[f32],
        right: &[f32],
    ) -> Result<Vec<crate::htdemucs::Stem>, String> {
        assert_eq!(left.len(), demucs_core::TRAINING_LENGTH);
        assert_eq!(left.len(), right.len());
        Ok(crate::htdemucs::HTDEMUCS
            .stems
            .iter()
            .enumerate()
            .map(|(i, &id)| {
                let gain = (i + 1) as f32 * 0.08;
                crate::htdemucs::Stem {
                    id,
                    left: left.iter().map(|x| x * gain).collect(),
                    right: right.iter().map(|x| x * (0.36 - gain)).collect(),
                }
            })
            .collect())
    }
}

#[test]
fn guarded_rhythm_matches_whole_track_at_every_overlap_and_both_edges() {
    // A final one-frame chunk exercises both the context and the timing
    // of the last overlap. Use a pure side signal for the silent-mid case.
    let n = 2 * demucs_core::CHUNK_STRIDE + 1;
    let l = signal(n, 17);
    let r: Vec<_> = l.iter().map(|x| -x).collect();
    let mix = [l.as_slice(), r.as_slice()];
    let mut progress = Vec::new();
    let rhythm = rhythm(
        &TestNet,
        mix,
        &mut |i, count| progress.push((i, count)),
        &|| true,
    )
    .unwrap();
    assert_eq!(progress, vec![(1, 3), (2, 3), (3, 3)]);
    let mut stems: Vec<[Vec<f32>; 2]> = (0..4)
        .map(|i| {
            let gain = (i + 1) as f32 * 0.08;
            [
                l.iter().map(|x| x * gain).collect(),
                r.iter().map(|x| x * (0.36 - gain)).collect(),
            ]
        })
        .collect();
    fuse(mix, [vec![0.; n], vec![0.; n]], &mut stems, &|| true).unwrap();
    for (actual, expected) in rhythm.iter().flatten().zip(stems.iter().flatten()) {
        close(actual, expected);
    }
}

#[test]
fn rhythm_stops_after_cancellation_and_rejects_invalid_input() {
    let samples = [0.5, -0.2];
    assert!(
        rhythm(&TestNet, [&samples, &samples[..1]], &mut |_, _| {}, &|| {
            true
        })
        .is_err()
    );
    assert!(rhythm(
        &TestNet,
        [&samples, &[0., f32::NAN]],
        &mut |_, _| {},
        &|| true
    )
    .is_err());
    let stop = std::cell::Cell::new(false);
    let result = rhythm(&TestNet, [&samples; 2], &mut |_, _| stop.set(true), &|| {
        !stop.get()
    });
    assert_eq!(result.unwrap_err(), STOPPED);
}

mod progressive_render {
    use super::progressive::{render, WINDOW};
    use super::{close, signal, TestNet, BLOCK, RATE, STOPPED};
    use std::cell::Cell;

    const STRIDE: usize = WINDOW - RATE * 3 / 2;
    const HALF_JOIN: usize = RATE * 3 / 5;

    // Distinct predictions on either side of each join make early publication,
    // a one-sample trim error and accidentally reusing a window observable.
    fn voice(channels: [&[f32]; 2]) -> Result<[Vec<f32>; 2], String> {
        Ok(channels.map(|ch| ch.iter().map(|&x| x * 0.25 + ch[0] * 0.125).collect()))
    }

    #[test]
    fn seeks_change_priority_without_changing_any_published_samples() {
        let n = WINDOW + 4 * STRIDE;
        let l = signal(n, 88);
        let r = signal(n, 43);
        let mix = [l.as_slice(), r.as_slice()];
        let reference =
            render(mix, 0, &|| true, |_, _, _, _| Ok(0), voice, &TestNet, false).unwrap();
        let cut = |i| i * STRIDE + (WINDOW - STRIDE) / 2;
        let f = HALF_JOIN;
        // Check the raised-cosine blend independently of processing order.
        for (src, dst) in mix.into_iter().zip(&reference[2]) {
            let anchor = |i: usize| {
                let start = (i * STRIDE).saturating_sub((BLOCK - WINDOW) / 2);
                src[start.min(n - BLOCK)] as f64
            };
            for i in 1..=4 {
                for (k, j) in (cut(i) - f..cut(i) + f).enumerate() {
                    let phase = std::f64::consts::PI * k as f64 / (2 * f - 1) as f64;
                    let w = 0.5 * (1. - phase.cos());
                    let bias = (1. - w) * anchor(i - 1) + w * anchor(i);
                    let expected = src[j] as f64 * 0.25 + bias * 0.125;
                    assert!(
                        (dst[j] as f64 - expected).abs() < 3e-6,
                        "join {i}, frame {j}"
                    );
                }
            }
        }

        // Middle, last, first, then back to an already rendered middle
        // window. Seek past the end again to wrap to the only gap.
        let middle = n / 2;
        let seeks = [usize::MAX, 0, middle, usize::MAX, 0];
        let spans = [
            cut(2) + f..cut(3) - f,
            cut(4) + f..n,
            0..cut(1) - f,
            cut(3) - f..cut(4) + f,
            cut(1) - f..cut(2) + f,
        ];
        let mut calls = 0;
        let result = render(
            mix,
            middle,
            &|| true,
            |range, parts, step, total| {
                assert_eq!((step, total), (calls + 1, spans.len()));
                assert_eq!(range, spans[calls]);
                calls += 1;
                // Every ready slice must be final on first publication,
                // including both channels of both projected backing stems.
                for (a, b) in parts.iter().flatten().zip(reference.iter().flatten()) {
                    for published in &spans[..calls] {
                        assert!(a[published.clone()] == b[published.clone()]);
                    }
                }
                Ok(seeks[step - 1])
            },
            voice,
            &TestNet,
            false,
        )
        .unwrap();
        assert_eq!(calls, spans.len());
        assert!(result == reference);
    }

    #[test]
    fn reverse_order_covers_single_windows_and_one_sample_tails_exactly_once() {
        for (n, count) in [(WINDOW, 1), (WINDOW + 1, 2), (WINDOW + STRIDE + 1, 3)] {
            let l = signal(n, 18);
            let r = signal(n, 44);
            let mix = [l.as_slice(), r.as_slice()];
            let mut stop = n;
            let mut calls = 0;
            let parts = render(
                mix,
                n - 1,
                &|| true,
                |range, parts, step, total| {
                    calls += 1;
                    assert_eq!((step, total), (calls, count));
                    assert_eq!(range.end, stop);
                    assert!(!range.is_empty());
                    for (source, isolated) in mix.into_iter().zip(&parts[2]) {
                        close(&source[range.clone()], &isolated[range.clone()]);
                    }
                    stop = range.start;
                    Ok(stop.saturating_sub(1))
                },
                |ch| Ok(ch.map(<[f32]>::to_vec)),
                &TestNet,
                false,
            )
            .unwrap();
            assert_eq!((calls, stop), (count, 0));
            for (source, isolated) in mix.into_iter().zip(&parts[2]) {
                close(source, isolated);
            }
            assert!(parts[..2].iter().flatten().flatten().all(|&x| x == 0.));
        }
    }

    #[test]
    fn cue_in_a_join_waits_for_both_windows_and_honors_a_rejected_publication() {
        let x = signal(WINDOW + 2 * STRIDE, 28);
        let cue = (WINDOW + STRIDE) / 2;
        let mut predictions = 0;
        let result = render(
            [&x; 2],
            cue,
            &|| true,
            |range, _, step, count| {
                assert_eq!(count, 3);
                if step == 1 {
                    assert_eq!(range, 0..cue - HALF_JOIN);
                    return Ok(cue);
                }
                assert_eq!(step, 2);
                assert_eq!(range, cue - HALF_JOIN..cue + STRIDE - HALF_JOIN);
                assert!(range.contains(&cue));
                Err("deck replaced".into())
            },
            |ch| {
                predictions += 1;
                voice(ch)
            },
            &TestNet,
            false,
        );
        assert_eq!(result.unwrap_err(), "deck replaced");
        assert_eq!(predictions, 2);
    }

    #[test]
    fn vocal_milestones_precede_readiness_and_can_cancel_before_backing() {
        use super::progressive::{render_watched, Stage};
        let x = signal(WINDOW + 1, 8);
        let mut steps = Vec::new();
        let result = render_watched(
            [&x; 2],
            0,
            &|| true,
            |stage| {
                match stage {
                    Stage::Vocals(i, count) => steps.push((i, count, false)),
                    Stage::Ready(_, _, i, count) => steps.push((i, count, true)),
                    Stage::Loaded => unreachable!(),
                }
                Ok(0)
            },
            voice,
            &TestNet,
            true,
        );
        assert!(result.is_ok());
        assert_eq!(
            steps,
            [(1, 2, false), (1, 2, true), (2, 2, false), (2, 2, true)]
        );
        let active = Cell::new(true);
        let cancelled = render_watched(
            [&x; 2],
            0,
            &|| active.get(),
            |stage| {
                assert!(matches!(stage, Stage::Vocals(1, 2)));
                active.set(false);
                Ok(0)
            },
            voice,
            &TestNet,
            false,
        );
        assert_eq!(cancelled.unwrap_err(), STOPPED);
    }

    #[test]
    fn cancelled_or_invalid_windows_never_publish_stale_audio() {
        let x = signal(WINDOW + 1, 3);
        for mix in [[&x[..WINDOW - 1]; 2], [&x[..], &x[..WINDOW]]] {
            assert!(render(
                mix,
                0,
                &|| true,
                |_, _, _, _| unreachable!(),
                |_| unreachable!(),
                &TestNet,
                false,
            )
            .is_err());
        }
        // Cancel before work, between the two models, after the first
        // publication and at the final callback. No cancelled run succeeds.
        for (start, between, n, expected) in [
            (false, false, WINDOW, (0, 0)),
            (true, true, WINDOW, (1, 0)),
            (true, false, WINDOW + 1, (1, 1)),
            (true, false, WINDOW, (1, 1)),
        ] {
            let active = Cell::new(start);
            let (mut predictions, mut published) = (0, 0);
            let result = render(
                [&x[..n]; 2],
                0,
                &|| active.get(),
                |_, _, _, _| {
                    published += 1;
                    active.set(false);
                    Ok(n - 1)
                },
                |ch| {
                    predictions += 1;
                    active.set(!between);
                    voice(ch)
                },
                &TestNet,
                false,
            );
            assert_eq!(result.unwrap_err(), STOPPED);
            assert_eq!((predictions, published), expected);
        }
    }
}

#[test]
fn broken_backing_cannot_publish_an_instruments_only_window() {
    struct Empty;
    impl crate::htdemucs::SegmentNet for Empty {
        fn separate_segment(
            &self,
            left: &[f32],
            right: &[f32],
        ) -> Result<Vec<crate::htdemucs::Stem>, String> {
            Ok(crate::htdemucs::HTDEMUCS
                .stems
                .iter()
                .map(|&id| crate::htdemucs::Stem {
                    id,
                    left: vec![0.; left.len()],
                    right: vec![0.; right.len()],
                })
                .collect())
        }
    }
    let n = progressive::WINDOW;
    let input = signal(n, 13);
    use crate::htdemucs::SegmentNet;
    // A bad Metal prediction must be caught before the worker decides
    // whether to use the CPU, not just after the fallback opportunity.
    assert!(
        matches!(CheckedGpu(&Empty).separate_segment(&input, &input), Err(e) if e.contains("reconstruction"))
    );
    let mut published = false;
    let result = progressive::render(
        [&input; 2],
        0,
        &|| true,
        |_, _, _, _| {
            published = true;
            Ok(0)
        },
        |ch| Ok([vec![0.; ch[0].len()], vec![0.; ch[0].len()]]),
        &Empty,
        true,
    );
    assert!(
        !published,
        "empty estimates exposed all backing under Instruments"
    );
    assert!(result.is_err());
    let silence = vec![0.; n];
    assert!(rhythm(&Empty, [&silence; 2], &mut |_, _| {}, &|| true).is_ok());
}

#[test]
fn studio_refines_shared_audio_without_gating_voice_or_moving_the_rhythm() {
    // Identical phase and a 1:4 ratio make the exact expected link gain 4/17.
    for n in [1, 257, 2 * SIZE + 197] {
        let clean = [signal(n, 40), signal(n, 52)];
        let backing = clean
            .each_ref()
            .map(|c| c.iter().map(|v| v * 4.).collect::<Vec<_>>());
        let mut voice = clean.clone();
        refine(&mut voice, backing.each_ref().map(Vec::as_slice), &|| true).unwrap();
        for (v, c) in voice.iter().zip(&clean) {
            let expected = c
                .iter()
                .map(|s| s * (1. + (0.15 - 0.8) * 4. / 17.))
                .collect::<Vec<_>>();
            close(v, &expected);
        }
        let zeros = vec![0.; n];
        let mut isolated = clean.clone();
        refine(&mut isolated, [&zeros; 2], &|| true).unwrap();
        assert_eq!(isolated, clean);
        let mut absent = [zeros.clone(), zeros];
        refine(&mut absent, clean.each_ref().map(Vec::as_slice), &|| true).unwrap();
        assert!(absent.iter().flatten().all(|&v| v == 0.));
        assert!(refine(&mut isolated, [&clean[0]; 2], &|| false).is_err());
    }

    let l = signal(progressive::WINDOW, 123);
    let r = signal(progressive::WINDOW, 234);
    let run = |studio| {
        progressive::render(
            [&l, &r],
            0,
            &|| true,
            |_, _, _, _| Ok(0),
            |mix| Ok(mix.map(|ch| ch.iter().map(|v| v * 0.2).collect())),
            &TestNet,
            studio,
        )
        .unwrap()
    };
    let regular = run(false);
    let studio = run(true);
    assert_eq!(regular[..2], studio[..2]);
    assert_ne!(regular[2][0][200], studio[2][0][200]);
}

#[test]
fn all_music_gpu_prediction_is_verified_but_cpu_can_confirm_a_quiet_intro() {
    use crate::htdemucs::SegmentNet;
    struct Piano;
    impl SegmentNet for Piano {
        fn separate_segment(
            &self,
            l: &[f32],
            r: &[f32],
        ) -> Result<Vec<crate::htdemucs::Stem>, String> {
            let mut stems = TestNet.separate_segment(l, r)?;
            for (i, stem) in stems.iter_mut().enumerate() {
                if i == 2 {
                    stem.left.copy_from_slice(l);
                    stem.right.copy_from_slice(r);
                } else {
                    stem.left.fill(0.);
                    stem.right.fill(0.);
                }
            }
            Ok(stems)
        }
    }
    let x = signal(progressive::WINDOW, 7);
    assert!(matches!(CheckedGpu(&Piano).separate_segment(&x,&x), Err(e) if e == CHECK_RHYTHM));
    let verified = rhythm(&Piano, [&x; 2], &mut |_, _| {}, &|| true).unwrap();
    assert!(verified.iter().flatten().flatten().all(|&s| s == 0.));
}

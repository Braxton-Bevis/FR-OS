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

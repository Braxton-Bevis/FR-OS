//! All drawing runs on the window thread. Sample the engine's existing
//! multiresolution analysis, never the music file or audio callback.
use opendj_engine::{Track, WaveformBin};
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};
pub const HEAD: f64 = 0.5;
pub const WIDTH: usize = 1280;
type Rgb = [u8; 3];
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|i| (a[i] as f32 * (1. - t) + b[i] as f32 * t) as u8)
}
fn column(track: &Track, at: f64, step: f64) -> WaveformBin {
    if at < 0. || at >= track.duration {
        return [0; 8];
    }
    let wave = &track.waveform;
    let Some(last) = wave.levels.len().checked_sub(1) else {
        return [0; 8];
    };
    let level = ((wave.bins_per_second * step).log2().floor() as usize)
        .saturating_sub(1)
        .min(last);
    let hz = wave.bins_per_second / (1u64 << level) as f64;
    let start = (at * hz) as usize;
    let end = (((at + step) * hz) as usize).max(start + 1);
    let mut v = [0; 8];
    for bin in wave.levels[level]
        .get(start..end.min(wave.levels[level].len()))
        .unwrap_or_default()
    {
        for (k, val) in bin.iter().enumerate() {
            v[k] = v[k].max(*val)
        }
    }
    v
}
#[derive(Clone, Copy, PartialEq)]
pub enum Strip {
    Main,
    Lane(usize),
    Reference,
    Overview,
}
pub fn draw(
    track: &Track,
    from: f64,
    span: f64,
    kind: Strip,
    bands: bool,
    region: Option<(f64, f64)>,
) -> Image {
    let h: usize = match kind {
        Strip::Main => 278,
        Strip::Lane(count) => {
            if count == 4 {
                62
            } else {
                146
            }
        }
        Strip::Reference => 76,
        Strip::Overview => 48,
    };
    let mut pixels = SharedPixelBuffer::<Rgb8Pixel>::new(WIDTH as u32, h as u32);
    let data = pixels.make_mut_bytes();
    let step = span / WIDTH as f64;
    let compact = kind == Strip::Overview;
    let mid = if compact { h - 2 } else { h / 2 };
    let mut columns = Vec::with_capacity(WIDTH);
    for x in 0..WIDTH {
        let t = from + x as f64 * step;
        let book = track.beat_at(t);
        let tick = !compact
            && track.bpm > 0.
            && t >= 0.
            && t < track.duration
            && track.beat_at(t + step).floor() != book.floor();
        let bar = tick && (book.ceil() as i64).rem_euclid(4) == 0;
        let mut bg = [0, 0, 0];
        if region.is_some_and(|(a, b)| t >= a && t < b) {
            bg = [53, 36, 15]
        }
        // Integrate short transients into the miniature overview only.
        let bin = if compact {
            let mut sum = [0u16; 8];
            for j in -3..=3 {
                let at = (t + j as f64 * step).clamp(0., span - step);
                let b = column(track, at, step);
                for (s, v) in sum.iter_mut().zip(b) {
                    *s += u16::from(v);
                }
            }
            sum.map(|v| (v / 7) as u8)
        } else {
            column(track, t, step)
        };
        let amp = |i: usize| (bin[i] as f32 / 255.).powf(1.45);
        let [lo, m, hi, whole] = [amp(0), amp(1), amp(2), amp(3)];
        let power = if compact {
            whole * 0.84 + amp(7) * 0.16
        } else {
            whole * 0.76 + amp(7) * 0.24
        };
        let peak = (power * h as f32 * (if compact { 0.96 } else { 0.39 })).round() as usize;
        let tone = mix(
            mix(
                [20, 100, 255],
                [12, 231, 235],
                m * m / (m * m + lo * lo + 0.001),
            ),
            [255, 121, 44],
            (hi / (lo * 0.66 + m * 0.5 + 0.02) - 0.27) * 1.6,
        );
        let outer = if kind == Strip::Reference {
            mix(tone, [85, 145, 209], 0.55)
        } else {
            tone
        };
        let inner = mix(outer, [185, 249, 255], 0.28);
        let strength = (amp(7) / (whole + 0.01)).min(0.94);
        columns.push((bg, bar, tick, peak, outer, inner, strength, lo, m, hi));
    }
    // Each scrolling strip is symmetric. Reuse the upper pixels below
    // the center line. The overview has a baseline and uses the full pass.
    for y in 0..=mid {
        let dy = y.abs_diff(mid);
        for (x, &(bg, bar, tick, peak, outer, inner, strength, lo, m, hi)) in
            columns.iter().enumerate()
        {
            let r = dy as f32 / peak.max(1) as f32;
            let rgb = if dy < peak {
                if bands {
                    let level = r * lo.max(m).max(hi);
                    if level < hi * 0.75 {
                        [255, 246, 223]
                    } else if level < m * 0.9 {
                        [241, 157, 45]
                    } else {
                        [22, 103, 242]
                    }
                } else if r < strength * 0.47 {
                    inner
                } else if r < strength {
                    outer
                } else {
                    mix(outer, [6, 15, 41], 0.29)
                }
            } else if dy == 0 {
                [48, 73, 97]
            } else if tick && (y < 13.min(h / 10) || y + 13.min(h / 10) >= h) {
                if bar {
                    [255, 49, 54]
                } else {
                    [204, 207, 211]
                }
            } else {
                bg
            };
            let offset = (y * WIDTH + x) * 3;
            data[offset..offset + 3].copy_from_slice(&rgb);
        }
    }
    if !compact {
        let stride = WIDTH * 3;
        for y in mid + 1..h {
            let src = (2 * mid - y) * stride;
            data.copy_within(src..src + stride, y * stride);
        }
    }
    Image::from_rgb8(pixels)
}
// A baseline waveform aggregated from actual analysis bins. Keep the
// thumbnail CPU buffer small enough to ship from the library worker.
pub fn thumbnail(track: &Track) -> Vec<u8> {
    let mut out = vec![0; 210 * 44 * 3];
    let step = track.duration / 210.;
    for x in 0..210 {
        let mut bands = [0f32; 4];
        for j in 0..8 {
            let bin = column(track, (x as f64 + j as f64 / 8.) * step, step / 8.);
            for (v, b) in bands.iter_mut().zip(bin) {
                *v += b as f32 / (255. * 8.);
            }
        }
        let [lo, mid, hi, peak] = bands;
        let h = (peak.powf(1.4) * 44.).round() as usize;
        let max = lo.max(mid).max(hi);
        for y in 0..h.min(44) {
            let v = y as f32 * max / h as f32;
            let c = if v < lo * 0.69 {
                [11, 92, 232]
            } else if v < mid.max(lo * 0.87) {
                [245, 152, 29]
            } else {
                [255, 250, 231]
            };
            let p = ((43 - y) * 210 + x) * 3;
            out[p..p + 3].copy_from_slice(&c);
        }
    }
    out
}
// Original procedural sleeves for the bundled test recordings.
pub fn sleeve(n: usize) -> Image {
    let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(256, 256);
    for (i, p) in buf
        .make_mut_bytes()
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .enumerate()
    {
        let x = (i % 256) as f32 - 128.;
        let y = (i / 256) as f32 - 128.;
        let rad = (x * x + y * y).sqrt();
        let c = if n == 0 {
            let bg = mix([10, 10, 43], [31, 136, 196], (y + 128.) / 225.);
            if rad < 87. && y < 33. {
                mix([255, 86, 62], [255, 212, 143], (y + 80.) / 120.)
            } else if y > 5. + (x * 0.04).cos() * 15. {
                let wave =
                    (y + 13. * (x * 0.039 + y * 0.03).sin() + x * x * 0.0015).rem_euclid(10.);
                if wave < 2. {
                    [42, 224, 244]
                } else {
                    [9, 22, 58]
                }
            } else {
                bg
            }
        } else if n >= 2 {
            let hue = [
                [255, 83, 106],
                [47, 211, 196],
                [253, 151, 25],
                [150, 118, 255],
                [221, 250, 46],
                [44, 141, 255],
                [255, 190, 83],
                [216, 65, 163],
                [246, 82, 30],
                [138, 247, 248],
            ][(n - 2) % 10];
            let angle = n as f32 * 0.83;
            let a = x * angle.cos() + y * angle.sin();
            let b = y * angle.cos() - x * angle.sin();
            let d = match n % 4 {
                0 => a.abs() + b.abs(),
                1 => (a - 38.).hypot(b),
                2 => a + (b * 0.046).sin() * 20.,
                _ => a.abs().max(b.abs()),
            };
            let t = (d / 39.).rem_euclid(1.);
            if rad < 19. {
                [242, 240, 235]
            } else if t < 0.16 {
                mix(hue, [255, 255, 255], 0.6)
            } else {
                mix([9, 11, 31], hue, t * t)
            }
        } else {
            let d = (x * 0.86 + y * 0.5).abs().max((y * 0.86 - x * 0.5).abs());
            let v = (d + rad * 0.25).rem_euclid(14.);
            if v < 5. && d < 104. {
                mix([255, 65, 120], [255, 180, 39], (x + 100.) / 190.)
            } else if rad < 41. {
                [255, 177, 65]
            } else {
                mix([24, 4, 30], [91, 25, 88], rad / 160.)
            }
        };
        p.copy_from_slice(&c);
    }
    Image::from_rgb8(buf)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clamps_out_of_range() {
        let t = Track::streamed("test", "a", "b", "c");
        assert_eq!(column(&t, -0.5, 0.01), [0; 8]);
        assert_eq!(column(&t, 120., 0.01), [0; 8]);
    }
}

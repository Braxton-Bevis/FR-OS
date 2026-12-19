//! Deck waveforms for controller scripts.
//!
//! Some controllers draw the track on their own screens: the DDJ-FLX10's
//! jog wheels show a scrolling waveform. Mixxx scripts can't reach the
//! waveform, so mappings that wanted it had to read Mixxx's analysis files
//! from a separate program. Here the app tells this crate where to find
//! each deck's waveform ([`set_source`]), and scripts ask for it with
//! `engine.getWaveform(group, perSecond)`; likewise the track's cover art
//! ([`set_cover_source`], `engine.getCoverArt(group, size)`).

use std::sync::{Arc, RwLock};

/// One slice of a deck's waveform: the peak of the low, mid and high bands
/// and of the whole signal, each 0 to 255 on a square-root scale.
pub type Slice = [u8; 4];

/// Gives the waveform of the track on a deck (0 for deck 1), `per_second`
/// slices a second: empty with no track loaded or before its analysis has
/// started.
pub type Source = Arc<dyn Fn(usize, f64) -> Vec<Slice> + Send + Sync>;

static SOURCE: RwLock<Option<Source>> = RwLock::new(None);

/// Where scripts' `engine.getWaveform` reads from; set once by the app.
pub fn set_source(source: Option<Source>) {
    *SOURCE.write().unwrap() = source;
}

/// The bytes `engine.getWaveform` gives for `group` ("[Channel2]"): four a
/// slice, empty for a group that isn't a deck.
pub(crate) fn for_group(group: &str, per_second: f64) -> Vec<u8> {
    let deck = deck_of(group);
    let (Some(deck), true) = (deck, per_second.is_finite() && per_second > 0.0) else {
        return Vec::new();
    };
    let source = SOURCE.read().unwrap().clone();
    source
        .map_or_else(Vec::new, |s| s(deck - 1, per_second.min(10_000.0)))
        .concat()
}

/// Gives the cover art of the track on a deck (0 for deck 1) as a JPEG
/// about `size` pixels square: empty with no track or no art.
pub type CoverSource = Arc<dyn Fn(usize, u32) -> Vec<u8> + Send + Sync>;

static COVER_SOURCE: RwLock<Option<CoverSource>> = RwLock::new(None);

/// Where scripts' `engine.getCoverArt` reads from; set once by the app.
pub fn set_cover_source(source: Option<CoverSource>) {
    *COVER_SOURCE.write().unwrap() = source;
}

/// The deck number (from 1) of `group` ("[Channel2]"), if it is a deck.
fn deck_of(group: &str) -> Option<usize> {
    group
        .strip_prefix("[Channel")
        .and_then(|r| r.strip_suffix(']'))
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|&n| n >= 1)
}

/// The JPEG `engine.getCoverArt` gives for `group`, `size` pixels square
/// (16 to 480): empty for a group that isn't a deck, or a track without art.
pub(crate) fn cover_for_group(group: &str, size: f64) -> Vec<u8> {
    let Some(deck) = deck_of(group) else {
        return Vec::new();
    };
    let size = if size.is_finite() {
        size.clamp(16.0, 480.0) as u32
    } else {
        240
    };
    let source = COVER_SOURCE.read().unwrap().clone();
    source.map_or_else(Vec::new, |s| s(deck - 1, size))
}

/// Centre-crop a decoded deck cover to the round display's square JPEG.
/// Never send an oversized or malformed bitmap to a controller.
pub fn square_cover(rgba: &[u8], width: u32, height: u32, size: u32) -> Vec<u8> {
    use image::{imageops, ImageBuffer, Rgba};
    let side = width.min(height);
    if side == 0 || !(1..=480).contains(&size) {
        return Vec::new();
    }
    let Some(img) = ImageBuffer::<Rgba<u8>, _>::from_raw(width, height, rgba) else {
        return Vec::new();
    };
    let crop = imageops::crop_imm(&img, (width - side) / 2, (height - side) / 2, side, side);
    let small = imageops::resize(&*crop, size, size, imageops::FilterType::Triangle);
    let rgb = image::DynamicImage::ImageRgba8(small).to_rgb8();
    let mut bytes = Vec::new();
    // One 119-byte first block and at most 254 continuations. Avoid
    // truncation or wrapping the one-byte packet count on detailed art.
    for quality in [75, 55, 35, 20] {
        bytes.clear();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality);
        if rgb.write_with_encoder(encoder).is_err() {
            return Vec::new();
        }
        if bytes.len() <= 119 + 254 * 122 {
            return bytes;
        }
    }
    Vec::new()
}

/// A waveform summary's finest level, `rate` bins a second, each the peak of
/// the low, mid, high bands and whole signal followed by their RMS (the
/// engine's `WaveformBin`), resampled to `per_second` slices a second, each
/// the loudest peak of its part.
pub fn resample(finest: &[[u8; 8]], rate: f64, per_second: f64) -> Vec<Slice> {
    if finest.is_empty() || !(rate > 0.0 && per_second > 0.0) {
        return Vec::new();
    }
    let seconds = finest.len() as f64 / rate;
    let n = (seconds * per_second).floor() as usize;
    (0..n)
        .map(|i| {
            let from = ((i as f64 / per_second) * rate) as usize;
            let to = ((((i + 1) as f64 / per_second) * rate) as usize).max(from + 1);
            let part = &finest[from.min(finest.len() - 1)..to.min(finest.len())];
            std::array::from_fn(|k| part.iter().map(|b| b[k]).max().unwrap_or(0))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resamples_to_the_loudest_peak_of_each_part() {
        // 1000 bins a second, two seconds: quiet, with one loud bin.
        let mut finest = vec![[10, 20, 30, 40, 1, 2, 3, 4]; 2000];
        finest[1500] = [200, 0, 0, 210, 0, 0, 0, 0];
        let w = resample(&finest, 1000.0, 150.0);
        assert_eq!(w.len(), 300);
        assert_eq!(w[0], [10, 20, 30, 40]);
        // Second 1.5 lands in slice 225.
        assert_eq!(w[225], [200, 20, 30, 210]);
        assert_eq!(w[226], [10, 20, 30, 40]);
        assert!(resample(&[], 1000.0, 150.0).is_empty());
    }

    #[test]
    fn scripts_get_four_bytes_a_slice_by_deck() {
        set_source(Some(Arc::new(|deck, per_second| {
            vec![[deck as u8, 1, 2, 3]; per_second as usize]
        })));
        assert_eq!(for_group("[Channel2]", 2.0), vec![1, 1, 2, 3, 1, 1, 2, 3]);
        assert!(for_group("[Master]", 2.0).is_empty());
        assert!(for_group("[Channel0]", 2.0).is_empty());
        assert!(for_group("[Channel1]", f64::NAN).is_empty());
        set_source(None);
        assert!(for_group("[Channel1]", 2.0).is_empty());
    }

    #[test]
    fn flx10_jog_art_is_a_center_crop_and_invalid_sizes_are_silent() {
        let pixels = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255];
        let image = image::load_from_memory(&square_cover(&pixels, 3, 1, 240))
            .unwrap()
            .to_rgb8();
        assert_eq!(image.dimensions(), (240, 240));
        assert!(image.get_pixel(0, 0)[1] > 245);
        assert!(square_cover(&[], 1, 1, 240).is_empty());
        assert!(square_cover(&pixels, 3, 1, 0).is_empty());
        assert!(square_cover(&pixels, 3, 1, u32::MAX).is_empty());
    }

    #[test]
    fn scripts_get_the_cover_by_deck_and_size() {
        set_cover_source(Some(Arc::new(|deck, size| vec![deck as u8, size as u8])));
        assert_eq!(cover_for_group("[Channel3]", 100.0), vec![2, 100]);
        assert_eq!(cover_for_group("[Channel1]", 9999.0), vec![0, 224]);
        assert!(cover_for_group("[Master]", 100.0).is_empty());
        set_cover_source(None);
        assert!(cover_for_group("[Channel1]", 100.0).is_empty());
    }
}

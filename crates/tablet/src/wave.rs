//! Waveforms drawn on the CPU into images: the whole track once, and a few
//! seconds around the play position every frame.
//!
//! The default three-band style uses the AZ playback screen's overlapping
//! profiles and flat colours. RGB, alternate band palettes and Mono use
//! the desktop's shader conventions (`crates/waveform/src/waveform.wgsl`).

use opendj_engine::{Track, Waveform};
use slint::{Rgba8Pixel, SharedPixelBuffer};
use std::sync::{Arc, Weak};

/// Slint supplies black or the active loop's orange behind the waveform.
/// The same raster is reusable while a paused deck's loop changes.
const CLEAR: Rgba8Pixel = Rgba8Pixel {
    r: 0,
    g: 0,
    b: 0,
    a: 0,
};
const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

/// RGB's palettes, as low, mid and high (`RGB_PALETTES`): deep red, amber
/// and ice blue; and red, green and blue.
const RGB_PALETTES: [[[f32; 3]; 3]; 3] = [
    [rgb(0xC8372D), rgb(0xF0A830), rgb(0xB4E4FF)],
    [rgb(0xE8322A), rgb(0x3CD25A), rgb(0x3C82FF)],
    [rgb(0x245AFF), rgb(0x00DABC), rgb(0xFF53D0)],
];
/// Classic uses blue / amber / white in the address and browser. On the
/// scrolling display the intersections carry two additional colours.
const BAND_PALETTE: [[f32; 3]; 3] = [rgb(0x0055E1), rgb(0xFFA600), WHITE];
const AMBER_OVER_BLUE: [f32; 3] = rgb(0xB4690A);
const CREAM: [f32; 3] = rgb(0xF5EBD7);
const BAND_PALETTES: [[[f32; 3]; 3]; 3] = [
    BAND_PALETTE,
    [rgb(0xE8322A), rgb(0x3CD25A), rgb(0x3C82FF)],
    [rgb(0x1752ee), rgb(0x00dee5), WHITE],
];
const MONO_TINTS: [[f32; 3]; 3] = [rgb(0xB69CFF), rgb(0x0082ff), rgb(0xc9d5e2)];

/// The analyser's lift of the low, mid and high levels.
const BAND_LIFT: [f32; 3] = [1.0, 1.4, 2.0];
/// How much of the highs' peak the overview's outline keeps.
const HIGH_SHELF: f32 = 0.12;
/// How dark a shape's edges are next to its centre line.
const EDGE_SHADE: f32 = 0.62;
/// How far RGB's bass lightens towards white on the centre line.
const BASS_GLARE: f32 = 0.32;
/// The large waveforms' tallest peak, as a share of their room.
const WAVE_TOP: f32 = 0.83;
/// How much more the lows count than the mids in RGB's colour mix.
const LOW_WEIGHT: f32 = 1.6;
/// RGB on the large waveforms: below QUIET_FROM a slice is grey, above
/// QUIET_TO in full colour.
const QUIET_FROM: f32 = 0.02;
const QUIET_TO: f32 = 0.3;
const QUIET_GREY: [f32; 3] = [0.58, 0.58, 0.60];
/// How white the start of a hit on all three bands turns, where the level
/// jumps ATTACK_RISE times against ATTACK_BACK ms before.
const ATTACK_WHITE: f32 = 0.75;
const ATTACK_RISE: [f32; 2] = [1.6, 2.6];
const ATTACK_BACK: [f64; 2] = [60.0, 15.0];
/// 3-Band: the mids and highs against the lows, and how much darker the
/// mid colour is where they overlap.
const BAND_MID: f32 = 1.43;
const BAND_HIGH: f32 = 0.40;
const BAND_BOTH: [f32; 3] = [1.0, 1.0, 1.0];
/// Downbeat ticks on the top and bottom of the detail view.
const DOWNBEAT: [f32; 3] = [1., 0., 0.];

const fn rgb(hex: u32) -> [f32; 3] {
    [
        ((hex >> 16) & 0xFF) as f32 / 255.0,
        ((hex >> 8) & 0xFF) as f32 / 255.0,
        (hex & 0xFF) as f32 / 255.0,
    ]
}

/// How the waveforms look, as the desktop's Wave panel STYLE and COLOR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// One shape coloured by the balance of the bands.
    Rgb,
    /// Low, mid and high as stacked shapes.
    #[default]
    Bands,
    /// One tint, dim where the lows lead, near white where the highs do.
    Mono,
    /// Deck-only view of separated audio. Never persisted as a global palette.
    Stems,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub style: Style,
    /// Colour choice within the selected style. Zero preserves the legacy default.
    pub palette: usize,
}

impl Look {
    fn colours(&self) -> [[f32; 3]; 3] {
        match self.style {
            Style::Bands => BAND_PALETTES[self.palette.min(2)],
            Style::Mono => {
                let tint = MONO_TINTS[self.palette.min(2)];
                [scale(tint, 0.55), tint, mix(tint, WHITE, 0.85)]
            }
            _ => RGB_PALETTES[self.palette.min(RGB_PALETTES.len() - 1)],
        }
    }
}

impl Look {
    /// Three ink levels for the compact browser preview.
    pub fn preview(self) -> [[u8; 4]; 3] {
        self.colours().map(|c| {
            let p = pixel(c);
            [p.r, p.g, p.b, 255]
        })
    }

    /// The look picked last time, from the config folder, defaulting to three bands.
    pub fn saved() -> Self {
        let text = look_file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .unwrap_or_default();
        Self::parse(&text)
    }

    /// Keeps the look for next time.
    pub fn save(&self) {
        let Some(file) = look_file() else {
            return;
        };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&file, self.to_text()) {
            eprintln!("can't save the waveform look: {e}");
        }
    }

    /// "rgb 0", "bands", "mono".
    fn to_text(self) -> String {
        match self.style {
            Style::Rgb => format!("rgb {}", self.palette),
            Style::Bands | Style::Stems => format!("bands {}", self.palette),
            Style::Mono => format!("mono {}", self.palette),
        }
    }

    fn parse(text: &str) -> Self {
        let mut words = text.split_whitespace();
        let style = match words.next() {
            Some("rgb") => Style::Rgb,
            Some("mono") => Style::Mono,
            _ => Style::Bands,
        };
        let palette = words
            .next()
            .and_then(|p| p.parse().ok())
            .filter(|&p: &usize| p < RGB_PALETTES.len())
            .unwrap_or(0);
        Self { style, palette }
    }

    /// The look from the Wave menu's picks: style 0 RGB, 1 3-Band, 2 Mono.
    pub fn from_picks(style: i32, palette: i32) -> Self {
        Self {
            style: match style {
                1 => Style::Bands,
                2 => Style::Mono,
                _ => Style::Rgb,
            },
            palette: (palette.max(0) as usize).min(RGB_PALETTES.len() - 1),
        }
    }

    /// The Wave menu's picks for this look.
    pub fn picks(&self) -> (i32, i32) {
        let style = match self.style {
            Style::Rgb => 0,
            Style::Bands | Style::Stems => 1,
            Style::Mono => 2,
        };
        (style, self.palette as i32)
    }
}

fn look_file() -> Option<std::path::PathBuf> {
    Some(
        opendj_engine::paths::config_base()?
            .join(opendj_engine::paths::app_folder_name())
            .join("tablet-waveform.txt"),
    )
}

/// One column's audio, as linear levels: the peaks of the low, mid and
/// high bands and the whole signal, then their RMS.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Slice {
    peak: [f32; 4],
    rms: [f32; 4],
}

/// A stored level (a square root, 0..255) as a linear level.
fn level(b: u8) -> f32 {
    let v = b as f32 / 255.0;
    v * v
}

fn load(bins: &[[u8; 8]], i: i64) -> Slice {
    match usize::try_from(i).ok().and_then(|i| bins.get(i)) {
        Some(b) => Slice {
            peak: std::array::from_fn(|k| level(b[k])),
            rms: std::array::from_fn(|k| level(b[4 + k])),
        },
        None => Slice::default(),
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

fn scale(c: [f32; 3], k: f32) -> [f32; 3] {
    c.map(|v| v * k)
}

fn vmax(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2])
}

/// The slices of level `lvl` under finest slices `a..b`, weighted by how
/// much of each the range covers (`sample_level`).
fn sample_level(w: &Waveform, lvl: usize, a: f64, b: f64) -> Slice {
    let Some(bins) = w.levels.get(lvl) else {
        return Slice::default();
    };
    let s = (1u64 << lvl) as f64;
    let (la, lb) = (a / s, b / s);
    let first = la.floor() as i64;
    let last = ((lb.ceil() as i64) - 1).min(first + 63);
    let mut out = Slice::default();
    let mut power = [0.0f32; 4];
    let mut total = 0.0f32;
    for i in first..=last {
        let cover = (lb.min((i + 1) as f64) - la.max(i as f64)).clamp(0.0, 1.0) as f32;
        let sl = load(bins, i);
        let keep = smoothstep(0.0, 0.5, cover);
        for (peak, p) in out.peak.iter_mut().zip(sl.peak) {
            *peak = peak.max(p * keep);
        }
        for (pw, r) in power.iter_mut().zip(sl.rms) {
            *pw += r * r * cover;
        }
        total += cover;
    }
    out.rms = power.map(|p| (p / total.max(1e-6)).sqrt());
    out
}

/// The audio under finest slices `a..b` (`sample_range`).
fn sample_range(w: &Waveform, a: f64, b: f64) -> Slice {
    let width = b - a;
    if width <= 1.0 {
        // Closer than a slice a pixel: between slice centres.
        let c = (a + b) * 0.5 - 0.5;
        let i = c.floor();
        let t = (c - i) as f32;
        let Some(bins) = w.levels.first() else {
            return Slice::default();
        };
        let (s0, s1) = (load(bins, i as i64), load(bins, i as i64 + 1));
        return Slice {
            peak: std::array::from_fn(|k| s0.peak[k] + (s1.peak[k] - s0.peak[k]) * t),
            rms: std::array::from_fn(|k| s0.rms[k] + (s1.rms[k] - s0.rms[k]) * t),
        };
    }
    let lvl = (width.log2().floor() as usize).min(w.levels.len().saturating_sub(1));
    sample_level(w, lvl, a, b)
}

/// Display height for a linear level, a gentle curve (`height`).
fn height(v: f32) -> f32 {
    (v.powf(0.8) * 0.94).clamp(0.0, 1.0)
}

/// Each band's peak without the analyser's lift.
fn band_peaks(s: &Slice) -> [f32; 3] {
    std::array::from_fn(|k| s.peak[k] / BAND_LIFT[k])
}

/// The overview's outline: the peak, with the highs held to HIGH_SHELF.
fn overview_peak(s: &Slice) -> f32 {
    let b = band_peaks(s);
    let shelf = (b[0] + b[1] + HIGH_SHELF * b[2]) / (b[0] + b[1] + b[2]).max(1e-5);
    (s.peak[3] * shelf * 0.95).clamp(0.0, 1.0)
}

/// The RMS body, doubled, never past the peaks.
fn body(rms: f32, peak: f32) -> f32 {
    (rms * 2.0).min(peak)
}

/// How tall the large waveforms draw a slice, 0..1: squashed zoomed out,
/// its true loudness zoomed in (`close` 1).
fn shape(s: &Slice, close: f32) -> f32 {
    let squashed = height(body(s.rms[3], s.peak[3]));
    let loud = ((s.peak[3] * s.peak[3]).powf(0.85) * 0.94).clamp(0.0, 1.0);
    squashed + (loud - squashed) * close
}

/// 0 zoomed out, 1 once a pixel covers a slice or less.
fn close_zoom(bins_per_pixel: f64) -> f32 {
    1.0 - smoothstep(1.0, 4.0, bins_per_pixel as f32)
}

/// The colour from the balance of the bands (`band_color`).
fn band_colour(s: &Slice, pal: &[[f32; 3]; 3]) -> [f32; 3] {
    let weight = [LOW_WEIGHT, 1.0, 1.0];
    let w: [f32; 3] =
        std::array::from_fn(|k| s.rms[k] * s.rms[k] / BAND_LIFT[k] * weight[k] + 1e-5);
    let sum = w[0] + w[1] + w[2];
    let c: [f32; 3] =
        std::array::from_fn(|k| (w[0] * pal[0][k] + w[1] * pal[1][k] + w[2] * pal[2][k]) / sum);
    let v = (w[0] * vmax(pal[0]) + w[1] * vmax(pal[1]) + w[2] * vmax(pal[2])) / sum;
    scale(c, v / vmax(c).max(0.35))
}

/// RGB on the large waveforms: white at the start of a hit on all three
/// bands, grey as the sound dies away (`rgb_live_color`). `before` is the
/// audio ATTACK_BACK before.
fn rgb_live_colour(s: &Slice, before: &Slice, pal: &[[f32; 3]; 3]) -> [f32; 3] {
    let w: [f32; 3] = std::array::from_fn(|k| s.rms[k] * s.rms[k] / BAND_LIFT[k] + 1e-5);
    let sum = w[0] + w[1] + w[2];
    let spread = 3.0 * (w[0].min(w[1]).min(w[2]) / sum);
    let loud = smoothstep(QUIET_FROM, QUIET_TO, s.peak[3]);
    let rise = s.peak[3] / before.peak[3].max(0.01);
    let attack = smoothstep(ATTACK_RISE[0], ATTACK_RISE[1], rise);
    let c = mix(
        band_colour(s, pal),
        WHITE,
        ATTACK_WHITE * smoothstep(0.15, 0.55, spread) * attack * loud,
    );
    mix(QUIET_GREY, c, loud)
}

/// Mono: the tint, dim where the lows lead, near white where the highs do.
fn mono_colour(s: &Slice, palette: &[[f32; 3]; 3]) -> [f32; 3] {
    let tone = ((s.rms[1] * 0.6 + s.rms[2] * 1.6) / s.rms[3].max(0.05)).clamp(0.0, 1.0);
    mix(palette[0], palette[2], tone)
}

/// RGB's glare: the bass's share of the slice.
fn bass_glare(s: &Slice) -> f32 {
    let w: [f32; 3] = std::array::from_fn(|k| s.rms[k] * s.rms[k] / BAND_LIFT[k] + 1e-5);
    BASS_GLARE * w[0] / (w[0] + w[1] + w[2])
}

/// Lightest on the centre line, EDGE_SHADE at the edge; `t` 0 to 1.
fn edge_shade(t: f32) -> f32 {
    let c = 0.5 + 0.5 * (std::f32::consts::PI * t.clamp(0.0, 1.0)).cos();
    EDGE_SHADE + (1.0 - EDGE_SHADE) * c
}

fn shaded(ink: [f32; 3], t: f32, glare: f32) -> [f32; 3] {
    let c = 0.5 + 0.5 * (std::f32::consts::PI * t.clamp(0.0, 1.0)).cos();
    mix(scale(ink, edge_shade(t)), WHITE, glare * c)
}

/// Coverage of a pixel `d` from the centre by a shape reaching `edge`.
fn fill(edge: f32, d: f32) -> f32 {
    (edge - d + 0.5).clamp(0.0, 1.0)
}

// Drums, bass, instruments, vocals in StemUi button colours. The lighter
// tint picks out attacks and the darker tint separates adjacent parts.
const STEM_BASE: [[f32; 3]; 4] = [rgb(0x329bff), rgb(0xf355c6), rgb(0xff594b), rgb(0x36e69b)];
const STEM_SHADOW: [[f32; 3]; 4] = [rgb(0x2b23aa), rgb(0x5d10ab), rgb(0xb31114), rgb(0x007075)];
const STEM_LIGHT: [[f32; 3]; 4] = [rgb(0x83eaff), rgb(0xff9cee), rgb(0xffdb4c), rgb(0xb4ffe1)];

#[derive(Clone, Copy, Default)]
struct StemInk {
    inner: f32,
    edge: f32,
    body: [f32; 3],
    light: [f32; 3],
}

/// One common vertical scale even when a part is muted. Local peak power
/// sets each part's thickness. The other four bin values summarize the
/// power of those peaks when zoomed out. A rise over the preceding audio
/// brightens the attack. A silent part contributes neither height nor light.
fn stem_ink(s: &Slice, before: &Slice, overview: bool) -> [StemInk; 4] {
    let mut levels = [0.; 4];
    let mut energy = 0.;
    let mut layers = [StemInk::default(); 4];
    for (i, level) in levels.iter_mut().enumerate() {
        let peak = s.peak[i];
        if peak <= 0. {
            continue;
        }
        let body = if s.rms[i] > 0. {
            s.rms[i].min(peak)
        } else {
            peak
        };
        let rise = smoothstep(0., 0.7, (peak - before.peak[i]) / peak);
        let crest = smoothstep(0.1, 0.65, 1. - body / peak);
        let flash = (rise + 0.55 * crest).min(1.);
        *level = (0.72 * peak + 0.28 * body) * (1. + 0.22 * rise);
        energy += *level * *level;
        layers[i].body = mix(STEM_SHADOW[i], STEM_BASE[i], 0.20 + 0.38 * flash);
        layers[i].light = mix(STEM_BASE[i], STEM_LIGHT[i], 0.55 + 0.45 * flash);
    }
    // Soft knee, leaving room for the beat grid on heavily limited tracks.
    let drive = if overview { 2.6 } else { 2.05 };
    let height = drive * energy.sqrt() / (1. + drive * drive * energy).sqrt();
    let mut edge = 0.;
    for i in (0..4).rev() {
        if levels[i] > 0. {
            layers[i].inner = edge;
            edge += height * levels[i] * levels[i] / energy;
            layers[i].edge = edge;
        }
    }
    layers
}

/// What one column draws.
enum Ink {
    Shape {
        reach: f32,
        colour: [f32; 3],
        glare: f32,
    },
    Layers([(f32, [f32; 3]); 4]),
}

/// The ink of slice `s` in `look`. `overview` for the whole-track view
/// (the peak outline, no grey fade or attacks); `before` the audio just
/// before, for RGB's attacks.
fn ink(s: &Slice, before: &Slice, look: Look, overview: bool, close: f32) -> Ink {
    let pal = look.colours();
    let reach = if overview {
        overview_peak(s)
    } else {
        shape(s, close)
    };
    match look.style {
        Style::Stems => {
            let layers = stem_ink(s, before, overview);
            Ink::Layers(std::array::from_fn(|i| (layers[i].edge, STEM_BASE[i])))
        }
        Style::Rgb => Ink::Shape {
            reach,
            colour: if overview {
                band_colour(s, &pal)
            } else {
                rgb_live_colour(s, before, &pal)
            },
            glare: bass_glare(s),
        },
        Style::Mono => Ink::Shape {
            reach,
            colour: mono_colour(s, &pal),
            glare: 0.0,
        },
        Style::Bands if overview => {
            // The outline split between the bands by their peaks.
            let mut b = band_peaks(s).map(f32::sqrt);
            if look.palette == 0 {
                // The address emphasises the low-frequency foundation,
                // leaving a narrow amber strip under the white peaks.
                b[0] *= 1.55;
                b[1] *= 0.82;
            }
            let sum = (b[0] + b[1] + b[2]).max(1e-5);
            Ink::Layers([
                (reach, pal[2]),
                (reach * (b[0] + b[1]) / sum, pal[1]),
                (reach * b[0] / sum, pal[0]),
                (0., pal[0]),
            ])
        }
        Style::Bands => {
            let low = height(body(s.rms[0], s.peak[0]));
            let mid = height(body(s.rms[1], s.peak[1]) * BAND_MID).sqrt();
            let high = height(body(s.rms[2], s.peak[2]) * BAND_HIGH);
            let back = if low > mid { pal[0] } else { pal[1] };
            let both: [f32; 3] = std::array::from_fn(|k| pal[1][k] * BAND_BOTH[k]);
            Ink::Layers([
                (low.max(mid), back),
                (low.min(mid), both),
                (high, pal[2]),
                (0., pal[2]),
            ])
        }
    }
}

fn pixel(c: [f32; 3]) -> Rgba8Pixel {
    let to = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgba8Pixel {
        r: to(c[0]),
        g: to(c[1]),
        b: to(c[2]),
        a: 0xff,
    }
}

fn unpixel(p: Rgba8Pixel) -> [f32; 3] {
    [p.r as f32 / 255.0, p.g as f32 / 255.0, p.b as f32 / 255.0]
}

fn blend(p: &mut Rgba8Pixel, c: [f32; 3], a: f32) {
    if a >= 1.0 {
        *p = pixel(c);
    } else if a > 0.0 {
        // Image::from_rgba8 expects straight alpha. Keep grid ticks and
        // antialiased wave edges clean on either background.
        let opacity = a + (1.0 - a) * (p.a as f32 / 255.0);
        *p = pixel(mix(unpixel(*p), c, a / opacity));
        p.a = (opacity * 255.0).round() as u8;
    }
}

fn blank(width: u32, height: u32) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut buffer = SharedPixelBuffer::new(width.max(1), height.max(1));
    buffer.make_mut_slice().fill(CLEAR);
    buffer
}

/// Draw three independent envelopes. Tall kicks expose the blue flanks,
/// exposed mids are bright amber, and a treble attack can pass through both
/// bodies into white. The 20 ms lookback bridges bass zero crossings. It is
/// measured in source time so reversed scroll and seek paint the same pixels.
fn classic_column(
    pixels: &mut [Rgba8Pixel],
    width: u32,
    height_px: u32,
    x: u32,
    span: f32,
    s: &Slice,
    recent: &Slice,
) {
    let level = |i: usize| 0.75 * s.peak[i] + 0.25 * body(s.rms[i], s.peak[i]);
    let low = height(level(0).max(0.87 * recent.peak[0]) * 1.06) * span;
    let mid = height(level(1).max(0.54 * recent.peak[1]) * 0.80) * span;
    let bright = smoothstep(0.18, 0.74, s.peak[2]);
    let high = height(level(2) * (0.38 + 0.70 * bright)) * span;
    let outer = low.max(mid);
    let [blue, amber, white] = BAND_PALETTE;
    let layers = [
        (high, white),
        (outer, if low > mid { blue } else { amber }),
        (low.min(mid), AMBER_OVER_BLUE),
        (high.min(outer), CREAM),
    ];
    let center = height_px / 2;
    let offset = 0.5 * (height_px % 2) as f32;
    let limit = height_px.div_ceil(2).saturating_sub(tick_length(height_px));
    let length = ((high.max(outer) + offset).ceil() as u32).min(limit);
    for i in 0..length {
        let d = i as f32 + 0.5 - offset;
        let mut p = CLEAR;
        for (edge, colour) in layers {
            let coverage = if d == 0. { 2. * edge } else { fill(edge, d) };
            blend(&mut p, colour, coverage);
        }
        let y = center + i;
        pixels[(y * width + x) as usize] = p;
        pixels[((height_px - 1 - y) * width + x) as usize] = p;
    }
}

fn tick_length(height: u32) -> u32 {
    (height / 14).clamp(1, 15)
}

/// Draw the same antialiased profile above and below the centre. Thin
/// ridges and spill fall off in pixels, so zooming preserves sharp attacks.
fn stem_column(
    pixels: &mut [Rgba8Pixel],
    width: u32,
    height: u32,
    x: u32,
    span: f32,
    layers: &[StemInk; 4],
) {
    let center = height / 2;
    let offset = 0.5 * (height % 2) as f32;
    let mut outermost = true;
    let limit = height.div_ceil(2).saturating_sub(tick_length(height));
    // Draw from the outside inward. Each layer covers only its own band
    // and the shared antialiased pixel at the adjoining boundary.
    for layer in layers.iter().filter(|layer| layer.edge > 0.) {
        let edge = layer.edge * span;
        let inner = layer.inner * span;
        let thickness = (edge - inner).max(1.);
        let halo = if outermost { 2.25 } else { 0. };
        let start = (inner + offset).floor() as u32;
        let end = ((edge + offset + halo).ceil() as u32).min(limit);
        for index in start..end {
            let d = index as f32 + 0.5 - offset;
            let t = ((d - inner) / thickness).clamp(0., 1.);
            let ridge = (1. - (edge - d - 0.8).abs() / 1.7).max(0.);
            let core = 1. - t;
            let light = (0.93 * core * core + 0.76 * ridge * ridge).min(1.);
            let colour = mix(layer.body, layer.light, light);
            let mut alpha = if d == 0. {
                (2. * edge).min(1.)
            } else {
                fill(edge, d)
            };
            if outermost {
                let spill = (1. - (d - edge).max(0.) / halo).max(0.);
                alpha += (1. - alpha) * 0.24 * spill * spill * (edge - inner).min(1.);
            }
            let lower = center + index;
            let upper = height - 1 - lower;
            let p = &mut pixels[(lower * width + x) as usize];
            blend(p, colour, alpha);
            pixels[(upper * width + x) as usize] = *p;
        }
        outermost = false;
    }
}

/// Draws `ink` in column `x`, mirrored about the middle row, its tallest
/// reaching `span` pixels.
fn column(pixels: &mut [Rgba8Pixel], width: u32, height: u32, x: u32, span: f32, ink: &Ink) {
    let half = height as f32 / 2.0;
    let tallest = match ink {
        Ink::Shape { reach, .. } => *reach,
        Ink::Layers(l) => l.iter().map(|(r, _)| *r).fold(0.0, f32::max),
    } * span;
    if tallest <= 0.0 {
        return;
    }
    let top = (half - tallest - 2.0).floor().max(0.0) as u32;
    let bottom = ((half + tallest + 2.0).ceil() as u32).min(height);
    for y in top..bottom {
        let d = (y as f32 + 0.5 - half).abs() - 0.5;
        let p = &mut pixels[(y * width + x) as usize];
        match ink {
            Ink::Shape {
                reach,
                colour,
                glare,
            } => {
                let h = reach * span;
                blend(p, shaded(*colour, d / h.max(1.0), *glare), fill(h, d));
            }
            Ink::Layers(layers) => {
                let k = 0.83 + 0.17 * edge_shade(d / tallest.max(1.0));
                for (reach, colour) in layers {
                    if *reach <= 0. {
                        continue;
                    }
                    blend(p, scale(*colour, k), fill(reach * span, d));
                }
            }
        }
    }
}

/// The whole track in `width` × `height` pixels; blank until it is analysed.
pub fn overview(
    w: &Waveform,
    look: Look,
    width: u32,
    height: u32,
) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut buffer = blank(width, height);
    let Some(finest) = w.levels.first().filter(|l| !l.is_empty()) else {
        return buffer;
    };
    let per_pixel = finest.len() as f64 / width as f64;
    let span = height.saturating_sub(1) as f32;
    let pixels = buffer.make_mut_slice();
    for x in 0..width {
        let a = x as f64 * per_pixel;
        let s = sample_range(w, a, a + per_pixel);
        // The track address grows upward from a single baseline.
        match ink(&s, &s, look, true, 0.0) {
            Ink::Layers(layers) => {
                for (h, color) in layers {
                    let tall = (span * h).round() as u32;
                    for y in height.saturating_sub(tall)..height {
                        pixels[(y * width + x) as usize] = pixel(color);
                    }
                }
            }
            Ink::Shape { reach, colour, .. } => {
                let tall = (span * reach.sqrt()).round() as u32;
                for y in height.saturating_sub(tall)..height {
                    pixels[(y * width + x) as usize] = pixel(colour);
                }
            }
        }
    }
    buffer
}

/// The scrolling image fills its lane. Its amplitude depends on the
/// displayed height in points, even after the raster reaches its pixel cap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetailSize {
    width: u32,
    height: u32,
    top: f32,
}

impl DetailSize {
    fn fixed(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            top: WAVE_TOP,
        }
    }

    pub fn for_row(width: u32, row: f32, scale: f32, performance: bool, four: bool) -> Self {
        // StackChannel reserves an overview and controls. LiveWave instead
        // has a 14-point gutter in the full-size two-deck layout.
        let lane = row
            - if performance || four {
                2.
            } else if row >= 149. {
                84.
            } else {
                49.
            };
        let pixels = (lane * scale).clamp(20., if four { 110. } else { 180. }) as u32;
        let mut size = Self::fixed(width, pixels);
        if four || (width as f32) < 930. * scale {
            return size;
        }
        // Keep a similar crest height on 11- and 13-inch iPads. On very
        // tall lanes reserve at least 58% for music. Grid ticks stay at
        // the edges, independent of amplitude and the selected bar count.
        let visible = if performance { row - 14. } else { lane };
        size.top = (170. / visible.max(1.)).clamp(0.58, WAVE_TOP);
        if performance && size.top < WAVE_TOP && width > 0 {
            // The deck and FX panels leave ~72% of the display for audio.
            // Trade excess horizontal samples for sharper peaks within
            // the same pixel budget. Keep the playhead on a whole column.
            let fraction = (size.top / WAVE_TOP).max(0.75);
            size.width = ((width as f32 * fraction).ceil() as u32)
                .next_multiple_of(4)
                .min(width);
            size.height = width * pixels / size.width;
        }
        size
    }
}

/// Cached raster for one playhead. The weak reference keeps track identity
/// unambiguous without retaining decoded audio after a deck is unloaded.
#[derive(Default)]
pub struct ScrollCache {
    track: Weak<Track>,
    wave: Weak<Waveform>,
    look: Look,
    span: f64,
    previous: Option<Raster>,
    image: slint::Image,
}

struct Raster {
    first: f64,
    size: DetailSize,
    pixels: SharedPixelBuffer<Rgba8Pixel>,
    grid_complete: bool,
}

fn first_column(wave: &Waveform, at: f64, span: f64, width: u32) -> f64 {
    let rate = wave.bins_per_second;
    let per_pixel = span * rate / width as f64;
    if !per_pixel.is_finite() || per_pixel <= 0.0 {
        return f64::NAN;
    }
    (at * rate / per_pixel).round() - (width / 2) as f64
}

impl ScrollCache {
    pub fn draw(
        &mut self,
        track: &Arc<Track>,
        wave: &Arc<Waveform>,
        look: Look,
        at: f64,
        span: f64,
        size: DetailSize,
    ) -> slint::Image {
        let first = first_column(wave, at, span, size.width);
        let previous = self.previous.as_ref().filter(|r| {
            self.track.as_ptr() == Arc::as_ptr(track)
                && self.wave.as_ptr() == Arc::as_ptr(wave)
                && self.look == look
                && self.span == span
                && size.height != 0
                && r.size == size
        });
        if previous.is_some_and(|r| r.first == first) {
            return self.image.clone();
        }
        let frame = raster((track, wave), look, first, span, size, previous);
        self.image = slint::Image::from_rgba8(frame.pixels.clone());
        self.previous = Some(frame);
        self.track = Arc::downgrade(track);
        self.wave = Arc::downgrade(wave);
        self.look = look;
        self.span = span;
        self.image.clone()
    }
}

/// `span` seconds of the track centred on `at`, with short white beat
/// ticks and red downbeats on both edges. The columns are fixed to the
/// track and the view moves a whole pixel at a time, as on the desktop, so
/// the outline doesn't shimmer as it scrolls.
#[allow(dead_code)]
pub fn detail(
    track: &Track,
    look: Look,
    at: f64,
    span: f64,
    width: u32,
    height: u32,
) -> SharedPixelBuffer<Rgba8Pixel> {
    raster(
        (track, &track.waveform),
        look,
        first_column(&track.waveform, at, span, width),
        span,
        DetailSize::fixed(width, height),
        None,
    )
    .pixels
}

fn raster(
    (track, w): (&Track, &Waveform),
    look: Look,
    first: f64,
    span: f64,
    size: DetailSize,
    previous: Option<&Raster>,
) -> Raster {
    let DetailSize { width, height, top } = size;
    let mut frame = Raster {
        first,
        size,
        pixels: blank(width, height),
        grid_complete: true,
    };
    let rate = w.bins_per_second;
    if !first.is_finite() || rate <= 0.0 || span <= 0.0 || width == 0 || height == 0 {
        return frame;
    }
    let pixels = frame.pixels.make_mut_slice();
    let per_pixel = span * rate / width as f64;
    let bin_of = |x: f64| (first + x) * per_pixel;
    let half = height as f32 / 2.0;
    let k = (height as f32 / 84.0).max(1.0);

    // The grid behind.
    if track.bpm > 0.0 && rate > 0.0 {
        let start = bin_of(0.0) / rate;
        let end = bin_of(width as f64) / rate;
        let beat_px = 60.0 / track.bpm * rate / per_pixel;
        if beat_px > 4.0 * k as f64 {
            let mut beat = track.beat_at(start).ceil();
            // Bound the work even if a malformed imported beat map stops advancing.
            for tick in 0..=256 {
                let s = track.seconds_at(beat);
                if s > end || s > track.duration || !s.is_finite() {
                    break;
                }
                frame.grid_complete = tick < 256;
                if s >= 0.0 {
                    let x = (s * rate / per_pixel - first).round() as i64;
                    let bar = (beat as i64).rem_euclid(4) == 0;
                    let (c, a) = if bar { (DOWNBEAT, 1.) } else { (WHITE, 0.65) };
                    let wide = i64::from(width.div_ceil(1000).clamp(1, 3));
                    for xx in x..x + wide {
                        if (0..width as i64).contains(&xx) {
                            for y in 0..tick_length(height) {
                                blend(&mut pixels[(y * width) as usize + xx as usize], c, a);
                                blend(
                                    &mut pixels[((height - 1 - y) * width) as usize + xx as usize],
                                    c,
                                    a,
                                );
                            }
                        }
                    }
                }
                beat += 1.0;
            }
        }
    }

    let Some(finest) = w.levels.first().filter(|l| !l.is_empty()) else {
        return frame;
    };
    let close = close_zoom(per_pixel);
    let wave_span = (half - 1.0) * top;
    let classic = look.style == Style::Bands && look.palette == 0;
    let len = finest.len() as f64;
    // Draw the grid first, including ticks straddling the seam. Overwrite
    // it with finished pixels only where the previous view saw the same
    // grid. A three-pixel tick can be clipped at either view's left edge.
    // A truncated grid (pathological beat map) must be rendered afresh.
    let mut copied = 0..0;
    if let Some(old) = previous.filter(|r| r.grid_complete && frame.grid_complete) {
        let delta = first - old.first;
        if delta.abs() < width as f64 {
            let src = delta.max(0.) as usize;
            let dst = (-delta).max(0.) as usize;
            let stride = width as usize;
            let count = stride - src - dst;
            if count > 3 {
                for (new, prior) in pixels
                    .chunks_exact_mut(stride)
                    .zip(old.pixels.as_slice().chunks_exact(stride))
                {
                    new[dst + 3..dst + count].copy_from_slice(&prior[src + 3..src + count]);
                }
                copied = (dst + 3) as u32..(dst + count) as u32;
            }
        }
    }
    for x in (0..copied.start).chain(copied.end..width) {
        let a = bin_of(x as f64);
        let b = a + per_pixel;
        if b <= 0.0 || a >= len {
            continue;
        }
        let s = sample_range(w, a, b);
        if classic {
            let recent = sample_range(w, a - rate * 0.020, b);
            classic_column(pixels, width, height, x, wave_span, &s, &recent);
            continue;
        }
        // Keep the original track's faint centre line. Fully muted stem
        // images should show only the beat grid and any external overlays.
        if look.style != Style::Stems {
            let mid = (half - 0.5 * k).floor() as u32;
            for y in mid..(mid + k.round().max(1.0) as u32).min(height) {
                blend(&mut pixels[(y * width + x) as usize], WHITE, 0.12);
            }
        }
        let before = if matches!(look.style, Style::Rgb | Style::Stems) {
            let ms = rate / 1000.0;
            sample_range(w, a - ATTACK_BACK[0] * ms, a - ATTACK_BACK[1] * ms)
        } else {
            s
        };
        if look.style == Style::Stems {
            stem_column(
                pixels,
                width,
                height,
                x,
                wave_span,
                &stem_ink(&s, &before, false),
            );
            continue;
        }
        column(
            pixels,
            width,
            height,
            x,
            wave_span,
            &ink(&s, &before, look, false, close),
        );
    }
    frame
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn track() -> Track {
        let finest = (0..10_000).map(|i| {
            let v = (i % 200) as u8 + 40;
            [200, 100, 50, v, 180, 90, 40, v / 2]
        });
        let mut t = opendj_engine::scan::read_track(0, std::path::Path::new("none.mp3"));
        t.waveform = Arc::new(Waveform::from_finest(1000.0, finest.collect()));
        t.bpm = 120.0;
        t.first_beat = 0.0;
        t.duration = 10.0;
        t
    }

    fn row(img: &SharedPixelBuffer<Rgba8Pixel>, y: u32) -> &[Rgba8Pixel] {
        let w = img.width() as usize;
        &img.as_slice()[y as usize * w..(y as usize + 1) * w]
    }

    #[test]
    fn translucent_grid_and_opaque_wave_keep_their_own_colour() {
        let mut p = CLEAR;
        blend(&mut p, WHITE, 0.5);
        assert_eq!((p.r, p.g, p.b, p.a), (255, 255, 255, 128));
        blend(&mut p, [0., 0., 1.], 0.5);
        assert_eq!((p.r, p.g, p.b, p.a), (85, 85, 255, 192));
        blend(&mut p, BAND_PALETTE[0], 1.);
        assert_eq!(p, pixel(BAND_PALETTE[0]));
    }

    #[test]
    fn classic_layers_use_the_az_overlap_colours_and_white_transients() {
        let mut track = track();
        let bass = [220, 133, 90, 225, 155, 100, 68, 190];
        let lead = [55, 235, 65, 220, 46, 185, 46, 165];
        let hit = [25, 60, 255, 240, 20, 50, 166, 145];
        track.waveform = Arc::new(Waveform::from_finest(
            1000.,
            [bass, lead, hit]
                .into_iter()
                .flat_map(|b| [b; 1000])
                .collect(),
        ));
        let img = detail(&track, Look::default(), 1.5, 3., 300, 161);
        let column = |x| -> Vec<_> { (0..161).map(|y| row(&img, y)[x]).collect() };
        let kick = column(50);
        assert!(kick.iter().eq(kick.iter().rev()));
        assert_eq!(kick[80], pixel(rgb(0xf5ebd7)));
        assert!(kick.contains(&pixel(rgb(0xb4690a))));
        assert!(kick.contains(&pixel(rgb(0x0055e1))));
        assert!(column(150).contains(&pixel(rgb(0xffa600))));
        assert!(column(250).contains(&pixel(WHITE)));
        assert_eq!(
            Look::default().preview(),
            [[0, 85, 225, 255], [255, 166, 0, 255], [255; 4]]
        );
        assert_eq!(row(&img, 0)[0], pixel(rgb(0xff0000)));
        assert_eq!(row(&img, 0)[50].a, 166);
        assert_eq!(row(&img, 0), row(&img, 160));
    }

    #[test]
    fn classic_silence_does_not_paint_missing_bands_on_the_center_pixel() {
        let mut t = track();
        t.bpm = 0.;
        let bass = [220, 0, 0, 220, 155, 0, 0, 155];
        t.waveform = Arc::new(Waveform::from_finest(
            1000.,
            [[0; 8], bass].into_iter().flat_map(|b| [b; 1000]).collect(),
        ));
        for h in [100, 101] {
            let img = detail(&t, Look::default(), 1., 2., 200, h);
            assert_eq!(row(&img, h / 2)[50], CLEAR);
            assert_eq!(row(&img, h / 2)[150], pixel(BAND_PALETTE[0]));
        }
    }

    #[test]
    fn column_fills_its_rows_only() {
        let mut px = vec![CLEAR; 10 * 40];
        let ink = Ink::Shape {
            reach: 0.5,
            colour: [1.0, 0.0, 0.0],
            glare: 0.0,
        };
        column(&mut px, 10, 40, 3, 19.0, &ink);
        let at = |y: usize| px[y * 10 + 3];
        assert!(at(20).r > 200 && at(20).g == 0);
        assert!(at(12).r < at(20).r, "darker towards the edge");
        assert_eq!(at(0), CLEAR);
        assert_eq!(at(39), CLEAR);
        assert_eq!(px[20 * 10 + 2], CLEAR);
    }

    #[test]
    fn draws_around_the_play_position_in_every_look() {
        let t = track();
        for style in [Style::Rgb, Style::Bands, Style::Mono, Style::Stems] {
            let look = Look { style, palette: 0 };
            let img = detail(&t, look, 5.0, 4.0, 400, 100);
            assert_eq!((img.width(), img.height()), (400, 100));
            assert!(row(&img, 50).iter().any(|p| *p != CLEAR));
        }
    }

    #[test]
    fn scrolling_matches_full_frames_in_both_directions_and_across_seeks() {
        let t = Arc::new(track());
        let mut cache = ScrollCache::default();
        for look in std::iter::once(Look::default()).chain(
            [Style::Rgb, Style::Bands, Style::Mono, Style::Stems]
                .map(|style| Look { style, palette: 1 }),
        ) {
            for (span, w, h) in [(4., 400, 84), (1.7, 511, 57), (0.25, 401, 99)] {
                for at in [
                    0., 0.012, 1.99, 2., 2.01, 2.038, 2.01, 2., 1.99, 9.98, 10., 9.97,
                ] {
                    let _ = cache.draw(&t, &t.waveform, look, at, span, DetailSize::fixed(w, h));
                    let actual = cache.previous.as_ref().unwrap().pixels.as_slice();
                    let full = detail(&t, look, at, span, w, h);
                    assert!(actual == full.as_slice(), "{look:?} at {at}, span {span}");
                }
            }
        }
        let mut changed = track();
        changed.first_beat = 0.1;
        let changed = Arc::new(changed);
        let look = Look::default();
        let _ = cache.draw(&t, &t.waveform, look, 4., 2., DetailSize::fixed(400, 92));
        let _ = cache.draw(
            &changed,
            &changed.waveform,
            look,
            4.,
            2.,
            DetailSize::fixed(400, 92),
        );
        let expected = detail(&changed, look, 4., 2., 400, 92);
        assert!(cache.previous.as_ref().unwrap().pixels.as_slice() == expected.as_slice());
    }

    #[test]
    fn paused_deck_invalidates_the_raster_on_stem_changes() {
        let t = Arc::new(track());
        let mut cache = ScrollCache::default();
        let look = Look::default();
        let _ = cache.draw(&t, &t.waveform, look, 4., 2., DetailSize::fixed(400, 92));
        let original = cache.previous.as_ref().unwrap().pixels.clone();
        let silent = Arc::new(Waveform {
            bins_per_second: 512.,
            ..Default::default()
        });
        let _ = cache.draw(&t, &silent, look, 4., 2., DetailSize::fixed(400, 92));
        let off = cache.previous.as_ref().unwrap().pixels.as_slice();
        assert!(off != original.as_slice());
        assert!(off.iter().any(|p| p.a > 0), "beat grid remains visible");
        let _ = cache.draw(&t, &t.waveform, look, 4., 2., DetailSize::fixed(400, 92));
        assert!(original.as_slice() == cache.previous.as_ref().unwrap().pixels.as_slice());
    }

    #[test]
    fn stem_colours_are_absent_for_silent_parts() {
        let look = Look {
            style: Style::Stems,
            palette: 0,
        };
        let colours = [0x329bff, 0xf355c6, 0xff594b, 0x36e69b];
        for mask in 0..16 {
            let mut bin = [0; 8];
            for (i, value) in bin[..4].iter_mut().enumerate() {
                if mask & (1 << i) != 0 {
                    *value = 196;
                }
            }
            let wave = Waveform::from_finest(1., vec![bin]);
            let image = overview(&wave, look, 1, 80);
            for (i, colour) in colours.iter().enumerate() {
                let seen = image.as_slice().contains(&pixel(rgb(*colour)));
                assert_eq!(seen, mask & (1 << i) != 0, "mask {mask}, channel {i}");
            }
        }
    }

    #[test]
    fn stem_detail_draws_only_audible_parts_on_even_and_odd_rows() {
        let held = Slice {
            peak: [0.4; 4],
            rms: [0.4; 4],
        };
        for mask in 0..16 {
            let peak = std::array::from_fn(|i| if mask & (1 << i) != 0 { 0.4 } else { 0. });
            let layers = stem_ink(&Slice { peak, rms: peak }, &held, false);
            for height in [126, 127] {
                let mut pixels = vec![CLEAR; height as usize];
                stem_column(&mut pixels, 1, height, 0, 50., &layers);
                assert!(pixels.iter().eq(pixels.iter().rev()));
                assert_eq!(pixels.iter().all(|p| *p == CLEAR), mask == 0);
                for (i, layer) in layers.iter().enumerate() {
                    if mask & (1 << i) == 0 {
                        assert_eq!(layer.edge, 0.);
                        continue;
                    }
                    assert!(layer.edge > layer.inner);
                    let middle = ((layer.edge + layer.inner) * 25.) as usize;
                    let p = pixels[height as usize / 2 + middle];
                    assert_eq!(p.a, 255);
                    for (k, c) in unpixel(p).iter().enumerate() {
                        let range = layer.body[k].min(layer.light[k]) - 0.005
                            ..=layer.body[k].max(layer.light[k]) + 0.005;
                        assert!(range.contains(c), "mask {mask} stem {i} pixel {p:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn stem_attacks_respond_to_audio_and_silence_draws_no_line() {
        let quiet = Slice::default();
        let loud = Slice {
            peak: [0.3; 4],
            rms: [0.3; 4],
        };
        let attack = stem_ink(&loud, &quiet, false);
        let held = stem_ink(&loud, &loud, false);
        assert!(attack[0].edge > held[0].edge);
        for (hit, sustain) in attack.iter().zip(held) {
            assert_ne!(hit.light, sustain.light);
        }
        let mut t = track();
        t.waveform = Arc::new(Waveform::from_finest(512., vec![[0; 8]; 5120]));
        t.bpm = 0.;
        let look = Look {
            style: Style::Stems,
            palette: 0,
        };
        let img = detail(&t, look, 5., 4., 400, 99);
        assert!(img.as_slice().iter().all(|p| *p == CLEAR));
    }

    #[test]
    fn large_ipad_uses_full_lane_with_less_vertical_magnification() {
        let size = DetailSize::for_row(2752, 294., 2., true, false);
        assert!((size.top * 280. - 170.).abs() < 0.1);
        assert!(size.width >= 2752 * 3 / 4);
        assert!(size.height > 180 && size.width * size.height <= 2752 * 180);
        let mut t = track();
        t.waveform = Arc::new(Waveform::from_finest(1000., vec![[255; 8]; 10_000]));
        for style in [Style::Rgb, Style::Bands, Style::Mono, Style::Stems] {
            let look = Look { style, palette: 0 };
            // The 4 s downbeat under the AZ playhead leaves 30% history.
            let first = first_column(&t.waveform, 4.8, 4., size.width);
            let img = raster((&t, &t.waveform), look, first, 4., size, None).pixels;
            assert!(row(&img, size.height / 2).iter().all(|p| p.a > 0));
            assert!(row(&img, size.height / 7).iter().all(|p| *p == CLEAR));
            assert!(row(&img, size.height / 4).iter().all(|p| p.a > 0));
            let cursor = (size.width as f64 * 0.3).round() as usize;
            assert_eq!(row(&img, 0)[cursor], pixel(DOWNBEAT));
        }
    }

    #[test]
    fn compact_rows_and_four_decks_keep_their_scale_and_pixel_budget() {
        for (width, row, scale, four, pixels) in [
            (2388, 218., 2., false, 180),
            (2796, 132., 3., false, 180),
            (1680, 295., 2., false, 180),
            (2752, 145., 2., true, 110),
        ] {
            assert_eq!(
                DetailSize::for_row(width, row, scale, true, four),
                DetailSize::fixed(width, pixels)
            );
        }
    }

    #[test]
    fn paused_resize_redraws_amplitude_even_at_the_same_raster_size() {
        let t = Arc::new(track());
        let mut cache = ScrollCache::default();
        let look = Look::default();
        let a = DetailSize::for_row(2752, 294., 2., true, false);
        let b = DetailSize::for_row(2752, 304., 2., true, false);
        assert_eq!((a.width, a.height), (b.width, b.height));
        let _ = cache.draw(&t, &t.waveform, look, 5., 4., a);
        let before = cache.previous.as_ref().unwrap().pixels.clone();
        let _ = cache.draw(&t, &t.waveform, look, 5., 4., b);
        assert!(before.as_slice() != cache.previous.as_ref().unwrap().pixels.as_slice());
    }

    #[test]
    fn headroom_on_the_large_waveforms() {
        let t = track();
        let img = detail(&t, Look::default(), 5.0, 4.0, 400, 100);
        // The top rows only have the grid's lines, never the waveform.
        let lit = row(&img, 4).iter().filter(|p| **p != CLEAR).count();
        assert!(lit < 20, "{lit} pixels lit in the headroom");
    }

    #[test]
    fn leaves_before_the_start_blank() {
        let t = track();
        let img = detail(&t, Look::default(), 0.0, 4.0, 400, 100);
        // Away from the centre line, the first half is empty.
        let r = row(&img, 40);
        assert!(r[..190].iter().all(|p| *p == CLEAR));
        assert!(r[210..].iter().any(|p| *p != CLEAR));
    }

    #[test]
    fn bass_heavy_is_deep_red_and_darker_than_highs() {
        let pal = RGB_PALETTES[0];
        let slice = |l: f32, m: f32, h: f32| Slice {
            peak: [l, m, h, 1.0],
            rms: [l, m, h, 0.5],
        };
        let low = band_colour(&slice(1.0, 0.05, 0.05), &pal);
        assert!((low[0] - pal[0][0]).abs() < 0.03 && low[1] < 0.3 && low[2] < 0.3);
        let high = band_colour(&slice(0.05, 0.05, 1.0), &pal);
        assert!(vmax(high) > vmax(low));
    }

    #[test]
    fn quiet_is_grey_and_a_hit_on_all_bands_turns_white() {
        let pal = RGB_PALETTES[0];
        let quiet = Slice {
            peak: [0.01; 4],
            rms: [0.005, 0.0, 0.0, 0.005],
        };
        assert_eq!(rgb_live_colour(&quiet, &quiet, &pal), QUIET_GREY);
        let hit = Slice {
            peak: [0.9; 4],
            rms: [0.5, 0.6, 0.7, 0.6],
        };
        let before = Slice {
            peak: [0.1; 4],
            ..Default::default()
        };
        let white = rgb_live_colour(&hit, &before, &pal);
        let held = rgb_live_colour(&hit, &hit, &pal);
        assert!(white.iter().all(|v| *v > 0.75), "{white:?}");
        assert!(vmax(held) - held.iter().cloned().fold(1.0, f32::min) > 0.2);
    }

    #[test]
    fn opens_up_when_zoomed_in() {
        let s = Slice {
            peak: [0.1; 4],
            rms: [0.1; 4],
        };
        assert!(shape(&s, 0.0) > 0.1);
        assert!(shape(&s, 1.0) < 0.03);
        assert_eq!(close_zoom(8.0), 0.0);
        assert_eq!(close_zoom(1.0), 1.0);
    }

    #[test]
    fn overview_holds_the_highs_down() {
        let hats = Slice {
            peak: [0.0, 0.0, 1.0, 1.0],
            rms: [0.0, 0.0, 0.5, 0.5],
        };
        let kick = Slice {
            peak: [1.0, 0.0, 0.0, 1.0],
            rms: [0.5, 0.0, 0.0, 0.5],
        };
        assert!(overview_peak(&hats) < 0.2 && overview_peak(&kick) > 0.9);
    }

    #[test]
    fn palettes_are_distinct_and_survive_restart() {
        for style in 0..3 {
            let colours = [0, 1, 2].map(|p| {
                let look = Look::from_picks(style, p);
                assert_eq!(Look::parse(&look.to_text()), look);
                look.preview()
            });
            assert_ne!(colours[0], colours[1]);
            assert_ne!(colours[1], colours[2]);
            assert_ne!(colours[0], colours[2]);
        }
        assert_eq!(Look::parse("mono").picks(), (2, 0));
        assert_eq!(Look::parse("bands").picks(), (1, 0));
    }

    #[test]
    fn looks_read_back() {
        for look in [
            Look::default(),
            Look::from_picks(0, 1),
            Look::from_picks(1, 0),
            Look::from_picks(2, 0),
        ] {
            assert_eq!(Look::parse(&look.to_text()), look);
            let (style, palette) = look.picks();
            assert_eq!(Look::from_picks(style, palette), look);
        }
        assert_eq!(Look::parse("").style, Style::Bands);
        assert_eq!(Look::parse("rgb 0").style, Style::Rgb);
        assert_eq!(Look::parse("nonsense 9"), Look::default());
    }

    #[test]
    fn overview_is_blank_until_analysed() {
        let mut t = track();
        t.waveform = Arc::new(Waveform::default());
        let img = overview(&t.waveform, Look::default(), 100, 20);
        assert!(img.as_slice().iter().all(|p| *p == CLEAR));
    }
}

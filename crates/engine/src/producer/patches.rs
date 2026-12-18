//! Original synthesized performance sounds. No assets, loading or oscillators
//! shared across notes. Patch identity travels with the MIDI event in a loop.
use super::{approach, pitch, saw_at, sine, PADS, TAU};

#[derive(Clone, Copy)]
struct Patch {
    attack_ms: f32,
    decay_ms: f32,
    sustain: f32,
    model: Model,
}

#[derive(Clone, Copy)]
enum Model {
    Tine(f32, f32, f32),   // modulator ratio, transient FM, pickup
    Bass(f32, f32, f32),   // sub level, sweep, pulse width (0 = saw)
    Pluck(f32, f32, f32),  // resonance ratio, upper mode, attack
    Lead(f32, f32, f32),   // second oscillator ratio, width, detuned mix
    Cloud(f32, f32, f32),  // detune, harmonic layer ratio, shimmer
    String(f32, f32, f32), // bow width, detune, octave
    Organ(f32, f32, f32),  // second, third and fifth drawbars
    Bell(f32, f32, f32),   // two disharmonic modes and their mix
    Horn(f32, f32, f32),   // attack scoop, detune, punch
    Wind(f32, f32, f32),   // reed, air, vibrato rate
    Stack(f32, f32, f32),  // intervals above root in semitones
    Pulse(f32, f32, f32),  // cycles per beat, depth, second ratio
}

// One source of truth for the audio engine, category picker and MIDI programs.
// The first three numbers on each row are attack and decay (ms) and sustain.
macro_rules! bank {
    ($( $family:literal, $model:ident {$( $name:literal => ($a:expr,$d:expr,$s:expr; $x:expr,$y:expr,$z:expr) ),+ $(,)?} )+) => {
        pub const PRESETS: [(&str, &str); 96] = [ $($(($family,$name)),+),+ ];
        static PROGRAMS: [Patch; PRESETS.len()] = [ $($(Patch {
            attack_ms:$a, decay_ms:$d, sustain:$s, model:Model::$model($x,$y,$z),
        }),+),+ ];
    };
}

#[rustfmt::skip]
bank! {
    "E. Piano", Tine {
        "Felt Tines"   => ( 3., 1900.,0.;  2.006,0.09,0.10),
        "Bright Reed"  => ( 1.,  860.,0.;  3.010,0.32,0.38),
        "Studio FM"    => ( 2., 2650.,0.; 14.005,0.18,0.12),
        "Glass Keys"   => ( 5., 3100.,0.;  6.997,0.22,0.20),
        "Bark"         => ( 1., 1200.,0.;  1.002,0.51,0.50),
        "Dusty Amp"    => (11.,  930.,0.;  1.984,0.15,0.56),
        "Mallet Keys"  => ( 1.,  360.,0.;  4.107,0.24,0.17),
        "Velvet"       => (38., 3550.,0.;  3.993,0.07,0.05),
    }
    "Bass", Bass {
        "Sine Sub"     => (10., 750.,0.93; 0.97,0.03,0.50),
        "Rubber Bass"  => ( 3., 190.,0.53; 0.52,0.82,0.39),
        "House Bass"   => ( 2., 135.,0.20; 0.32,0.55,0.00),
        "Punch Square" => ( 1.,  73.,0.80; 0.24,1.00,0.50),
        "Deep Round"   => (22., 940.,0.65; 0.70,0.21,0.00),
        "Grain Bass"   => ( 6., 340.,0.76; 0.19,0.48,0.18),
        "Kick Bass"    => ( 1., 245.,0.00; 0.87,1.00,0.25),
        "Reed Bass"    => (13., 425.,0.65; 0.38,0.72,0.31),
    }
    "Plucks", Pluck {
        "Nylon"        => ( 2.,  620.,0.; 2.007,0.37,0.12),
        "Steel Wire"   => ( 1., 1120.,0.; 3.026,0.55,0.38),
        "Wood"         => ( 1.,  184.,0.; 3.914,0.31,0.15),
        "Palm Mute"    => ( 3.,  122.,0.; 1.992,0.20,0.25),
        "Neon Harp"    => ( 6., 1740.,0.; 4.996,0.38,0.21),
        "Koto"         => ( 1.,  755.,0.; 2.023,0.71,0.50),
        "Kalimba"      => ( 1.,  410.,0.; 5.940,0.55,0.16),
        "Snap"         => ( 1.,   92.,0.; 1.500,0.38,0.82),
    }
    "Leads", Lead {
        "Twin Saw"     => ( 6., 360.,0.85; 1.009,0.00,0.48),
        "Arcade"       => ( 1., 120.,0.78; 2.000,0.50,0.28),
        "Sync Fifth"   => ( 8., 370.,0.65; 1.498,0.26,0.38),
        "Solo Pulse"   => (17., 650.,0.89; 0.995,0.16,0.44),
        "Octave Saw"   => ( 2., 150.,0.48; 2.003,0.00,0.51),
        "Ribbon"       => (44., 670.,0.70; 1.018,0.37,0.54),
        "Cutting Edge" => ( 3., 240.,0.75; 3.000,0.09,0.27),
        "Reese Lead"   => (17., 420.,0.87; 0.493,0.45,0.60),
    }
    "Pads", Cloud {
        "Silver Air"   => (131.,2000.,0.74; 0.004,2.00,0.25),
        "Dawn"         => (260.,4700.,0.93; 0.002,1.50,0.43),
        "Velour"       => ( 86.,1220.,0.61; 0.009,0.50,0.48),
        "Orbital"      => (370.,1960.,0.84; 0.016,3.01,0.28),
        "Cloud Choir"  => (205.,3580.,0.68; 0.006,4.00,0.21),
        "Frost"        => (118.,1650.,0.48; 0.013,6.99,0.25),
        "Deep Blue"    => (310., 870.,0.97; 0.001,0.50,0.64),
        "Halo"         => ( 69.,2560.,0.30; 0.007,2.50,0.41),
    }
    "Strings", String {
        "Solo Bow"     => ( 33.,1600.,0.81; 0.15,0.002,0.02),
        "Chamber"      => ( 89.,2520.,0.73; 0.22,0.005,0.13),
        "Orchestra"    => (152.,1430.,0.94; 0.36,0.011,0.21),
        "Slow Ensemble"=> (356.,2720.,0.86; 0.44,0.009,0.31),
        "Pizzicato"    => (  2., 200.,0.00; 0.16,0.004,0.15),
        "Disco Stab"   => (  8., 325.,0.18; 0.25,0.014,0.43),
        "Low Cellos"   => ( 70.,1660.,0.77; 0.41,0.003,0.06),
        "Silk Strings" => (122., 635.,0.56; 0.11,0.008,0.38),
    }
    "Organs", Organ {
        "Jazz Trio"    => ( 3.,  48.,0.90; 0.59,0.54,0.00),
        "Gospel"       => ( 2., 114.,0.83; 0.93,0.87,0.52),
        "Flute Stop"   => (21.,  85.,0.92; 0.08,0.05,0.01),
        "Chapel"       => (58., 321.,0.86; 0.70,0.22,0.19),
        "House Organ"  => ( 1., 156.,0.29; 0.00,1.00,0.32),
        "Hollow Reed"  => ( 7., 174.,0.93; 0.03,0.52,0.46),
        "Percussion"   => ( 1., 215.,0.35; 0.84,0.12,0.85),
        "Drawbars"     => ( 4.,  40.,0.89; 1.00,0.16,0.06),
    }
    "Bells", Bell {
        "Vibraphone"   => ( 3.,1850.,0.;  4.00, 9.83,0.18),
        "Temple"       => ( 1.,2940.,0.;  2.71, 5.41,0.47),
        "Tubular"      => ( 2.,3920.,0.;  1.51, 2.76,0.60),
        "Celesta"      => ( 1.,1000.,0.;  3.91, 6.36,0.26),
        "Glass Drop"   => ( 5.,1320.,0.;  7.96,13.18,0.19),
        "Bronze Gong"  => (13.,4530.,0.;  1.37, 2.17,0.65),
        "Ice Chime"    => ( 1., 528.,0.;  6.58,10.48,0.45),
        "Music Box"    => ( 1., 374.,0.;  2.02, 4.13,0.42),
    }
    "Brass", Horn {
        "Muted Horn"   => ( 22., 230.,0.52; 0.02,0.002,0.25),
        "Synth Brass"  => ( 16., 320.,0.67; 0.04,0.008,0.80),
        "March"        => (  6., 130.,0.58; 0.09,0.011,0.69),
        "Fanfare"      => ( 42., 700.,0.93; 0.07,0.017,0.79),
        "Low Horns"    => ( 76., 690.,0.68; 0.05,0.004,0.18),
        "Trumpet"      => ( 14., 153.,0.90; 0.11,0.001,0.99),
        "Brass Hit"    => (  6., 243.,0.04; 0.15,0.022,0.87),
        "Soft Section" => (125.,1150.,0.95; 0.03,0.006,0.37),
    }
    "Winds", Wind {
        "Breath Flute" => (47., 860.,0.74; 0.04,0.19,4.85),
        "Clarinet"     => (18.,1370.,0.79; 0.65,0.03,5.35),
        "Oboe"         => (24.,1260.,0.86; 0.89,0.06,4.40),
        "Pan Flute"    => ( 8., 660.,0.14; 0.12,0.27,5.81),
        "Whistle"      => (30.,1880.,0.96; 0.01,0.04,6.14),
        "Reed Pipe"    => (11., 308.,0.70; 0.74,0.16,3.83),
        "Air Column"   => (91.,2720.,0.84; 0.19,0.52,2.06),
        "Folk Flute"   => ( 5., 390.,0.36; 0.39,0.12,5.17),
    }
    "Chords", Stack {
        "Major"        => ( 4., 500.,0.48; 4.,7.,12.),
        "Minor"        => ( 4., 500.,0.48; 3.,7.,12.),
        "Major 7"      => (18., 740.,0.63; 4.,7.,11.),
        "Minor 7"      => (18., 740.,0.63; 3.,7.,10.),
        "Dominant 7"   => (11., 330.,0.46; 4.,7.,10.),
        "Sus 4"        => (23., 660.,0.81; 5.,7.,12.),
        "Add 9"        => (28., 530.,0.55; 4.,7.,14.),
        "Minor 9"      => ( 8., 865.,0.45; 3.,10.,14.),
    }
    "Motion", Pulse {
        "Sidechain"    => ( 8.,1660.,0.85; 1.00,0.93,1.004),
        "Half Time"    => (20., 516.,0.74; 0.50,0.66,0.500),
        "Eighths"      => ( 3.,1270.,0.97; 2.00,0.94,1.500),
        "Triplets"     => ( 2.,1770.,0.91; 3.00,0.85,2.004),
        "Sixteenths"   => ( 1.,2100.,1.00; 4.00,1.00,0.998),
        "Slow Tide"    => (92.,1130.,0.94; 0.25,0.70,3.003),
        "Dotted"       => ( 6.,1950.,0.86; 1.3333334,0.94,2.500),
        "Offbeat"      => (15.,1250.,0.67; 1.00,1.00,0.502),
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Oscillators {
    program: Option<&'static Patch>,
    phase: [f32; 4],
    chord: [f32; 3],
    pub attack: f32,
    decay: f32,
    level: f32,
    filter: f32,
    noise: u32,
}

fn advance(p: &mut f32, step: f32) -> f32 {
    let old = *p;
    *p += step;
    *p -= p.floor();
    old
}

// Remove individual overtones gradually before they reach Nyquist.
fn partial(phase: f32, step: f32) -> f32 {
    sine(phase) * ((0.5 - step) * 7.).clamp(0., 1.)
}

fn pulse(p: f32, step: f32, width: f32) -> f32 {
    let a = saw_at(p, step);
    if width == 0. {
        return a;
    }
    let b = saw_at((p + width).fract(), step);
    (a - b) * 0.7
}

impl Oscillators {
    pub(super) fn new(id: u8, rate: f32) -> Self {
        let Some(p) = id
            .checked_sub(PADS + 1)
            .and_then(|i| PROGRAMS.get(i as usize))
        else {
            return Self::default();
        };
        Self {
            program: Some(p),
            attack: approach(rate, p.attack_ms),
            decay: approach(rate, p.decay_ms),
            chord: if let Model::Stack(x, y, z) = p.model {
                [pitch(x), pitch(y), pitch(z)]
            } else {
                [0.; 3]
            },
            level: 1.,
            noise: 0x8f01a347,
            ..Self::default()
        }
    }

    pub(super) fn set_sample_rate(&mut self, rate: f32) {
        if let Some(p) = self.program {
            self.attack = approach(rate, p.attack_ms);
            self.decay = approach(rate, p.decay_ms);
        }
    }

    pub(super) fn sample(
        &mut self,
        step: f32,
        tone: f32,
        rate: f32,
        velocity: f32,
        beat_step: f32,
    ) -> Option<f32> {
        let patch = self.program?;
        self.level -= self.level * self.decay;
        if self.level < 0.00001 {
            if patch.sustain == 0. {
                return None;
            }
            self.level = 0.;
        }
        let amplitude = patch.sustain + (1. - patch.sustain) * self.level;
        let hit = self.level * self.level * velocity;
        let [a, b, c, d] = &mut self.phase;
        let p = advance(a, step);
        let fundamental = sine(p);
        let mut cutoff = 630. + 12400. * tone * tone;
        let wave = match patch.model {
            Model::Tine(ratio, index, pickup) => {
                let modulator = partial(advance(b, step * ratio), step * ratio);
                let fm = (0.008 + index * hit) * (0.35 + tone) * (1. - step * 6.).max(0.);
                let t = sine(p + fm * modulator);
                0.22 * (t + pickup * partial(p * 2., step * 2.) + hit * pickup * modulator * 0.4)
            }
            Model::Bass(sub, sweep, width) => {
                let sub_step = step * 0.5 * (1. + sweep * 0.18 * hit * hit);
                let low = sine(advance(b, sub_step));
                cutoff = 100. + tone * tone * 1480. + hit * sweep * 5000.;
                0.29 * (sub * low + (1. - sub) * pulse(p, step, width))
            }
            Model::Pluck(ratio, upper, attack) => {
                let mode = partial(advance(b, step * ratio), step * ratio);
                0.216 * (fundamental + upper * hit * mode + hit * hit * attack * saw_at(p, step))
            }
            Model::Lead(ratio, width, mix) => {
                let second = step * ratio;
                let next = advance(b, second);
                cutoff += hit * 3500.;
                0.31 * ((1. - mix) * pulse(p, step, width)
                    + mix
                        * if second < 0.42 {
                            saw_at(next, second)
                        } else {
                            0.
                        })
            }
            Model::Cloud(detune, ratio, shimmer) => {
                let lfo = sine(advance(d, 0.37 / rate));
                let lower = step * (1. - detune);
                let x = saw_at(advance(b, lower), lower);
                let y = partial(advance(c, step * ratio), step * ratio);
                cutoff = 480. + 6400. * tone * tone * (1. + lfo * 0.4);
                0.21 * (fundamental + 0.57 * x + shimmer * y * (1. - 0.37 * lfo))
            }
            Model::String(width, detune, octave) => {
                let second = step * (1. + detune);
                let wobble = sine(advance(d, 5.8 / rate)) * 0.022;
                let bow = pulse(p, step, width + wobble);
                let air = saw_at(advance(b, second), second);
                cutoff = 700. + 4050. * tone * tone;
                0.21 * (bow + air * 0.65 + octave * partial(p * 2., step * 2.))
            }
            Model::Organ(two, three, five) => {
                let extra = two * partial(p * 2., step * 2.)
                    + three * partial(p * 3., step * 3.)
                    + five * partial(p * 5., step * 5.);
                0.21 * (fundamental
                    + extra * (0.62 + tone * 0.4)
                    + hit * 0.21 * partial(p * 4., step * 4.))
            }
            Model::Bell(r1, r2, mix) => {
                let m = partial(advance(b, step * r1), step * r1);
                let n = partial(advance(c, step * r2), step * r2);
                0.21 * (fundamental + self.level * mix * (m + n * hit * 0.72))
            }
            Model::Horn(scoop, detune, punch) => {
                let bend = step * (1. - scoop * hit * hit);
                let other = bend * (1. + detune);
                let x = saw_at(advance(b, bend), bend);
                let y = saw_at(advance(c, other), other);
                cutoff = 490. + tone * tone * 3600. + punch * (1. - hit) * 4400.;
                0.23 * (x + 0.72 * y + punch * 0.34 * fundamental)
            }
            Model::Wind(reed, air, speed) => {
                let lp = sine(advance(d, speed / rate));
                let shift = 0.011 * lp * (1. - hit);
                self.noise ^= self.noise << 13;
                self.noise ^= self.noise >> 17;
                self.noise ^= self.noise << 5;
                let noise = self.noise as i32 as f32 / i32::MAX as f32;
                cutoff = 880. + tone * tone * 4900.;
                0.21 * (sine(p + shift)
                    + reed * partial((p + shift) * 3., step * 3.)
                    + air * noise * (0.37 + hit))
            }
            Model::Stack(_, _, _) => {
                let [x, y, z] = self.chord.map(|r| r * step);
                let chord = partial(advance(b, x), x)
                    + partial(advance(c, y), y)
                    + partial(advance(d, z), z);
                0.13 * (fundamental + chord * 0.86)
            }
            Model::Pulse(speed, depth, ratio) => {
                let movement = sine(advance(d, beat_step * speed) - 0.25);
                let gate = 1. - depth * (0.5 - 0.5 * movement);
                let next = partial(advance(b, step * ratio), step * ratio);
                cutoff = 480. + 10500. * tone * tone * gate;
                gate * 0.28 * (next + saw_at(p, step))
            }
        };
        self.filter += (wave - self.filter) * (TAU * cutoff / rate).min(1.);
        Some(self.filter * amplitude)
    }
}

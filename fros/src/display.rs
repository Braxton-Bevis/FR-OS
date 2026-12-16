use super::*;
use slint::Model;
// Keys include layer, analysis revision and region so idle decks don't redraw.
#[derive(Clone, Copy, PartialEq)]
pub struct ImageKey {
    deck: usize,
    rev: usize,
    position: f64,
    span: f64,
    region: Option<(f64, f64)>,
}
const COLORS: [u32; 8] = [
    0xff463b, 0x28ccff, 0xa6ee32, 0xdc95f7, 0x36e580, 0xff972a, 0x5183ff, 0xffe34a,
];
fn tint(rgb: u32) -> Color {
    Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}
fn cover(t: &Track, art: &[Image]) -> Image {
    if t.id < art.len() {
        return art[t.id].clone();
    }
    if let Some(c) = &t.cover {
        return Image::from_rgba8(
            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                &c.rgba, c.width, c.height,
            ),
        );
    }
    Image::default()
}
const BARS: [usize; 5] = [16, 8, 4, 2, 1];
fn bar_ticks(t: &Track, start: f64, span: f64) -> ModelRc<Tick> {
    let mut ticks = vec![];
    if t.bpm > 0. {
        let first = (t.beat_at(start) / 4.).ceil() as i32;
        for bar in first.max(0)..first.saturating_add(32) {
            let time = t.seconds_at(bar as f64 * 4.);
            if time > start + span || time > t.duration {
                break;
            }
            ticks.push(Tick {
                pos: ((time - start) / span) as f32,
                number: format!("{:02}", bar + 1).into(),
            });
        }
    }
    list(ticks)
}
impl Core {
    pub fn render_lanes(&mut self, w: &Deck, tracks: &[Option<Arc<Track>>; 4], now: Instant) {
        if w.get_lanes().row_count() != self.channels {
            w.set_lanes(list(vec![Lane::default(); self.channels]));
            self.lane_cache = [None; 4];
        }
        let model = w.get_lanes();
        let f = &self.faces[0];
        for (d, track) in tracks.iter().take(self.channels).enumerate() {
            let Some(t) = track else {
                if self.lane_cache[d].take().is_some() {
                    model.set_row_data(d, Lane::default());
                }
                continue;
            };
            let mut lane = model.row_data(d).unwrap_or_default();
            let at = self.engine.visual_positions().seconds(d, now);
            let span = t.beat_length_at(at).max(0.001) * 4. * BARS[f.zoom] as f64;
            let start = at - span * HEAD;
            let value = |name| self.ctrl(d, name).get();
            let region = (value("loop_enabled") > 0.)
                .then(|| (value("loop_start_position"), value("loop_end_position")));
            let k = ImageKey {
                deck: d,
                rev: Arc::as_ptr(t) as usize,
                position: at,
                span,
                region,
            };
            let bpm = value("bpm");
            let elapsed = if f.elapsed {
                at
            } else {
                (t.duration - at).max(0.)
            };
            let time = format!("{}{}", if f.elapsed { "" } else { "−" }, clock(elapsed));
            let tempo = if bpm > 0. {
                format!("{bpm:.1}")
            } else {
                "—".to_string()
            };
            let playing = value("play") > 0.;
            let key = dj::key::Key::parse(&t.key)
                .map(|k| {
                    k.playing(value("pitch"), value("speed"), value("keylock") > 0.)
                        .name()
                        .to_string()
                })
                .unwrap_or_else(|| "—".into());
            if self.lane_cache[d] != Some(k) {
                let beat = t.beat_at(at).floor() as i32;
                lane.bar = if t.bpm > 0. {
                    format!("{:02}.{}", beat.div_euclid(4) + 1, beat.rem_euclid(4) + 1).into()
                } else {
                    "—".into()
                };
                lane.title = t.title.clone().into();
                lane.wave = wave::draw(t, start, span, Strip::Lane(self.channels), f.bands, region);
                lane.ticks = bar_ticks(t, start, span);
                self.lane_cache[d] = Some(k);
            } else if lane.time == time
                && lane.bpm == tempo
                && lane.playing == playing
                && lane.key == key
            {
                continue;
            }
            lane.time = time.into();
            lane.playing = playing;
            lane.bpm = tempo.into();
            lane.key = key.into();
            model.set_row_data(d, lane);
        }
    }
    pub fn render(&mut self, s: usize, w: &Deck, tracks: &[Option<Arc<Track>>; 4], now: Instant) {
        let d = self.active(s);
        w.set_channels(self.channels as i32);
        w.set_focused_player(self.focused_player);
        w.set_upper_playing(self.channels == 2 && (2..4).any(|i| self.ctrl(i, "play").get_bool()));
        let rows = self.channels > 0 && !self.focused_player;
        let other = self.active(1 - s);
        let reg = &self.reg;
        let group = deck_group(d);
        let value = |k: &str| reg.get(&group, k).unwrap().get();
        let f = &mut self.faces[s];
        let master = (0..4).find(|&n| reg.get(&deck_group(n), "sync_leader").unwrap().get_bool());
        let other = if f.reference == 1 {
            master.filter(|&m| m != d).unwrap_or(other)
        } else {
            other
        };
        w.set_phase_mode(f.reference == 2);
        w.set_page(f.page);
        w.set_tool(f.tool);
        w.set_shift(format!("{:+.1}", value("pitch")).into());
        w.set_jump(format!("{}", value("beatjump_size")).into());
        let range = value("rateRange");
        w.set_range_label(if range >= 1. {
            "WIDE".into()
        } else {
            format!("±{:.0}", range * 100.).into()
        });
        w.set_second_bank(reg.free(&group, "hotcue_page").get_bool());
        w.set_deck((d + 1) as i32);
        let alternate = d ^ if self.channels == 2 { 1 } else { 2 };
        w.set_alt((alternate + 1) as i32);
        w.set_other_on(reg.get(&deck_group(alternate), "play").unwrap().get_bool());
        w.set_playing(value("play") > 0.);
        w.set_sync_on(value("sync_enabled") > 0.);
        w.set_master(value("sync_leader") > 0.);
        w.set_mt(value("keylock") > 0.);
        w.set_quant(value("quantize") > 0.);
        w.set_stacked(f.stacked);
        w.set_elapsed(f.elapsed);
        w.set_reversed(value("reverse") > 0.);
        w.set_looping(value("loop_enabled") > 0.);
        w.set_loop_text(format!("LOOP   {}", value("beatloop_size")).into());
        w.set_cleared(f.clear);
        w.set_vu(value("VuMeter") as f32);
        w.set_clock(chrono::Local::now().format("%H:%M").to_string().into());
        let bars = BARS[f.zoom];
        w.set_zoom(format!("{bars} {}", if bars == 1 { "BAR" } else { "BARS" }).into());
        let msg = f
            .note
            .as_ref()
            .filter(|(_, since)| now.duration_since(*since) < Duration::from_millis(1700))
            .map_or("", |(msg, _)| msg.as_str());
        w.set_message(msg.into());
        let pos = self.engine.visual_positions();
        let at = pos.seconds(d, now);
        if f.page == 1 {
            let reference = tracks[other]
                .as_ref()
                .and_then(|t| dj::key::Key::parse(&t.key))
                .map(|k| {
                    let v = |name: &str| reg.get(&deck_group(other), name).unwrap().get();
                    k.playing(v("pitch"), v("speed"), v("keylock") > 0.)
                        .name()
                        .to_string()
                })
                .unwrap_or_default();
            let bpm = reg.get(&deck_group(other), "bpm").unwrap().get();
            w.set_match_deck((other + 1) as i32);
            w.set_preview_id(
                self.preview
                    .filter(|(side, _, _)| *side == s)
                    .map_or(-1, |(_, i, _)| i as i32),
            );
            w.set_preview_pos(reg.free(dj::preview::PREVIEW_GROUP, "playposition").get() as f32);
            w.set_preview_main(self.preview_main);
            f.browser.refresh(
                w,
                &mut self.library,
                tracks[d].as_ref().map(|t| t.id),
                reference,
                bpm,
            );
        }
        if f.page == 2 {
            w.set_route(format!("Master   {}", self.engine.status()).into());
            let get = |k| reg.get("[App]", k).unwrap().get();
            w.set_health(format!("Audio load   {:.1}%     •     Overloads   {:.0}     •     UI update   {:.1} ms     •     RT priority denied   {}",get("audio_latency_usage"),get("audio_latency_overload_count"),self.frame_ms,self.engine.realtime_denied()).into());
            w.set_monitor(monitor(w, None).into());
            w.set_rig(
                self.midi
                    .as_ref()
                    .map_or_else(
                        || self.rig.status(),
                        |n| {
                            format!(
                                "{}    /    RX {}    /    Windows MIDI input",
                                n.label(),
                                n.last
                            )
                        },
                    )
                    .into(),
            );
            let count = value("stem_count") as usize;
            w.set_stem_state(if count < 4 {
                "Original mix    /    No prepared stems".into()
            } else {
                format!("Stems ready    /    {count} channels    •    Tap a part to mute").into()
            });
            w.set_muted(list(
                (0..4)
                    .map(|i| reg.free(&dj::stem_group(d, i), "mute").get_bool())
                    .collect(),
            ));
        }
        let Some(t) = tracks[d].as_deref() else {
            w.set_track("Select a track".into());
            w.set_artist("Browse to load".into());
            w.set_art(Image::default());
            w.set_main_wave(Image::default());
            w.set_overview(Image::default());
            w.set_ref_wave(Image::default());
            w.set_pads(Default::default());
            w.set_ticks(Default::default());
            w.set_time("--:--".into());
            w.set_track_number("—".into());
            w.set_playing_key("—".into());
            w.set_minutes(Default::default());
            w.set_fraction("".into());
            w.set_bars("—".into());
            w.set_beat(-1);
            w.set_tempo("—".into());
            w.set_orig("—".into());
            w.set_duration("—".into());
            w.set_music_key("—".into());
            w.set_source_name("LOCAL".into());
            w.set_progress(0.);
            f.last = None;
            f.ref_last = None;
            return;
        };
        w.set_source_name(
            if t.id < self.library.covers.len() {
                "DEV   /   DEMO"
            } else {
                "LOCAL   /   FILE"
            }
            .into(),
        );
        w.set_track(t.title.clone().into());
        w.set_track_number(format!("{:02}", t.id + 1).into());
        w.set_playing_key(
            dj::key::Key::parse(&t.key)
                .map(|k| {
                    k.playing(value("pitch"), value("speed"), value("keylock") > 0.)
                        .name()
                        .to_string()
                })
                .unwrap_or_else(|| "—".into())
                .into(),
        );
        w.set_artist(t.artist.clone().into());
        if f.page == 3 {
            w.set_channel(value("volume") as f32);
            w.set_pfl(value("pfl") > 0.);
            w.set_slip(value("slip_enabled") > 0.);
            let format = if let Some(a) = &t.audio {
                format!("{} Hz", a.sample_rate)
            } else {
                "Decoding".into()
            };
            let grid = if t.grid.is_dynamic() {
                "Variable grid"
            } else if t.bpm > 0. {
                "Fixed grid"
            } else {
                "Analysing"
            };
            w.set_detail(
                [
                    format.as_str(),
                    grid,
                    t.genre.as_str(),
                    t.album.as_str(),
                    t.info.label.as_str(),
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("    •    ")
                .into(),
            );
            w.set_path_text(match &t.source {
                dj::Source::File(p) if t.id >= self.library.covers.len() => {
                    p.display().to_string().into()
                }
                _ => "Fundravers    /    Development recording".into(),
            });
        }
        let time = if f.elapsed {
            at
        } else {
            (t.duration - at).max(0.)
        };
        w.set_time(clock(time).into());
        w.set_fraction(format!(".{:03}", (time.abs().fract() * 1000.) as u32).into());
        w.set_duration(clock(t.duration).into());
        w.set_music_key(key(t).into());
        let bpm = value("bpm");
        w.set_tempo(if bpm > 0. {
            format!("{bpm:.1}").into()
        } else {
            "—".into()
        });
        w.set_orig(if t.bpm > 0. {
            format!("{:.1}", t.bpm).into()
        } else {
            "—".into()
        });
        w.set_pitch(format!("{:+.2}%", (value("speed") - 1.) * 100.).into());
        let beat = t.beat_at(at).floor() as i32;
        w.set_bars(if t.bpm > 0. {
            format!("{:02}", beat.div_euclid(4) + 1).into()
        } else {
            "—".into()
        });
        w.set_beat(if t.bpm > 0. { beat.rem_euclid(4) } else { -1 });
        let duration = t.duration.max(0.01);
        w.set_progress((at / duration).clamp(0., 1.) as f32);
        let span = t.beat_length_at(at).max(0.001) * 4. * bars as f64;
        let start = at - span * HEAD;
        let region = if value("loop_enabled") > 0. {
            Some((value("loop_start_position"), value("loop_end_position")))
        } else {
            None
        };
        let k = ImageKey {
            deck: d,
            rev: t as *const Track as usize,
            position: at,
            span,
            region,
        };
        if f.page <= 1
            && f.last
                .is_none_or(|prev| prev.rev != k.rev || prev.deck != d || prev.region != region)
        {
            w.set_art(cover(t, &self.library.covers));
            let step = (duration / 600.).ceil().max(1.) * 60.;
            w.set_minutes(list(
                (1..=10)
                    .map(|i| i as f64 * step)
                    .take_while(|&sec| sec < duration * 0.97)
                    .map(|sec| Tick {
                        pos: (sec / duration) as f32,
                        number: clock(sec).into(),
                    })
                    .collect(),
            ));
            w.set_overview(wave::draw(
                t,
                0.,
                duration,
                Strip::Overview,
                f.bands,
                region,
            ));
        }
        if f.page > 1 {
            return;
        }
        if f.page == 1 || rows {
            f.last = Some(ImageKey { position: -1., ..k });
        } else if f.last != Some(k) {
            w.set_main_wave(wave::draw(t, start, span, Strip::Main, f.bands, region));
            w.set_ticks(bar_ticks(t, start, span));
            f.last = Some(k);
        }
        let offset = if reg.free(&group, "hotcue_page").get_bool() {
            8
        } else {
            0
        };
        let pads: Vec<Pad> = (offset..offset + 8)
            .map(|i| {
                let yes = value(&format!("hotcue_{}_enabled", i + 1)) > 0.;
                let time = value(&format!("hotcue_{}_position", i + 1));
                let color = t
                    .info
                    .hotcues
                    .iter()
                    .find(|c| c.number == i)
                    .and_then(|c| c.color)
                    .unwrap_or(COLORS[i % 8]);
                Pad {
                    name: ((b'A' + i as u8) as char).to_string().into(),
                    stamp: if yes { clock(time).into() } else { "+".into() },
                    tint: tint(if yes { color } else { 0x617082 }),
                    fraction: if yes { (time / duration) as f32 } else { -1. },
                    here: if yes {
                        ((time - start) / span) as f32
                    } else {
                        -1.
                    },
                }
            })
            .collect();
        // Retain pad widgets across animation frames, including while pressed.
        let old = w.get_pads();
        if old.row_count() != pads.len() {
            w.set_pads(list(pads));
        } else {
            for (i, pad) in pads.into_iter().enumerate() {
                if old.row_data(i).as_ref() != Some(&pad) {
                    old.set_row_data(i, pad);
                }
            }
        }
        if f.page == 0 && f.stacked && !rows {
            let label = match f.reference {
                1 if master == Some(other) => "MASTER",
                1 => "ALT REF",
                2 => "PHASE",
                _ => "REF",
            };
            w.set_reference(format!("{label}  {}", other + 1).into());
            if let Some(r) = &tracks[other] {
                let pos = pos.seconds(other, now);
                let beat = r.beat_at(pos).floor() as i32;
                w.set_ref_bar(if r.bpm > 0. {
                    format!("{:02}.{}", beat.div_euclid(4) + 1, beat.rem_euclid(4) + 1).into()
                } else {
                    "—".into()
                });
                if f.reference == 2 {
                    let delta = (r.beat_at(pos) - t.beat_at(at) + 0.5).rem_euclid(1.) - 0.5;
                    let valid = r.bpm > 0. && t.bpm > 0.;
                    w.set_phase(if valid { delta as f32 } else { 0. });
                    w.set_phase_text(if valid {
                        format!("DECK {}    {delta:+.3} BEATS", other + 1).into()
                    } else {
                        "GRID PENDING".into()
                    });
                    return;
                }
                let span = span * r.beat_length_at(pos) / t.beat_length_at(at);
                let rk = ImageKey {
                    deck: other,
                    rev: Arc::as_ptr(r) as usize,
                    position: pos,
                    span,
                    region: None,
                };
                if f.ref_last != Some(rk) {
                    w.set_ref_wave(wave::draw(
                        r,
                        pos - span * HEAD,
                        span,
                        Strip::Reference,
                        f.bands,
                        None,
                    ));
                    f.ref_last = Some(rk);
                }
            } else {
                w.set_ref_bar("—".into());
                w.set_ref_wave(Image::default());
                w.set_phase(0.);
                w.set_phase_text("NO TRACK".into());
                f.ref_last = None;
            }
        }
    }
}

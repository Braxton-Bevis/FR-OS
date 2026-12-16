//! Exercise the bundled FLX10 mapping against the running engine. No virtual
//! message is written to a device, even when real MIDI discovery is enabled.
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use opendj_control::ControlRegistry;
use opendj_controllers::{Controller, Controllers, Mapping};

const FILE: &str = "Pioneer-DDJ-FLX10.opendj-mapping";

pub struct Rig {
    sim: Result<Controller, String>,
    devices: Option<Controllers>,
    cue_up: [Option<Instant>; 4],
    rx: String,
    tx: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take(3)
        .map(|v| format!("{v:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

impl Rig {
    pub fn new(reg: Arc<ControlRegistry>) -> Self {
        Self::open(reg, std::env::var("FROS_HARDWARE").as_deref() == Ok("1"))
    }

    fn open(reg: Arc<ControlRegistry>, hardware: bool) -> Self {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../res/controllers");
        reg.free("[Library]", "focused_widget").set(3.0);
        for key in ["deck3", "deck4"] {
            reg.free("[Controller]", key);
        }
        let sim = Mapping::load(&dir.join(FILE))
            .and_then(|m| Controller::new("FR-OS Virtual FLX10", m, reg.clone()))
            .and_then(|c| match c.errors().first() {
                Some(error) => Err(error.clone()),
                None => Ok(c),
            });
        let devices = hardware.then(|| {
            let all = Controllers::start(reg, dir, Default::default(), Default::default());
            all.set_monitor(true);
            all
        });
        Self {
            sim,
            devices,
            cue_up: [None; 4],
            rx: "—".into(),
            tx: "—".into(),
        }
    }

    /// `deck` is the zero-based destination, including for a layer change.
    pub fn send(&mut self, deck: usize, action: &str) {
        let Ok(sim) = &mut self.sim else { return };
        if deck >= self.cue_up.len() {
            return;
        }
        let note = match action {
            "play" => 0x0B,
            "cue" => 0x0C,
            "drums" => 0x0D,
            "vocal" => 0x0E,
            "inst" => 0x0F,
            "layer" => 0x3C,
            _ => return,
        };
        let channel = 0x90 + deck as u8;
        let down = [channel, note, 0x7F];
        self.rx = format!("SIM {}", hex(&down));
        sim.receive(&down);
        if action == "cue" {
            // Momentary controls have to span at least one audio buffer.
            self.cue_up[deck] = Some(Instant::now() + Duration::from_millis(85));
        } else {
            sim.receive(&[channel, note, 0]);
        }
    }

    pub fn tick(&mut self) {
        if let Some(devices) = &self.devices {
            if let Some((port, bytes)) = devices.take_monitored().last() {
                self.rx = format!("{port} {}", hex(bytes));
            }
        }
        let Ok(sim) = &mut self.sim else { return };
        let now = Instant::now();
        for (deck, due) in self.cue_up.iter_mut().enumerate() {
            if due.is_some_and(|deadline| deadline <= now) {
                sim.receive(&[0x90 + deck as u8, 0x0C, 0]);
                *due = None;
            }
        }
        sim.poll(now);
        if let Some(last) = sim.take_output().last() {
            self.tx = hex(last);
        }
    }

    pub fn status(&self) -> String {
        let connection = match &self.devices {
            None => "Virtual FLX10",
            Some(devices) if devices.connected().iter().any(|d| d.file == FILE) => "FLX10 mapped",
            Some(_) => "FLX10 offline",
        };
        if let Err(reason) = &self.sim {
            return format!("{connection}  •  Simulator error: {reason}");
        }
        format!("{connection}  •  RX {}  •  SIM TX {}", self.rx, self.tx)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Ok(sim) = &mut self.sim {
            sim.shutdown();
        }
        if let Some(devices) = &self.devices {
            devices.set_monitor(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_flx10_routes_layers_transport_stems_and_leds() {
        let reg = ControlRegistry::new();
        let _engine = opendj_engine::engine::Engine::new(&reg, 44_100.0);
        let mut rig = Rig::open(reg.clone(), false);
        let on = |g, k| reg.get(g, k).unwrap().get_bool();
        rig.tick();
        assert!(rig.sim.is_ok(), "{}", rig.status());
        assert_ne!(rig.tx, "—");
        rig.send(2, "layer");
        rig.send(3, "layer");
        rig.send(2, "play");
        rig.send(0, "layer");
        assert!(!on("[Controller]", "deck3"));
        assert!(on("[Controller]", "deck4"));
        assert!(!on("[Channel1]", "play"));
        assert!(on("[Channel3]", "play"));
        rig.send(1, "cue");
        assert!(on("[Channel2]", "cue_default"));
        rig.cue_up[1] = Some(Instant::now());
        rig.tick();
        assert!(!on("[Channel2]", "cue_default"));
        reg.get("[Channel4]", "stem_count").unwrap().set(5.0);
        rig.send(3, "drums");
        assert!(on("[Channel4_Stem1]", "mute"));
        assert!(on("[Channel4_Stem5]", "mute"));
        assert!(!on("[Channel4_Stem2]", "mute"));
        rig.send(3, "inst");
        assert!(on("[Channel4_Stem2]", "mute"));
        assert!(on("[Channel4_Stem3]", "mute"));
        assert!(!on("[Channel4_Stem4]", "mute"));
        rig.send(3, "vocal");
        assert!(on("[Channel4_Stem4]", "mute"));
        assert!(rig.status().contains("93 0E 7F"));
        let sim = rig.sim.as_mut().unwrap();
        assert!(sim.take_output().iter().any(|m| m[..] == [0x93, 0x0E, 0]));
        assert!(sim.errors().is_empty());
    }
}

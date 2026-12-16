//! The desktop host supplies Windows short MIDI input over a private pipe.
//! Only the FLX10 launcher can route mapping feedback to a matched MIDI port.
use super::*;
use opendj_controllers::{Controller, Mapping};
use std::io::BufRead;

pub struct WindowsMidi {
    map: Controller,
    flx: bool,
    duplex: bool,
    messages: mpsc::Receiver<String>,
    status: &'static str,
    pub last: String,
}

fn packet(text: &str) -> Option<[u8; 3]> {
    if text.len() != 6 || !text.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let [a, b, c, _] = u32::from_str_radix(text, 16).ok()?.to_le_bytes();
    ((0x80..=0xef).contains(&a) && b < 128 && c < 128).then_some([a, b, c])
}

impl WindowsMidi {
    fn mapping(reg: Arc<ControlRegistry>, flx: bool) -> Result<Controller, String> {
        let name = if flx {
            "Pioneer DDJ-FLX10"
        } else {
            "Numark NS6II"
        };
        let filename = if flx {
            "Pioneer-DDJ-FLX10.opendj-mapping"
        } else {
            "Numark NS6II.opendj-mapping"
        };
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../res/controllers")
            .join(filename);
        let map = Controller::new(name, Mapping::load(&path)?, reg)?;
        if let Some(e) = map.errors().first() {
            return Err(e.to_string());
        }
        Ok(map)
    }
    pub fn open(
        reg: Arc<ControlRegistry>,
        ui: mpsc::Sender<String>,
    ) -> Result<Option<Self>, String> {
        let flx = std::env::var("FROS_FLX10").as_deref() == Ok("1");
        let enabled = flx || std::env::var("FROS_NS6II").as_deref() == Ok("1");
        if !enabled && std::env::var("FROS_PRIVATE_X").as_deref() != Ok("1") {
            return Ok(None);
        }
        let (tx, messages) = mpsc::sync_channel(1024);
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                if line.starts_with("SOURCE ") || line.starts_with("DECK ") {
                    if ui.send(line).is_err() {
                        return;
                    }
                } else if enabled && tx.send(line).is_err() {
                    return;
                }
            }
            let _ = tx.send("CLOSED".into());
        });
        if !enabled {
            return Ok(None);
        }
        let map = Self::mapping(reg, flx)?;
        Ok(Some(Self {
            map,
            flx,
            duplex: false,
            messages,
            status: "STARTING",
            last: String::new(),
        }))
    }
    pub fn label(&self) -> String {
        format!(
            "{}   /   {}{}",
            if self.flx { "FLX10" } else { "NS6II" },
            self.status,
            if self.duplex { "   +   LED OUT" } else { "" }
        )
    }
    pub fn tick(&mut self, reg: &Arc<ControlRegistry>) -> Option<usize> {
        let mut focus = None;
        let mut movement = 0.;
        for line in self.messages.try_iter().take(256) {
            let Some(bytes) = packet(&line) else {
                self.status = match line.as_str() {
                    "WAIT" => "WAITING FOR USB",
                    "OPEN" | "DUPLEX" => "MIDI OPEN",
                    "BUSY" => "PORT BUSY",
                    "CLOSED" => "BRIDGE CLOSED",
                    _ => continue,
                };
                self.duplex = line == "DUPLEX";
                if self.flx && matches!(line.as_str(), "OPEN" | "DUPLEX") {
                    self.map.shutdown();
                    if let Ok(map) = Self::mapping(reg.clone(), true) {
                        self.map = map;
                    }
                }
                self.last.clear();
                eprintln!("{}", self.label());
                continue;
            };
            if self.status != "MIDI OPEN" && self.status != "MIDI ACTIVE" {
                continue;
            }
            let [status, n, v] = bytes;
            if self.status != "MIDI ACTIVE" {
                eprintln!(
                    "{} first MIDI input {status:02X} {n:02X} {v:02X}",
                    self.label()
                );
            }
            self.status = "MIDI ACTIVE";
            self.last = format!("{status:02X} {n:02X} {v:02X}");
            if self.flx {
                if (0x90..=0x93).contains(&status) && n == 0x3c && v > 0 {
                    focus = Some((status & 1) as usize);
                }
                self.map.receive(&bytes);
                if status == 0xb6 && (n == 0x40 || n == 0x64) {
                    let delta = reg.free("[Library]", "MoveVertical");
                    movement += delta.get();
                    delta.set(0.);
                }
                continue;
            }
            if (0x90..=0x93).contains(&status) && (n == 8 || (v > 0 && n <= 1)) {
                let d = usize::from(status - 0x90);
                reg.free("[Controller]", bank(d % 2)).set_bool(d >= 2);
                focus = Some(d % 2);
            }
            // Latch brief load presses until the engine client's next poll.
            if matches!(status, 0x8f | 0x9f) && (2..=5).contains(&n) {
                if status == 0x9f && v > 0 {
                    let d = usize::from(n - 2);
                    reg.free(&deck_group(d), "LoadSelectedTrack").set(1.);
                }
                continue;
            }
            if status == 0xbf && n <= 1 {
                movement += (if v == 1 { 1. } else { -1. }) * if n == 1 { 5. } else { 1. };
                continue;
            }
            self.map.receive(&bytes);
        }
        if movement != 0. {
            reg.free("[Library]", "MoveVertical").set(movement);
        }
        self.map.poll(Instant::now());
        self.flush();
        focus
    }
    fn flush(&mut self) {
        let output = self.map.take_output();
        if !self.duplex {
            return;
        }
        use std::io::Write;
        let mut pipe = std::io::stdout().lock();
        for bytes in output {
            if let [status, n, v] = bytes.as_slice() {
                let _ = writeln!(pipe, "MIDI{v:02X}{n:02X}{status:02X}");
            }
        }
    }
}
impl Drop for WindowsMidi {
    fn drop(&mut self) {
        self.map.shutdown();
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flx10_pipe() {
        let reg = ControlRegistry::new();
        let _engine = dj::engine::Engine::new(&reg, 48000.);
        reg.free("[Library]", "focused_widget").set(3.);
        let (tx, messages) = mpsc::channel();
        let mut input = WindowsMidi {
            map: WindowsMidi::mapping(reg.clone(), true).unwrap(),
            flx: true,
            duplex: false,
            messages,
            status: "STARTING",
            last: String::new(),
        };
        for s in [
            "OPEN", "7F3C92", "7F0B92", "000B92", "0140B6", "7F4896", "004896",
        ] {
            tx.send(s.to_string()).unwrap();
        }
        assert_eq!(input.tick(&reg), Some(0));
        assert!(input.map.errors().is_empty(), "{:?}", input.map.errors());
        assert!(reg.free("[Controller]", "deck3").get_bool());
        assert!(reg.free("[Channel3]", "play").get_bool());
        assert!(!reg.free("[Channel1]", "play").get_bool());
        assert!(reg.free("[Channel3]", "LoadSelectedTrack").get_bool());
        assert!(reg.free("[Library]", "MoveVertical").get() > 0.);
    }
    #[test]
    fn ns6ii_pipe() {
        let reg = ControlRegistry::new();
        let _engine = dj::engine::Engine::new(&reg, 48000.);
        let (tx, messages) = mpsc::channel();
        let mut input = WindowsMidi {
            map: WindowsMidi::mapping(reg.clone(), false).unwrap(),
            flx: false,
            duplex: false,
            messages,
            status: "STARTING",
            last: String::new(),
        };
        for s in [
            "OPEN", "7F0892", "7F0092", "000082", "0100BF", "0100BF", "7F029F", "00028F",
        ] {
            tx.send(s.to_string()).unwrap();
        }
        assert_eq!(input.tick(&reg), Some(0));
        assert!(input.map.errors().is_empty(), "{:?}", input.map.errors());
        assert!(reg.free("[Controller]", "deck3").get_bool());
        assert!(reg.free("[Channel3]", "play").get_bool());
        assert!(!reg.free("[Channel1]", "play").get_bool());
        assert!(reg.free("[Channel1]", "LoadSelectedTrack").get_bool());
        assert_eq!(reg.free("[Library]", "MoveVertical").get(), 2.);
        assert!(packet("7F8091").is_none());
        assert!(packet("OPEN").is_none());
    }
}

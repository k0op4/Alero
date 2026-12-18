//! A paired phone controlling and watching this computer (ADR-0011). Everything here arrives as `pb.x.*`
//! app messages from a paired device (the engine already refuses anyone else) and is carried out only while the
//! user has switched on "Control remoto" in Alero (a file in the data folder, off by default). While a phone
//! watches the screen or drives the input, a toast says so.
//!
//! Messages (all JSON bodies; Protocol.md §6.2):
//!   phone -> PC   pb.x.remote.{move,button,click,scroll,key,text,media,power}   pb.x.screen.{start,keepalive,ack,stop}
//!                 pb.x.shot.request   pb.x.pcmedia.watch
//!   PC -> phone   pb.x.info (battery, capabilities, allowed)   pb.x.screen.frame   pb.x.pcmedia.state
//!                 pb.x.remote.denied   (a screenshot is a normal file transfer)

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use pb_core::engine::{Engine, PeerState};
use serde_json::{json, Value};

use crate::sys;

/// Frames must fit one app message (256 KiB after base64).
const MAX_JPEG: usize = 170_000;
const SESSION_IDLE: Duration = Duration::from_secs(15);
const WATCH_IDLE: Duration = Duration::from_secs(25);

struct Screen {
    peer: String,
    width: u32,
    fps: u32,
    monitor: usize,
    /// The viewer draws the pointer itself from `pb.x.screen.cursor`, so pictures go without it.
    cursor: bool,
    last_keepalive: Instant,
    inflight: u32,
    last_ack: Instant,
    gen: u64,
}

pub struct Remote {
    data: PathBuf,
    device: Value,
    allowed: Mutex<(Option<SystemTime>, bool)>,
    noticed: Mutex<HashMap<String, Instant>>,
    denied: Mutex<HashMap<String, Instant>>,
    screen: Mutex<Option<Screen>>,
    watchers: Mutex<HashMap<String, Instant>>,
    watching: Mutex<bool>,
    pushed: Mutex<HashMap<String, Value>>,
    /// The desktop picture sent to phones: (its file's name, size and date; base64 JPEG).
    wall: Mutex<(String, String)>,
    next_gen: Mutex<u64>,
    held: Mutex<HashMap<(String, String), Instant>>,
}

/// Where screenshots wait to be sent: inside the user's own data folder, never a shared /tmp.
fn captures_dir(data: &std::path::Path) -> std::io::Result<PathBuf> {
    let dir = data.join("captures");
    let mut make = std::fs::DirBuilder::new();
    make.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    make.create(&dir)?;
    Ok(dir)
}

fn jpeg(w: u32, h: u32, bgra: &[u8], quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality).encode(bgra, w as u16, h as u16, jpeg_encoder::ColorType::Bgra).ok()?;
    Some(out)
}

/// Cheap fingerprint of a frame (a sample of its bytes), to skip sending a picture that did not change.
fn fingerprint(rgb: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in rgb.iter().step_by(83) {
        h = (h ^ *b as u64).wrapping_mul(0x100000001b3);
    }
    h
}

impl Remote {
    pub fn new(data: PathBuf) -> Arc<Self> {
        sys::init();
        Arc::new(Self {
            data,
            device: sys::device_metadata(),
            allowed: Mutex::new((None, false)),
            noticed: Mutex::new(HashMap::new()),
            denied: Mutex::new(HashMap::new()),
            screen: Mutex::new(None),
            watchers: Mutex::new(HashMap::new()),
            watching: Mutex::new(false),
            pushed: Mutex::new(HashMap::new()),
            wall: Mutex::new((String::from("-"), String::new())),
            next_gen: Mutex::new(0),
            held: Mutex::new(HashMap::new()),
        })
    }

    /// The user's switch: `{"allow": true}` in `remote.json`, written by the Alero window. Re-read when it changes.
    pub fn allowed(&self) -> bool {
        let path = self.data.join("remote.json");
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let mut c = self.allowed.lock().unwrap();
        if c.0 != mtime || mtime.is_none() {
            let on = std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .is_some_and(|v| v["allow"] == true);
            *c = (mtime, on);
        }
        c.1
    }

    /// What this computer tells a phone about itself (basic facts are shared with any paired device; the
    /// `remote.allowed` flag tells the phone whether the controls below would be obeyed).
    pub fn info(&self, engine: &Engine) -> Value {
        #[cfg(windows)]
        let (os, version) = ("Windows", crate::win::os_version());
        #[cfg(target_os = "linux")]
        let (os, version) = (crate::linux::os_version(), String::new());
        #[cfg(not(any(windows, target_os = "linux")))]
        let (os, version) = (std::env::consts::OS, String::new());
        let (w, h) = sys::screen_size();
        let name = engine.name();
        let mut v = json!({
            "kind": "desktop",
            "model": self.device["model"].as_str().filter(|m| !m.is_empty()).unwrap_or(name.as_str()),
            "manufacturer": self.device["manufacturer"],
            "product": self.device["product"],
            "screen": {"w": w, "h": h},
            "os": os,
            "osVersion": version,
            "remote": {
                "allowed": self.allowed(),
                "input": sys::CAPS.input,
                "screen": sys::CAPS.screen,
                "media": sys::CAPS.media,
                "power": sys::CAPS.power,
                "screenNote": sys::screen_note(),
            },
        });
        if self.device["product"] == "83FS" {
            v["screen"]["bodyWidthMm"] = json!(359.2);
            v["screen"]["bodyHeightMm"] = json!(235.8);
            v["screen"]["depthMm"] = json!(19.9);
        }
        v["battery"] = match sys::battery() {
            Some((level, charging)) => json!({"level": level, "charging": charging}),
            None => json!({"level": -1}),
        };
        v
    }

    fn peer_name(engine: &Engine, id: &str) -> String {
        engine.peers().into_iter().find(|p| p.id == id).map(|p| p.name).filter(|n| !n.is_empty()).unwrap_or_else(|| crate::lang::t("Un dispositivo", "A device").into())
    }

    /// Tells the user, at most once every ten minutes per phone, that it is driving this computer.
    fn notice(&self, engine: &Engine, peer: &str, what: &str) {
        let mut n = self.noticed.lock().unwrap();
        if n.get(peer).is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
            return;
        }
        n.insert(peer.to_string(), Instant::now());
        #[cfg(any(windows, target_os = "linux"))]
        crate::platform::toast(crate::lang::t("Control remoto", "Remote control"), &format!("{} {what}", Self::peer_name(engine, peer)));
        #[cfg(not(any(windows, target_os = "linux")))]
        let _ = (engine, what);
    }

    fn deny(&self, engine: &Engine, peer: &str, reason: &str) {
        let mut d = self.denied.lock().unwrap();
        let key = format!("{peer}/{reason}");
        // A UAC prompt or a locked screen can last minutes: remind rarely.
        let every = Duration::from_secs(if reason == "secure_desktop" { 20 } else { 5 });
        if d.get(&key).is_some_and(|t| t.elapsed() < every) {
            return;
        }
        d.insert(key, Instant::now());
        let _ = engine.send_message(peer, "pb.x.remote.denied", json!({"reason": reason}));
    }

    /// Pushes this computer's info to every connected paired phone whose copy is outdated.
    /// The wallpaper too: a new desktop picture reaches the phones within the 30 s of the status loop.
    pub fn push_info(&self, engine: &Engine, only: Option<&str>) {
        let info = self.info(engine);
        let wall = self.wallpaper();
        let stamp = json!([info, fingerprint(wall.as_bytes())]);
        let mut pushed = self.pushed.lock().unwrap();
        for p in engine.peers() {
            if !p.trusted || p.state != PeerState::Connected || only.is_some_and(|o| o != p.id) {
                continue;
            }
            if only.is_none() && pushed.get(&p.id) == Some(&stamp) {
                continue;
            }
            if engine.send_message(&p.id, "pb.x.info", info.clone()).is_ok() {
                if !wall.is_empty() {
                    let _ = engine.send_message(&p.id, "pb.x.wallpaper", json!({"jpeg": wall}));
                }
                pushed.insert(p.id, stamp.clone());
            }
        }
    }

    /// This computer's desktop picture (base64 JPEG), made again only when its file changes; the stock picture when
    /// it cannot be read.
    fn wallpaper(&self) -> String {
        let file = sys::wallpaper_file();
        let key = file
            .as_ref()
            .and_then(|p| p.metadata().ok().map(|m| format!("{}|{}|{:?}", p.display(), m.len(), m.modified().ok())))
            .unwrap_or_default();
        let mut w = self.wall.lock().unwrap();
        if w.0 != key {
            // 960 px is sharp on a phone; a busy picture that does not fit a message goes smaller.
            let jpeg = file.and_then(|p| sys::picture_jpeg(&p, 960).or_else(|| sys::picture_jpeg(&p, 640)));
            let stock = || self.device["stockJpeg"].as_str().unwrap_or_default().to_string();
            *w = (key, jpeg.map(|b| STANDARD.encode(b)).unwrap_or_else(stock));
        }
        w.1.clone()
    }

    /// Every 30 s: battery and the switch may have changed. Cheap (one power query).
    pub fn spawn_status(self: &Arc<Self>, engine: Arc<Engine>) {
        let guard = self.clone();
        let owner = engine.clone();
        thread::spawn(move || loop {
            thread::sleep(Duration::from_secs(1));
            // Nothing held (almost always): skip reading peers.json from disk every second.
            if guard.held.lock().unwrap().is_empty() {
                continue;
            }
            let online: Vec<_> = owner.peers().into_iter().filter(|p| p.trusted && p.state == PeerState::Connected).map(|p| p.id).collect();
            let allowed = guard.allowed();
            guard.held.lock().unwrap().retain(|(peer, button), at| {
                let keep = allowed && online.contains(peer) && at.elapsed() < Duration::from_secs(8);
                if !keep { sys::button(button, false); }
                keep
            });
        });
        let me = self.clone();
        thread::spawn(move || loop {
            thread::sleep(Duration::from_secs(30));
            me.push_info(&engine, None);
        });
    }

    /// Returns true when the message was ours (it is then not forwarded to the window).
    pub fn handle(self: &Arc<Self>, engine: &Arc<Engine>, peer: &str, kind: &str, b: &Value) -> bool {
        if kind.starts_with("pb.x.pcfs.") {
            return crate::pc_files::handle(engine, peer, kind, b, &self.data);
        }
        if kind == "pb.x.info.request" {
            self.pushed.lock().unwrap().remove(peer);
            self.push_info(engine, Some(peer));
            return true;
        }
        if kind == "pb.x.pcmedia.unwatch" {
            self.watchers.lock().unwrap().remove(peer);
            return true;
        }
        let ours = kind.starts_with("pb.x.remote.")
            || kind.starts_with("pb.x.screen.")
            || kind == "pb.x.shot.request"
            || kind == "pb.x.pcmedia.watch";
        if !ours {
            return false;
        }
        // As pc_files: input and the screen only for a phone that is paired and connected right now.
        if !engine.peers().iter().any(|p| p.id == peer && p.trusted && p.state == PeerState::Connected) {
            return true;
        }
        if !self.allowed() {
            self.deny(engine, peer, "not_allowed");
            return true;
        }
        if kind.starts_with("pb.x.remote.") && kind != "pb.x.remote.keepalive" && sys::secure_desktop() {
            // A UAC prompt: Windows drops our input until the user answers it on the computer. Say so.
            self.deny(engine, peer, "secure_desktop");
            return true;
        }
        let f = |k: &str| b[k].as_f64().unwrap_or(0.0);
        let s = |k: &str| b[k].as_str().unwrap_or("");
        match kind {
            "pb.x.remote.move" => {
                self.notice(engine, peer, crate::lang::t("controla este equipo", "is controlling this computer"));
                sys::move_by(f("dx").round().clamp(-3000.0, 3000.0) as i32, f("dy").round().clamp(-3000.0, 3000.0) as i32)
            }
            "pb.x.remote.keepalive" => {
                for ((id, _), at) in self.held.lock().unwrap().iter_mut() {
                    if id == peer { *at = Instant::now(); }
                }
            }
            "pb.x.remote.button" => {
                let button = s("button");
                if matches!(button, "left" | "right" | "middle") {
                    self.notice(engine, peer, crate::lang::t("controla este equipo", "is controlling this computer"));
                    let down = b["down"] == true;
                    let key = (peer.to_owned(), button.to_owned());
                    let mut held = self.held.lock().unwrap();
                    if down { held.insert(key, Instant::now()); } else { held.remove(&key); }
                    sys::button(button, down);
                }
            },
            "pb.x.remote.click" => {
                self.notice(engine, peer, crate::lang::t("controla este equipo", "is controlling this computer"));
                for _ in 0..b["count"].as_u64().unwrap_or(1).clamp(1, 2) {
                    sys::button(s("button"), true);
                    sys::button(s("button"), false);
                }
            }
            "pb.x.remote.scroll" => {
                self.notice(engine, peer, crate::lang::t("controla este equipo", "is controlling this computer"));
                sys::scroll(f("dy").clamp(-50.0, 50.0), f("dx").clamp(-50.0, 50.0))
            }
            "pb.x.remote.key" => {
                self.notice(engine, peer, crate::lang::t("usa el teclado de este equipo", "is using this computer's keyboard"));
                let mods: Vec<String> = b["mods"].as_array().map(|a| a.iter().filter_map(|m| m.as_str().map(String::from)).collect()).unwrap_or_default();
                sys::key(s("key"), &mods);
            }
            "pb.x.remote.text" => {
                self.notice(engine, peer, crate::lang::t("usa el teclado de este equipo", "is using this computer's keyboard"));
                sys::text(s("text"));
            }
            "pb.x.remote.media" => {
                self.notice(engine, peer, crate::lang::t("controla este equipo", "is controlling this computer"));
                // "volume" comes with the level (0..100) from the phone's bar; the rest are keys.
                match (s("action"), b["value"].as_f64()) {
                    ("volume", Some(v)) => {
                        // Like the system's own slider: moving it is asking to hear it.
                        if sys::muted(false) == Some(true) { sys::set_muted(false, false); }
                        sys::set_volume(v as f32 / 100.0);
                    }
                    (action, _) => { sys::media_key(action); }
                }
            }
            "pb.x.remote.power" => {
                self.notice(engine, peer, crate::lang::t("controla este equipo", "is controlling this computer"));
                // The phone asks for confirmation first; the PC locks, sleeps or shuts down.
                let ok = sys::power(s("action"));
                let _ = engine.send_message(peer, "pb.x.remote.power.result", json!({"action": s("action"), "ok": ok}));
            }
            "pb.x.screen.start" => self.start_screen(engine, peer, b),
            "pb.x.screen.keepalive" => {
                if let Some(sc) = self.screen.lock().unwrap().as_mut().filter(|sc| sc.peer == peer) {
                    sc.last_keepalive = Instant::now();
                }
            }
            "pb.x.screen.ack" => {
                if let Some(sc) = self.screen.lock().unwrap().as_mut().filter(|sc| sc.peer == peer) {
                    sc.inflight = sc.inflight.saturating_sub(1);
                    sc.last_ack = Instant::now();
                }
            }
            "pb.x.screen.stop" => {
                let mut sc = self.screen.lock().unwrap();
                if sc.as_ref().is_some_and(|x| x.peer == peer) {
                    *sc = None;
                }
            }
            "pb.x.shot.request" => {
                // Capture and encode off the connection thread, so pointer input keeps flowing meanwhile.
                let (me, engine, peer) = (self.clone(), engine.clone(), peer.to_string());
                thread::spawn(move || me.shot(&engine, &peer));
            }
            "pb.x.pcmedia.watch" => self.watch(engine, peer),
            _ => {}
        }
        true
    }

    // --- screen ------------------------------------------------------------------------------------------

    fn start_screen(self: &Arc<Self>, engine: &Arc<Engine>, peer: &str, b: &Value) {
        if !sys::CAPS.screen {
            let _ = engine.send_message(peer, "pb.x.remote.denied", json!({"reason": "unsupported"}));
            return;
        }
        let gen = {
            let mut g = self.next_gen.lock().unwrap();
            *g += 1;
            *g
        };
        *self.screen.lock().unwrap() = Some(Screen {
            peer: peer.to_string(),
            width: b["w"].as_u64().unwrap_or(960).clamp(320, 1920) as u32,
            fps: b["fps"].as_u64().unwrap_or(8).clamp(1, 30) as u32,
            monitor: b["monitor"].as_u64().unwrap_or(0).min(16) as usize,
            cursor: b["cursor"] == true,
            last_keepalive: Instant::now(),
            inflight: 0,
            last_ack: Instant::now(),
            gen,
        });
        #[cfg(any(windows, target_os = "linux"))]
        crate::platform::toast(
            crate::lang::t("Pantalla compartida", "Screen shared"),
            &format!("{} {}", Self::peer_name(engine, peer), crate::lang::t("está viendo la pantalla de este equipo", "is viewing this computer's screen")),
        );
        let (me, engine) = (self.clone(), engine.clone());
        thread::spawn(move || me.screen_loop(&engine, gen));
    }

    /// What session `gen` sends next: (peer, width, fps, monitor, own cursor, busy). None, and the session is
    /// dropped, once the phone goes quiet or the user switches remote control off.
    fn next_frame(&self, gen: u64) -> Option<(String, u32, u32, usize, bool, bool)> {
        // Before the screen lock: this one takes its own and reads the file.
        let allowed = self.allowed();
        let mut g = self.screen.lock().unwrap();
        match g.as_mut() {
            Some(sc) if allowed && sc.gen == gen && sc.last_keepalive.elapsed() < SESSION_IDLE => {
                // A lost ack must not stall the stream forever.
                if sc.inflight > 0 && sc.last_ack.elapsed() > Duration::from_secs(3) {
                    sc.inflight = 0;
                }
                Some((sc.peer.clone(), sc.width, sc.fps, sc.monitor, sc.cursor, sc.inflight >= 2))
            }
            _ => {
                if g.as_ref().is_some_and(|sc| sc.gen == gen) {
                    *g = None;
                }
                None
            }
        }
    }

    fn screen_loop(&self, engine: &Engine, gen: u64) {
        let (mut seq, mut last_print, mut last_sent) = (0u64, 0u64, Instant::now() - Duration::from_secs(10));
        let mut pointer: Option<Option<(f64, f64)>> = None;
        let mut misses = 0u32;
        while let Some((peer, width, fps, monitor, own_cursor, busy)) = self.next_frame(gen) {
            let started = Instant::now();
            if sys::secure_desktop() {
                // Nothing to capture until the prompt closes; the phone keeps the last picture and is told why.
                self.deny(engine, &peer, "secure_desktop");
                thread::sleep(Duration::from_millis(500));
                continue;
            }
            // While the phone still holds two pictures no new one goes out, but the pointer keeps moving below.
            if !busy {
                let captured = sys::capture_monitor(width, monitor, !own_cursor);
                // Three failures in a row: tell the phone once, so it can say so instead of waiting for ever.
                misses = if captured.is_some() { 0 } else { misses + 1 };
                if misses == 3 {
                    let _ = engine.send_message(&peer, "pb.x.screen.error", json!({"reason": "capture_failed"}));
                }
                if let Some((w, h, pixels)) = captured {
                    let print = fingerprint(&pixels);
                    // Unchanged picture: send nothing (the phone keeps showing the last one), except a refresh now and then.
                    if print != last_print || last_sent.elapsed() > Duration::from_secs(2) {
                        let mut q = 60u8;
                        let data = loop {
                            match jpeg(w, h, &pixels, q) {
                                Some(d) if d.len() <= MAX_JPEG || q <= 25 => break Some(d),
                                Some(_) => q -= 12,
                                None => break None,
                            }
                        };
                        if let Some(d) = data.filter(|d| d.len() <= MAX_JPEG) {
                            seq += 1;
                            let body = json!({"seq": seq, "w": w, "h": h, "jpeg": STANDARD.encode(&d)});
                            if engine.send_message(&peer, "pb.x.screen.frame", body).is_ok() {
                                if let Some(sc) = self.screen.lock().unwrap().as_mut().filter(|sc| sc.gen == gen) {
                                    sc.inflight += 1;
                                    if sc.inflight == 1 {
                                        sc.last_ack = Instant::now();
                                    }
                                }
                                last_print = print;
                                last_sent = Instant::now();
                            }
                        }
                    }
                }
            }
            // Until the next picture is due, the pointer alone travels at up to 60 times a second: a few bytes
            // each, so it follows the finger even when the pictures are slow.
            let frame = Duration::from_millis(if busy { 25 } else { 1000 / fps as u64 });
            loop {
                if own_cursor {
                    let now = sys::cursor_at(monitor);
                    if pointer != Some(now) {
                        pointer = Some(now);
                        let body = match now {
                            Some((x, y)) => json!({"x": x, "y": y}),
                            None => json!({"hidden": true}),
                        };
                        let _ = engine.send_message(&peer, "pb.x.screen.cursor", body);
                    }
                }
                let left = frame.saturating_sub(started.elapsed());
                if left.is_zero() {
                    break;
                }
                thread::sleep(left.min(Duration::from_millis(16)));
            }
        }
    }

    /// A full-resolution screenshot, sent as an ordinary file transfer (so it is resumable, listed in the
    /// history and saved by the phone like any other received file).
    fn shot(&self, engine: &Engine, peer: &str) {
        self.notice(engine, peer, crate::lang::t("pidió una captura de pantalla", "asked for a screenshot"));
        let Some((w, h, pixels)) = sys::capture(u32::MAX) else {
            let _ = engine.send_message(peer, "pb.x.remote.denied", json!({"reason": "unsupported"}));
            return;
        };
        let Some(data) = jpeg(w, h, &pixels, 85) else { return };
        let Ok(dir) = captures_dir(&self.data) else { return };
        // Old captures go away: the transfer has long finished with them.
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                if e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > Duration::from_secs(3600)) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        let secs = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let name = format!("Captura-PC-{secs}.jpg");
        let path = dir.join(&name);
        if std::fs::write(&path, data).is_ok() {
            match engine.send_file(peer, &path, Some(&name)) {
                Ok(id) => crate::sound::taken(id),
                Err(e) => {
                    let _ = engine.send_message(peer, "pb.x.remote.denied", json!({"reason": "shot_failed", "detail": e}));
                }
            }
        }
    }

    // --- what the PC is playing --------------------------------------------------------------------------

    fn watch(self: &Arc<Self>, engine: &Arc<Engine>, peer: &str) {
        self.watchers.lock().unwrap().insert(peer.to_string(), Instant::now());
        let mut w = self.watching.lock().unwrap();
        if *w {
            return;
        }
        *w = true;
        let (me, engine) = (self.clone(), engine.clone());
        thread::spawn(move || {
            let mut last: Option<Value> = None;
            let mut sent = Instant::now() - Duration::from_secs(60);
            // The cover is read again only when the song changes (or is still missing), not every poll.
            let (mut art_of, mut art) = (String::new(), String::new());
            // The player's shop name and logo, looked up once per player.
            let (mut app_of, mut app_name, mut app_icon) = (None::<String>, String::new(), String::new());
            loop {
                let peers: Vec<String> = {
                    let allowed = me.allowed();
                    let mut ws = me.watchers.lock().unwrap();
                    ws.retain(|_, t| allowed && t.elapsed() < WATCH_IDLE);
                    if ws.is_empty() {
                        *me.watching.lock().unwrap() = false;
                        return;
                    }
                    ws.keys().cloned().collect()
                };
                let mut state = match sys::media_state() {
                    Some(m) => {
                        let song = format!("{}|{}|{}", m.app, m.title, m.artist);
                        // Players often set the cover a moment after the title: retry while there is none.
                        if song != art_of || art.is_empty() {
                            art = sys::media_art().map(|b| STANDARD.encode(b)).unwrap_or_default();
                            art_of = song;
                        }
                        if app_of.as_deref() != Some(m.app.as_str()) {
                            app_name = sys::app_name(&m.app).unwrap_or_else(|| short_app(&m.app));
                            app_icon = sys::app_icon(&m.app).and_then(|(w, h, px)| png_of(w, h, &px)).map(|b| STANDARD.encode(b)).unwrap_or_default();
                            app_of = Some(m.app.clone());
                        }
                        json!({"active": true, "art": art, "app": app_name, "icon": app_icon, "title": m.title, "artist": m.artist, "playing": m.playing,
                        "position": m.position_ms, "duration": m.duration_ms, "actions": m.actions, "speed": m.speed, "at": SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)})
                    }
                    None => json!({"active": false}),
                };
                if let Some(v) = sys::volume() {
                    state["volume"] = json!((v * 100.0).round() as i32);
                    state["volumeMax"] = json!(100);
                    state["muted"] = json!(sys::muted(false) == Some(true));
                }
                // Position moves every second by itself; compare the rest, and refresh the clock every 10 s.
                let mut key = state.clone();
                key.as_object_mut().map(|o| {
                    o.remove("position");
                    o.remove("at");
                });
                if last.as_ref() != Some(&key) || sent.elapsed() > Duration::from_secs(10) {
                    for p in &peers {
                        let _ = engine.send_message(p, "pb.x.pcmedia.state", state.clone());
                    }
                    last = Some(key);
                    sent = Instant::now();
                }
                thread::sleep(Duration::from_millis(1500));
            }
        });
    }
}

#[cfg(all(test, windows))]
mod stream_tests {
    /// The capture is BGRA and the encoder is told so: a wrong pairing fails here, not as blue faces on a phone.
    #[test]
    fn a_captured_frame_encodes_and_the_pointer_is_inside_it() {
        crate::sys::init();
        if let Some((w, h, pixels)) = crate::sys::capture_monitor(320, 0, false) {
            assert_eq!(pixels.len(), (w * h * 4) as usize);
            assert!(super::jpeg(w, h, &pixels, 60).is_some_and(|d| d.starts_with(&[0xFF, 0xD8])));
        }
        if let Some((x, y)) = crate::sys::cursor_at(0) {
            assert!((0.0..1.0).contains(&x) && (0.0..1.0).contains(&y));
        }
    }
}

/// A player's raw ID as a name, when the system has none: "SpotifyAB.SpotifyMusic_zpd…!Spotify" → "Spotify",
/// "Microsoft.ZuneMusic_8wek…!Microsoft.ZuneMusic" → "ZuneMusic", "Spotify.exe" → "Spotify".
fn short_app(app: &str) -> String {
    let id = app.rsplit('!').next().unwrap_or(app);
    let id = if id.eq_ignore_ascii_case("app") { app.split(['_', '!']).next().unwrap_or(app) } else { id };
    let id = id.len().checked_sub(4).filter(|&i| id.is_char_boundary(i) && id[i..].eq_ignore_ascii_case(".exe")).map_or(id, |i| &id[..i]);
    id.rsplit('.').next().unwrap_or(id).to_string()
}

/// Straight RGBA as a PNG, for the phone.
pub(crate) fn png_of(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.write_header().ok()?.write_image_data(rgba).ok()?;
    Some(out)
}

#[cfg(test)]
mod permission_tests {
    use super::*;

    #[test]
    fn switching_remote_control_off_ends_the_screen_session() {
        let data = std::env::temp_dir().join(format!("alero-allow-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let remote = Remote::new(data.clone());
        let start = |gen| *remote.screen.lock().unwrap() = Some(Screen { peer: "p".into(), width: 960, fps: 8, monitor: 0, cursor: false, last_keepalive: Instant::now(), inflight: 0, last_ack: Instant::now(), gen });
        std::fs::write(data.join("remote.json"), r#"{"allow": true}"#).unwrap();
        start(1);
        assert!(remote.next_frame(1).is_some());
        std::fs::remove_file(data.join("remote.json")).unwrap();
        assert!(remote.next_frame(1).is_none() && remote.screen.lock().unwrap().is_none());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn screenshots_stay_inside_the_data_folder() {
        let data = std::env::temp_dir().join(format!("alero-captures-test-{}", std::process::id()));
        let dir = captures_dir(&data).unwrap();
        assert!(dir.is_dir() && dir.parent() == Some(data.as_path()));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&dir.metadata().unwrap().permissions()) & 0o777, 0o700);
        let _ = std::fs::remove_dir_all(&data);
    }
}

#[cfg(test)]
mod app_tests {
    #[test]
    fn a_players_raw_id_becomes_a_short_name() {
        assert_eq!(super::short_app("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(super::short_app("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "ZuneMusic");
        assert_eq!(super::short_app("Spotify.exe"), "Spotify");
        assert_eq!(super::short_app("Contoso.Player_abc!App"), "Player");
        assert!(super::png_of(1, 1, &[255, 0, 0, 255]).is_some_and(|b| b.starts_with(b"\x89PNG")));
    }

    #[test]
    fn a_desktop_picture_goes_to_the_phone_small() {
        let (w, h) = (2400u16, 1200u16);
        // A smooth picture, like a wallpaper (noise would not fit 150 KB at any size worth sending).
        let rgb: Vec<u8> = (0..w as usize * h as usize).flat_map(|i| [(i % w as usize * 255 / w as usize) as u8, (i / w as usize * 255 / h as usize) as u8, 90]).collect();
        let path = std::env::temp_dir().join(format!("alero-wall-{}.jpg", std::process::id()));
        let mut big = Vec::new();
        jpeg_encoder::Encoder::new(&mut big, 90).encode(&rgb, w, h, jpeg_encoder::ColorType::Rgb).unwrap();
        std::fs::write(&path, big).unwrap();
        let small = crate::sys::picture_jpeg(&path, 960);
        let _ = std::fs::remove_file(&path);
        let mut dec = jpeg_decoder::Decoder::new(std::io::Cursor::new(small.expect("a JPEG")));
        dec.read_info().unwrap();
        let i = dec.info().unwrap();
        assert_eq!((i.width, i.height), (960, 480));
        // The real desktop, when there is one: it must fit one message, base64 included.
        if let Some(p) = crate::sys::wallpaper_file() {
            let j = crate::sys::picture_jpeg(&p, 960).or_else(|| crate::sys::picture_jpeg(&p, 640)).expect("the desktop picture");
            eprintln!("desktop picture: {} -> {} bytes", p.display(), j.len());
            assert!(j.len() * 4 / 3 < 256 * 1024);
        }
    }
}

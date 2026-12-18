//! The loop that ties the island to its host (the platform's window) and to the engine.
//!
//! Idle cost: while the island is off, the thread wakes four times a second to look at its settings file. While
//! it is on and closed, it reads the pointer every 40 ms and nothing else. Frames are drawn only while something
//! moves or changes, paced by the display.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pb_core::engine::Event;

use super::config::{IslandConfig, Watcher};
use super::gfx::{decode_image, Canvas, Image};
use super::model::Media;
use super::ui::{Cmd, Drag, Island, CANVAS_H, CANVAS_W};

pub type Rect = (i32, i32, i32, i32);

/// What the platform window reports besides the pointer.
#[allow(dead_code)]
pub enum HostEvent {
    Wheel(f32),
    Drag(Drag),
    Drop(Vec<PathBuf>),
    Hotkey,
    /// Win+A, when the island took it over.
    Quick,
    /// Typed text and editing keys, while the window holds the keyboard (a reply being written).
    Text(String),
    Key(super::ui::Key),
}

pub trait Host {
    /// Monitors as (left, top, right, bottom), primary first.
    fn monitors(&mut self) -> Vec<Rect>;
    /// Pointer in screen pixels and whether the left button is down. None when it cannot be read.
    fn cursor(&mut self) -> Option<(i32, i32, bool)>;
    /// Scale of this monitor, 1.0 = 96 dpi.
    fn dpi(&mut self, mon: Rect) -> f32;
    /// Is an application covering the whole of this monitor (a game, a video, a presentation)?
    fn fullscreen(&mut self, mon: Rect) -> bool;
    /// Is the user dragging or resizing a window right now (so a button held at the top edge is not a file)?
    fn moving_window(&mut self) -> bool;
    /// Is an application's window under this point (not the desktop)?
    fn window_under(&mut self, _x: i32, _y: i32) -> bool {
        false
    }
    /// Takes Win+A (reported as [`HostEvent::Quick`]) or gives it back to the system.
    fn win_a(&mut self, _on: bool) {}
    /// Does the system ask for less animation?
    fn reduce_motion(&mut self) -> bool;
    /// Registers the global hotkey ("ctrl+alt+i"); an empty string removes it.
    fn hotkey(&mut self, spec: &str);
    /// Shows `frame` (premultiplied RGBA, `w * h * 4` bytes) with its top-left corner at (x, y), or hides the window.
    fn present(&mut self, frame: Option<(&[u8], u32, u32, i32, i32)>);
    /// Handles the system's pending messages, waiting up to `ms` for them.
    fn pump(&mut self, ms: u32) -> Vec<HostEvent>;
    /// Waits for the next display refresh (or a short sleep where there is no way to know it).
    fn vsync(&mut self);
    fn beep(&mut self);
    /// The island has been closed for a while: memory kept for its frames can go.
    fn trim(&mut self) {}
    /// Puts the shown window back on top of other always-on-top windows (a video player, the taskbar).
    fn keep_on_top(&mut self) {}
    /// Whether the window takes the mouse. Off, clicks fall through to the windows below (the island reads the
    /// pointer by polling, so it only needs the mouse while the pointer is on it: to keep clicks, the wheel and drops).
    fn set_input(&mut self, _on: bool) {}
    /// Whether the window may change size between frames without a flicker (then it is cut to the island).
    fn resizes_cleanly(&self) -> bool {
        false
    }
    /// Takes the keyboard (a reply is being written in the island) or gives it back to where it was.
    fn set_keyboard(&mut self, _on: bool) {}
}

pub enum Msg {
    Event(Event),
    /// The computer's player, with its cover decoded on the media thread. None: nothing is playing.
    /// The player, its cover, its app's icon and the website that plays it ("" for apps).
    Media(Option<(crate::sys::Media, Option<Image>, Option<Image>, String)>),
    /// A phone's state over adb (peer id); None: no adb for it now.
    Adb(String, Option<super::adb::Radios>),
    /// A song's synced lyrics (its key; None when there are none).
    Lyrics(String, Option<crate::lyrics::Lines>),
    /// The computer's output volume, 0..1.
    PcVolume(Option<f32>),
    /// Whether the computer's output and its microphone are muted (None: unknown).
    PcMutes(Option<bool>, Option<bool>),
    /// A received photo's preview (transfer id; None when it cannot be decoded).
    Thumb(String, Option<Image>),
    /// A preview for a tile of a group (transfer id).
    BatchThumb(String, Option<Image>),
    DropThumb(String, Option<Image>),
    /// Claude Code or Codex started working, went idle or closed (see `pc`).
    Agent(super::pc::Agent, super::pc::Work),
    /// This computer's radios, night light and brightness.
    Pc(super::winctl::PcState),
    /// How this computer is doing.
    Stats(super::stats::Stats),
    /// Windows' notifications; None: it does not let Alero read them.
    WinNotifs(Option<Vec<super::winctl::WinNotif>>),
    /// The answer of something the island does in its own thread: (good, title, text).
    Note(bool, String, String),
    /// A Claude Code hook's request, where the answer goes and a flag set when the hook went away.
    Claude(pb_core::claude::Request, Sender<serde_json::Value>, Arc<AtomicBool>),
}

/// What the executor needs to know to address a command.
pub struct Ctx {
    /// Files and the clipboard go here (a phone or another computer).
    pub target: Option<String>,
    /// The phone's own controls (media, torch…).
    pub phone: Option<String>,
    pub call_peer: Option<String>,
}

pub trait Exec {
    fn peers(&self) -> Vec<pb_core::engine::PeerView>;
    /// Carries out one command. A line of feedback, if any: (good, title, text).
    fn run(&self, cmd: Cmd, ctx: &Ctx) -> Option<(bool, String, String)>;
    /// The file a running send reads from, to preview it (None: unknown, or it is not a plain file).
    fn source(&self, _id: &str) -> Option<PathBuf> {
        None
    }
    /// Text copied on this computer since `seen`, if the system says.
    fn copied(&self, _seen: &mut u32) -> Option<String> {
        None
    }
}

#[derive(Clone)]
pub struct Handle(Arc<Mutex<Sender<Msg>>>);

/// The island is on screen and opens by itself for a file offer, so it can be answered there without the window.
static SHOWS_OFFERS: AtomicBool = AtomicBool::new(false);

/// The island takes Claude Code's requests (it is on and its module too); without it they go to the terminal at once.
static ASKS_CLAUDE: AtomicBool = AtomicBool::new(false);

/// Preview threads alive now: a provider that hangs must not pile up threads.
static THUMBS: AtomicUsize = AtomicUsize::new(0);

/// A slot for one preview thread (at most 2 at once); freed when dropped, even if the thread never starts.
struct ThumbSlot;

impl ThumbSlot {
    fn take() -> Option<Self> {
        if THUMBS.fetch_add(1, Ordering::AcqRel) >= 2 {
            THUMBS.fetch_sub(1, Ordering::AcqRel);
            return None;
        }
        Some(ThumbSlot)
    }
}

impl Drop for ThumbSlot {
    fn drop(&mut self) {
        THUMBS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The preview of a file received from the phone, about `px` wide. Photos in JPEG or PNG are decoded here (the decoder
/// checks the header first); anything else only from what Explorer already cached, so no shell provider ever parses a
/// received file.
fn received_thumb(path: &std::path::Path, px: i32) -> Option<Image> {
    let fast = matches!(path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("jpg" | "jpeg" | "png"));
    if fast {
        std::fs::read(path).ok().and_then(|b| super::gfx::thumbnail(&b))
    } else {
        crate::sys::file_thumbnail(path, px, false).and_then(|(w, h, p)| super::gfx::Image::from_rgba(w, h, p))
    }
}

impl Handle {
    pub fn shows_offers(&self) -> bool {
        SHOWS_OFFERS.load(Ordering::Relaxed)
    }

    pub fn feed(&self, e: Event) {
        let _ = self.0.lock().unwrap().send(Msg::Event(e));
    }

    /// A Claude Code hook (its JSON) for the island. False: nobody will answer it (the module is off, the JSON is not
    /// one it handles, the island is gone), so the hook is left to the terminal.
    pub fn claude(&self, hook: serde_json::Value, reply: Sender<serde_json::Value>, gone: Arc<AtomicBool>) -> bool {
        if !ASKS_CLAUDE.load(Ordering::Relaxed) {
            return false;
        }
        let Ok(req) = pb_core::claude::Request::parse(&hook) else { return false };
        self.0.lock().unwrap().send(Msg::Claude(req, reply, gone)).is_ok()
    }
}

pub fn channel() -> (Handle, Receiver<Msg>, Sender<Msg>) {
    let (tx, rx) = std::sync::mpsc::channel();
    (Handle(Arc::new(Mutex::new(tx.clone()))), rx, tx)
}

/// Polls the computer's player while the island wants it, in its own thread (the system call can take a while).
fn spawn_media(tx: Sender<Msg>, wants: Arc<AtomicBool>) -> std::thread::Thread {
    let t = std::thread::Builder::new()
        .name("island-media".into())
        .spawn(move || {
            let mut last = String::new();
            let mut art: Option<Vec<u8>> = None;
            let mut cover: Option<Image> = None;
            let mut icon: (String, Option<Image>) = (String::new(), None);
            crate::sys::media_wake(std::thread::current());
            // What was last sent, to send again only when something the island shows changed.
            let mut sent: Option<Option<Sent>> = None;
            let mut seen_gen: Option<u64> = None;
            let mut asked = Instant::now();
            loop {
                if !wants.load(Ordering::Relaxed) {
                    sent = None;
                    seen_gen = None;
                    std::thread::park_timeout(Duration::from_secs(3));
                    continue;
                }
                // Where the system reports changes, ask only after one (or every 5 s, for players that report a
                // seek and nothing else); where it does not, every second as before.
                let gen = crate::sys::media_changes();
                if gen.is_some() && gen == seen_gen && sent.is_some() && asked.elapsed() < Duration::from_secs(5) {
                    std::thread::park_timeout(Duration::from_millis(1000));
                    continue;
                }
                seen_gen = gen;
                asked = Instant::now();
                let state = crate::sys::media_state();
                let site = state.as_ref().filter(|m| !(m.title.is_empty() && m.artist.is_empty())).and_then(super::media::approved_pc);
                let msg = match (state, site) {
                    (Some(m), Some(site)) => {
                        let key = format!("{}\u{1}{}\u{1}{}", m.app, m.title, m.artist);
                        // Browsers and web apps hand over the title first and the cover a moment later: while it is
                        // missing, ask again on every read (they come on the player's own change events).
                        if key != last || art.is_none() {
                            last = key;
                            art = crate::sys::media_art();
                            // Decoding a large cover must never stall an opening animation.
                            cover = art.as_deref().and_then(decode_image);
                        }
                        if icon.0 != m.app {
                            let img = crate::sys::app_icon(&m.app).and_then(|(w, h, px)| Image::from_rgba(w, h, px));
                            icon = (m.app.clone(), img);
                        }
                        Some((m, cover.clone(), icon.1.clone(), site))
                    }
                    _ => {
                        last.clear();
                        art = None;
                        cover = None;
                        None
                    }
                };
                let now = msg.as_ref().map(|(m, _, _, _)| Sent::of(m, art.as_deref()));
                if sent.as_ref().is_none_or(|s| !Sent::same(s, &now)) {
                    if tx.send(Msg::Media(msg)).is_err() {
                        return;
                    }
                    sent = Some(now);
                }
                std::thread::park_timeout(Duration::from_millis(1000));
            }
        })
        .expect("media thread");
    t.thread().clone()
}

/// The part of the player's state the island draws, as last sent.
struct Sent {
    key: (String, String, String, bool, i64, u64),
    art: usize,
    /// Position reported and when, to tell a seek from the clock running.
    pos: (i64, Instant, f64),
}

impl Sent {
    fn of(m: &crate::sys::Media, art: Option<&[u8]>) -> Self {
        Sent {
            key: (m.app.clone(), m.title.clone(), m.artist.clone(), m.playing, m.duration_ms, m.actions),
            art: art.map_or(0, |a| a.len()),
            pos: (m.position_ms, Instant::now(), if m.speed > 0.0 { m.speed } else { 1.0 }),
        }
    }

    /// Nothing the island shows differs: same song and state, and the position is where the clock says it is.
    fn same(a: &Option<Sent>, b: &Option<Sent>) -> bool {
        match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                let ran = if a.key.3 { b.pos.1.duration_since(a.pos.1).as_millis() as f64 * a.pos.2 } else { 0.0 };
                a.key == b.key && a.art == b.art && ((a.pos.0 as f64 + ran) - b.pos.0 as f64).abs() < 2000.0
            }
            _ => false,
        }
    }
}

fn contains(r: Rect, x: i32, y: i32) -> bool {
    x >= r.0 && x < r.2 && y >= r.1 && y < r.3
}

/// What the Windows controls' thread is asked for.
enum PcReq {
    State,
    Stats,
    Notifs,
    Set(&'static str, bool),
    Brightness(f32),
    Dismiss(u32),
    Clear,
    Open(String),
    Settings(&'static str),
    Center,
}

/// The thread that talks to Windows' controls: started by the first request, gone after a while without any.
struct PcThread {
    tx: Option<Sender<PcReq>>,
    out: Sender<Msg>,
}

impl PcThread {
    fn send(&mut self, mut r: PcReq) {
        if let Some(tx) = &self.tx {
            match tx.send(r) {
                Ok(()) => return,
                // It rested: the request comes back, for a new one.
                Err(e) => r = e.0,
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = tx.send(r);
        let out = self.out.clone();
        if std::thread::Builder::new().name("island-winctl".into()).spawn(move || pc_thread(rx, out)).is_ok() {
            self.tx = Some(tx);
        }
    }
}

fn pc_thread(rx: Receiver<PcReq>, out: Sender<Msg>) {
    use super::winctl as w;
    let mut held: Option<PcReq> = None;
    let mut meter = super::stats::Meter::default();
    while let Some(r) = held.take().or_else(|| rx.recv_timeout(Duration::from_secs(20)).ok()) {
        match r {
            PcReq::State => {
                let _ = out.send(Msg::Pc(w::read()));
            }
            PcReq::Stats => {
                let _ = out.send(Msg::Stats(meter.read()));
            }
            PcReq::Notifs => {
                let _ = out.send(Msg::WinNotifs(match w::notifications() {
                    (w::Access::Allowed, list) => Some(list),
                    _ => None,
                }));
            }
            PcReq::Set(what, on) => {
                let (ok, page) = match what {
                    "wifi" => (w::set_wifi(on), "network-wifi"),
                    "bt" => (w::set_bt(on), "bluetooth"),
                    _ => (w::set_night(on), "nightlight"),
                };
                // What cannot be switched from here is switched where Windows does it.
                if !ok {
                    w::open_settings(page);
                }
                let _ = out.send(Msg::Pc(w::read()));
            }
            PcReq::Brightness(mut v) => {
                // A monitor takes about 50 ms to obey: of a drag, only where it is now.
                while let Ok(next) = rx.try_recv() {
                    match next {
                        PcReq::Brightness(n) => v = n,
                        other => {
                            held = Some(other);
                            break;
                        }
                    }
                }
                w::set_brightness(v);
            }
            PcReq::Dismiss(id) => {
                w::remove_notification(id);
            }
            PcReq::Clear => {
                w::clear_notifications();
            }
            PcReq::Open(aumid) => {
                w::open_app(&aumid);
            }
            PcReq::Settings(page) => {
                w::open_settings(page);
            }
            PcReq::Center => {
                w::open_center();
            }
        }
    }
}

struct Geometry {
    x: i32,
    y: i32,
    k: f32,
}

pub fn run(mut host: Box<dyn Host>, rx: Receiver<Msg>, tx: Sender<Msg>, data: PathBuf, exec: Box<dyn Exec>) {
    let mut watcher = Watcher::new(&data);
    let mut cfg: IslandConfig = watcher.current.clone();
    let mut island = Island::new(cfg.clone());
    island.model.set_peers(exec.peers());
    island.seed_links();
    // Debug: `ALERO_ISLAND_SIM=demo` (or a script, see `link::parse_sim`) fakes device connections and disconnections.
    let mut sim = std::env::var("ALERO_ISLAND_SIM").map(|v| super::link::parse_sim(&v)).unwrap_or_default().into_iter().peekable();
    let sim_start = Instant::now();
    // Debug: `ALERO_ISLAND_FRAMES=<file>` logs each drawn frame: unix ms, dt ms, update+render+present ms, open.
    let mut frames = std::env::var_os("ALERO_ISLAND_FRAMES").and_then(|p| std::fs::File::create(p).ok()).map(std::io::LineWriter::new);
    // Lyrics on or off is the island's own choice (its player button), kept apart from the app's settings file.
    let lyrics_file = data.join("island-lyrics");
    island.set_lyrics_pref(std::fs::read_to_string(&lyrics_file).is_ok_and(|s| s.trim() == "on"));
    host.hotkey(&cfg.hotkey);
    host.win_a(cfg.enabled && cfg.win_a);
    let mut pc = PcThread { tx: None, out: tx.clone() };
    let mut notifs_at: Option<Instant> = None;
    let mut stats_at: Option<Instant> = None;
    let mut under_at: Option<Instant> = None;
    SHOWS_OFFERS.store(cfg.enabled && cfg.auto_expand && cfg.modules.incoming, Ordering::Relaxed);
    ASKS_CLAUDE.store(cfg.enabled && cfg.modules.claude, Ordering::Relaxed);

    let wants = Arc::new(AtomicBool::new(false));
    let media = spawn_media(tx.clone(), wants.clone());
    let pc_on = Arc::new(AtomicBool::new(cfg.enabled && cfg.modules.pc));
    let agents_on = Arc::new(AtomicBool::new(cfg.enabled && cfg.modules.agents));
    super::pc::spawn(tx.clone(), pc_on.clone(), agents_on.clone());

    let mut canvas: Option<Canvas> = None;
    let mut crop: Vec<u8> = Vec::new();
    let mut canvas_key = (0u32, 0u32);
    let mut geom = Geometry { x: 0, y: 0, k: 1.0 };
    let mut shown = false;
    let mut monitors: Vec<Rect> = Vec::new();
    let mut monitors_at: Option<Instant> = None;
    let mut mon: Option<Rect> = None;
    let mut prev_btn = false;
    let mut prev_hot = false;
    let mut last_tick = Instant::now();
    let mut last_cfg_check = Instant::now();
    let mut dpi = 1.0f32;
    let mut dpi_at: Option<Instant> = None;
    let mut dpi_mon: Option<Rect> = None;
    let mut full_at: Option<Instant> = None;
    let mut full = false;
    let mut reduce = false;
    let mut closed_since: Option<Instant> = Some(Instant::now());
    let mut pending: Vec<HostEvent> = Vec::new();
    let devices_file = data.join("island-devices.json");
    let (adb_tx, adb_rx) = std::sync::mpsc::channel::<super::adb::Req>();
    super::adb::spawn(adb_rx, tx.clone());
    let mut adb_at: Option<Instant> = None;
    let mut clip_at = Instant::now();
    let mut clip_seen = 0u32;
    let mut devices_seen: Option<std::time::SystemTime> = None;

    loop {
        // ------------------------------------------------------------------------------ settings
        if last_cfg_check.elapsed() >= Duration::from_millis(400) {
            last_cfg_check = Instant::now();
            if watcher.poll() {
                let next = watcher.current.clone();
                if next.hotkey != cfg.hotkey {
                    host.hotkey(&next.hotkey);
                }
                cfg = next;
                host.win_a(cfg.enabled && cfg.win_a);
                SHOWS_OFFERS.store(cfg.enabled && cfg.auto_expand && cfg.modules.incoming, Ordering::Relaxed);
                ASKS_CLAUDE.store(cfg.enabled && cfg.modules.claude, Ordering::Relaxed);
                pc_on.store(cfg.enabled && cfg.modules.pc, Ordering::Relaxed);
                agents_on.store(cfg.enabled && cfg.modules.agents, Ordering::Relaxed);
                island.set_config(cfg.clone());
            }
            // The phones' pictures: read again only when the app rewrote the list.
            let seen = std::fs::metadata(&devices_file).and_then(|m| m.modified()).ok();
            if seen != devices_seen {
                devices_seen = seen;
                island.model.devices = std::fs::read_to_string(&devices_file).map(|j| super::model::load_devices(&j)).unwrap_or_default();
                island.mark_dirty();
            }
        }
        // ------------------------------------------------------------------------------ engine and player
        let mut notices = Vec::new();
        while let Ok(m) = rx.try_recv() {
            match m {
                Msg::Event(e) => notices.extend(island.model.feed(&e)),
                Msg::Adb(peer, radios) => {
                    match radios {
                        Some(r) => island.model.adb.insert(peer, r),
                        None => island.model.adb.remove(&peer),
                    };
                    island.mark_dirty();
                }
                Msg::Lyrics(key, lines) => island.set_lyrics(key, lines),
                Msg::PcVolume(v) => island.set_pc_volume(v),
                Msg::PcMutes(out, mic) => island.set_pc_mutes(out, mic),
                Msg::Thumb(id, img) => island.set_thumb(&id, img),
                Msg::BatchThumb(id, img) => island.set_batch_thumb(&id, img),
                Msg::DropThumb(name, img) => island.set_drop_thumb(&name, img),
                Msg::Agent(a, w) => island.set_agent(a, w),
                Msg::Note(good, title, text) => island.flash(good, title, text),
                Msg::Claude(req, reply, gone) => island.claude(req, reply, gone),
                Msg::Pc(s) => island.set_pc_state(s),
                Msg::Stats(s) => island.set_stats(s),
                Msg::WinNotifs(list) => island.set_win_notifs(list),
                Msg::Media(m) => {
                    island.model.pc_media = m.map(|(m, art, icon, site)| Media {
                        icon,
                        site,
                        title: m.title,
                        artist: m.artist,
                        pkg: String::new(),
                        approved_source: true,
                        app: m.app,
                        playing: m.playing,
                        position_ms: m.position_ms,
                        duration_ms: m.duration_ms,
                        speed: if m.speed > 0.0 { m.speed } else { 1.0 },
                        at: Some(Instant::now()),
                        art,
                    });
                    island.mark_dirty();
                }
            }
        }
        if !notices.is_empty() {
            island.notices(notices);
        }
        while let Some((_, a)) = sim.next_if(|(at, _)| sim_start.elapsed().as_secs_f64() >= *at) {
            island.simulate_link(a);
        }
        if !cfg.enabled {
            // Off: look at the settings now and then, nothing else.
            if shown {
                host.present(None);
                shown = false;
            }
            canvas = None;
            wants.store(false, Ordering::Relaxed);
            host.pump(250);
            last_tick = Instant::now();
            continue;
        }
        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f32().min(0.25);
        last_tick = now;

        // What is copied on this computer joins the island's history; with the module off nothing is read.
        if cfg.modules.clipboard && clip_at.elapsed() >= Duration::from_millis(500) {
            clip_at = now;
            if let Some(text) = exec.copied(&mut clip_seen) {
                island.copied_on_pc(text);
            }
        }

        // ------------------------------------------------------------------------------ pointer
        if monitors_at.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            monitors = host.monitors();
            monitors_at = Some(Instant::now());
            reduce = host.reduce_motion();
        }
        let cur = host.cursor();
        let (btn, hot) = match cur {
            Some((cx, cy, btn)) => {
                // The monitor the island belongs to: the chosen one, or the one the pointer is on (kept while open).
                if !island.is_open() || mon.is_none() {
                    mon = match cfg.monitor {
                        m if m >= 0 => monitors.get(m as usize).or(monitors.first()).copied(),
                        _ => monitors.iter().find(|r| contains(**r, cx, cy)).copied().or(monitors.first().copied()),
                    };
                }
                // Each monitor has its own scale: read it when the island moves to another one, and now and then.
                if mon != dpi_mon || dpi_at.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
                    if let Some(m) = mon {
                        dpi = host.dpi(m);
                    }
                    dpi_mon = mon;
                    dpi_at = Some(Instant::now());
                }
                let hot = mon.is_some_and(|m| {
                    let reach = if cfg.behavior == "smart" && !btn { 24.0 } else { 3.0 };
                    let edge = (reach * dpi).round().max(2.0) as i32;
                    let centre = (m.0 + m.2) / 2 + (cfg.offset_x as f32 * dpi) as i32;
                    let half = (cfg.zone_width as f32 * dpi / 2.0) as i32;
                    // A floating pill is reached by the pill itself, not only by the edge above it.
                    let (lx, ly) = ((cx - geom.x) as f32 / geom.k, (cy - geom.y) as f32 / geom.k);
                    let on_pill = island.dock_box().is_some_and(|r| r.contains(lx, ly));
                    // The second bubble (two things going on at once) is reached by itself and opens what it shows.
                    let on_second = island.second_box().is_some_and(|r| r.contains(lx, ly));
                    island.set_aim_second(on_second);
                    on_pill || on_second || cy >= m.1 && cy < m.1 + edge && contains((m.0, m.1, m.2, m.3), cx, cy) && (cx - centre).abs() <= half
                });
                (btn, hot)
            }
            None => (false, false),
        };
        // Only asked when the pointer is in the zone: nothing else depends on it.
        // Last second's answer: asking the system 25 times a second while a game's pointer sits at the top costs.
        let fullscreen = hot && cfg.hide_fullscreen && !island.is_open() && full;
        // The resting notch steps aside for games and videos; asked once a second, it is not free.
        if full_at.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            // Kept up to date while open too, so closing the island over a game hides the notch at once.
            full = cfg.hide_fullscreen && mon.is_some_and(|m| host.fullscreen(m));
            full_at = Some(Instant::now());
            // Open or at rest, the taskbar may have taken the top: take it back, but never fight a game for it.
            if shown && !full {
                host.keep_on_top();
            }
        }
        island.set_rest(!(full && !island.is_open()));
        // Smart: is a window under the notch? Where it would cover a title bar or a tab.
        if cfg.behavior == "smart" && !island.is_open() && under_at.is_none_or(|t| t.elapsed() > Duration::from_millis(400)) {
            under_at = Some(Instant::now());
            if let Some(m) = mon {
                let under = host.window_under((m.0 + m.2) / 2 + (cfg.offset_x as f32 * dpi) as i32, m.1 + (20.0 * dpi) as i32);
                island.set_covering(under);
            }
        }
        let dragging_window = btn && hot && host.moving_window();
        // Far from the island (a quarter of a screen below its edge, no button held, nothing on screen moving).
        let far = !island.is_open() && !btn && cur.zip(mon).is_some_and(|((_, cy, _), m)| (cy - m.1) as f32 > 260.0 * dpi);
        island.set_reduce_motion(reduce);
        let hot = hot && !fullscreen && !dragging_window;
        // Time spent asleep before detecting the cursor is not part of its hover or entrance.
        let dt = if hot && !prev_hot { dt.min(1.0 / 120.0) } else { dt };
        prev_hot = hot;
        island.set_zone(hot, btn && !dragging_window, dt);
        // A button held near the top centre may be carrying a file: the closed notch reaches out to it.
        let carry = match cur {
            Some((cx, cy, true)) if !fullscreen && mon.is_some() && !island.is_open() => {
                let (lx, ly) = ((cx - geom.x) as f32 / geom.k, (cy - geom.y) as f32 / geom.k);
                let dist = ((lx - CANVAS_W / 2.0).powi(2) + (ly - 20.0).powi(2)).sqrt();
                let n = (1.0 - (dist - 60.0) / 300.0).clamp(0.0, 1.0);
                // Asked only when it matters: whether a window is being dragged is a system call.
                if n > 0.0 && !host.moving_window() { n * n * (3.0 - 2.0 * n) } else { 0.0 }
            }
            _ => 0.0,
        };
        island.set_carry(carry);

        // ------------------------------------------------------------------------------ geometry and input
        if let Some(m) = mon {
            // Text that reads well on a laptop is tiny on a big desktop screen: grow a little with the screen's
            // height in logical pixels (950 and under: 1.0, a 1080p screen at 100 %: 1.14), up to 1.2.
            let fit = ((m.3 - m.1) as f32 / dpi / 950.0).clamp(1.0, 1.2);
            let k = dpi * fit * cfg.scale as f32 / 100.0;
            let w = (CANVAS_W * k).ceil() as i32;
            let g = Geometry { x: (m.0 + m.2) / 2 - w / 2 + (cfg.offset_x as f32 * dpi) as i32, y: m.1, k };
            // The resting notch follows the pointer to another monitor: draw it there.
            if (g.x, g.y, g.k) != (geom.x, geom.y, geom.k) {
                island.mark_dirty();
            }
            geom = g;
        }
        let pointer = cur.and_then(|(cx, cy, _)| {
            let (lx, ly) = ((cx - geom.x) as f32 / geom.k, (cy - geom.y) as f32 / geom.k);
            (island.is_open() && lx >= 0.0 && ly >= 0.0 && lx < CANVAS_W && ly < CANVAS_H).then_some((lx, ly))
        });
        island.set_pointer(pointer);
        host.set_input(island.wants_input());
        if island.is_open() {
            if btn && !prev_btn {
                island.press();
            } else if btn && prev_btn {
                island.moved();
            } else if !btn && prev_btn {
                island.release();
            }
        }
        prev_btn = btn;

        pending.extend(host.pump(0));
        for ev in pending.drain(..) {
            match ev {
                HostEvent::Wheel(n) => island.wheel(n),
                HostEvent::Drag(d) => island.drag(d),
                HostEvent::Drop(files) => {
                    // Same condition as `dropped()`: with no phone to send to there is nothing to preview.
                    let slot = if island.model.target().is_some() { ThumbSlot::take() } else { None };
                    if let (Some(path), Some(slot)) = (files.first().cloned(), slot) {
                        let tx = tx.clone();
                        let _ = std::thread::Builder::new().name("island-drop-thumb".into()).spawn(move || {
                            let _slot = slot;
                            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            let img = crate::sys::file_thumbnail(&path, 96, true).and_then(|(w, h, px)| Image::from_rgba(w, h, px));
                            let _ = tx.send(Msg::DropThumb(name, img));
                        });
                    }
                    island.dropped(files);
                }
                HostEvent::Hotkey => island.hotkey(),
                HostEvent::Quick => island.open_quick(),
                HostEvent::Text(s) => island.text(&s),
                HostEvent::Key(k) => island.key(k),
            }
        }

        // ------------------------------------------------------------------------------ adb
        // Asked only while the controls are on screen, every 5 s (the app's own rhythm).
        let adb_peer = island.model.phone_target().map(|p| (p.id.clone(), p.addr.rsplit_once(':').map_or(String::new(), |(ip, _)| ip.to_string())));
        if island.wants_adb() {
            if let Some((peer, ip)) = &adb_peer {
                if adb_at.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                    adb_at = Some(Instant::now());
                    let _ = adb_tx.send(super::adb::Req { peer: peer.clone(), ip: ip.clone(), act: None });
                }
            }
        } else {
            adb_at = None;
        }

        if island.wants_stats() {
            if stats_at.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
                stats_at = Some(Instant::now());
                pc.send(PcReq::Stats);
            }
        } else {
            stats_at = None;
        }
        // Windows' notifications: only while the island is open, every 3 s.
        if island.wants_win_notifs() {
            if notifs_at.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
                notifs_at = Some(Instant::now());
                pc.send(PcReq::Notifs);
            }
        } else {
            notifs_at = None;
        }

        // ------------------------------------------------------------------------------ commands
        let cmds = island.take_cmds();
        if !cmds.is_empty() {
            let ctx = Ctx { target: island.model.target_id(), phone: island.model.phone_target_id(), call_peer: island.model.call().map(|(p, _)| p.clone()) };
            for c in cmds {
                match c {
                    Cmd::Beep => host.beep(),
                    Cmd::Chime => crate::sound::play(crate::sound::Cue::Received, &data),
                    Cmd::AskPc => pc.send(PcReq::State),
                    Cmd::PcSet(what, on) => pc.send(PcReq::Set(what, on)),
                    Cmd::PcBrightness(v) => pc.send(PcReq::Brightness(v)),
                    Cmd::PcSettings(page) => pc.send(PcReq::Settings(page)),
                    Cmd::WinDismiss(id) => pc.send(PcReq::Dismiss(id)),
                    Cmd::WinCenter => pc.send(PcReq::Center),
                    Cmd::WinClear => pc.send(PcReq::Clear),
                    Cmd::WinOpen(aumid) => pc.send(PcReq::Open(aumid)),
                    Cmd::Adb { what, on } => {
                        if let Some((peer, ip)) = &adb_peer {
                            let _ = adb_tx.send(super::adb::Req { peer: peer.clone(), ip: ip.clone(), act: Some((what, on)) });
                        }
                    }
                    Cmd::Lyrics { key, title, artist, duration_ms } => {
                        // One small request, in its own thread: the island never waits for the network.
                        let tx = tx.clone();
                        let _ = std::thread::Builder::new().name("island-lyrics".into()).spawn(move || {
                            let _ = tx.send(Msg::Lyrics(key, crate::lyrics::fetch(&title, &artist, duration_ms)));
                        });
                    }
                    Cmd::AskPcVolume => {
                        let tx = tx.clone();
                        let _ = std::thread::Builder::new().name("island-volume".into()).spawn(move || {
                            let _ = tx.send(Msg::PcVolume(crate::sys::volume()));
                            let _ = tx.send(Msg::PcMutes(crate::sys::muted(false), crate::sys::muted(true)));
                        });
                    }
                    Cmd::PcMute { mic, on } => {
                        let tx = tx.clone();
                        let _ = std::thread::Builder::new().name("island-mute".into()).spawn(move || {
                            if !crate::sys::set_muted(mic, on) {
                                let _ = tx.send(Msg::Note(false, crate::lang::t("No se pudo cambiar el sonido", "Could not change the sound").into(), String::new()));
                            }
                            // Whatever happened, the tile shows what the system says.
                            let _ = tx.send(Msg::PcMutes(crate::sys::muted(false), crate::sys::muted(true)));
                        });
                    }
                    // Sleep blocks until the computer wakes: never on this thread.
                    Cmd::PcPower(what) => {
                        let tx = tx.clone();
                        let _ = std::thread::Builder::new().name("island-power".into()).spawn(move || {
                            if !crate::sys::power(what) {
                                let _ = tx.send(Msg::Note(false, crate::lang::t("No se pudo completar", "Could not do it").into(), String::new()));
                            }
                        });
                    }
                    Cmd::PcShot => {
                        let tx = tx.clone();
                        let _ = std::thread::Builder::new().name("island-pcshot".into()).spawn(move || {
                            // Let the island fold away first, or it is in the picture.
                            std::thread::sleep(Duration::from_millis(1100));
                            // Windows: its own snip-and-crop overlay, like Win + Shift + S. Elsewhere (or without it) a full capture.
                            if super::winctl::open_snip() {
                                return;
                            }
                            let dir = super::pc::downloads_dir().map(|d| d.join("Alero"));
                            let _ = tx.send(match dir.and_then(|d| super::pc::screenshot(&d)) {
                                Some(name) => Msg::Note(true, crate::lang::t("Captura guardada", "Screenshot saved").into(), name),
                                None => Msg::Note(false, crate::lang::t("No se pudo capturar", "Could not capture").into(), String::new()),
                            });
                        });
                    }
                    Cmd::SaveLyrics(on) => {
                        let _ = std::fs::write(&lyrics_file, if on { "on" } else { "off" });
                    }
                    Cmd::Keyboard(on) => host.set_keyboard(on),
                    // The phone's screenshot needs only adb: no reason to start the app's window for it.
                    Cmd::App("shot") => {
                        let (tx, ip) = (tx.clone(), adb_peer.as_ref().map(|(_, ip)| ip.clone()));
                        let _ = std::thread::Builder::new().name("island-shot".into()).spawn(move || {
                            // Same folder as the app's own screenshot (hub.downloads: Downloads/Alero).
                            let dir = super::pc::downloads_dir().map(|d| d.join("Alero"));
                            let why = if ip.is_none() { crate::lang::t("Sin teléfono conectado.", "No phone connected.") } else { crate::lang::t("Requiere la depuración del teléfono.", "The phone needs debugging on.") };
                            let saved = ip.zip(dir).and_then(|(ip, dir)| super::adb::screenshot(&ip, &dir));
                            let _ = tx.send(match saved {
                                Some(name) => Msg::Note(true, crate::lang::t("Captura guardada", "Screenshot saved").into(), name),
                                None => Msg::Note(false, crate::lang::t("No se pudo capturar", "Could not capture").into(), why.into()),
                            });
                        });
                    }
                    Cmd::Thumb { id, path } => {
                        // Read and decoded in its own thread: a 50 MP photo never stalls a frame.
                        let tx = tx.clone();
                        let Some(slot) = ThumbSlot::take() else {
                            let _ = tx.send(Msg::Thumb(id, None));
                            continue;
                        };
                        let _ = std::thread::Builder::new().name("island-thumb".into()).spawn(move || {
                            let _slot = slot;
                            let _ = tx.send(Msg::Thumb(id, received_thumb(&path, 256)));
                        });
                    }
                    // A tile's preview: a file received (path known) is read as any received file is; a file being sent
                    // is one the user chose, so the shell may render it (as for a file dropped on the island).
                    Cmd::BatchThumb { id, path } => {
                        let tx = tx.clone();
                        let own = path.is_none();
                        let (Some(path), Some(slot)) = (path.or_else(|| exec.source(&id)), ThumbSlot::take()) else {
                            let _ = tx.send(Msg::BatchThumb(id, None));
                            continue;
                        };
                        let _ = std::thread::Builder::new().name("island-tile".into()).spawn(move || {
                            let _slot = slot;
                            let img = if own { crate::sys::file_thumbnail(&path, 96, true).and_then(|(w, h, px)| Image::from_rgba(w, h, px)) } else { received_thumb(&path, 96) };
                            let _ = tx.send(Msg::BatchThumb(id, img));
                        });
                    }
                    Cmd::PcSeek(ms) => {
                        exec.run(Cmd::PcSeek(ms), &ctx);
                        media.unpark();
                    }
                    Cmd::PcMedia(k) => {
                        exec.run(Cmd::PcMedia(k), &ctx);
                        if let Some(m) = island.model.pc_media.as_mut() {
                            if k == "toggle" {
                                m.position_ms = m.position_now();
                                m.at = Some(Instant::now());
                                m.playing = !m.playing;
                            }
                        }
                        media.unpark();
                    }
                    c => {
                        if let Some((good, title, text)) = exec.run(c, &ctx) {
                            island.flash(good, title, text);
                        }
                    }
                }
            }
        }

        // ------------------------------------------------------------------------------ time and drawing
        let work = Instant::now();
        let st = island.update(dt);
        let want = island.wants_media();
        if want && !wants.swap(true, Ordering::Relaxed) {
            media.unpark();
        } else if !want {
            wants.store(false, Ordering::Relaxed);
        }
        if st.visible {
            if island.is_open() {
                closed_since = None;
            } else if closed_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(5) && !st.animating {
                // Only the resting notch for a while: the next frame makes a new canvas if it needs one.
                if canvas.take().is_some() {
                    host.trim();
                }
                crop = Vec::new();
                island.release_buffers();
            }
            if st.animating {
                island.take_dirty();
                let size = ((CANVAS_W * geom.k).ceil() as u32, (CANVAS_H * geom.k).ceil() as u32);
                if canvas.is_none() || canvas_key != size || canvas.as_ref().is_some_and(|c| (c.k - geom.k).abs() > 1e-3) {
                    canvas = Some(Canvas::new(CANVAS_W, CANVAS_H, geom.k));
                    canvas_key = size;
                }
                if let Some(cv) = canvas.as_mut() {
                    let t_render = Instant::now();
                    island.render(cv);
                    let render_ms = t_render.elapsed().as_secs_f64() * 1000.0;
                    let (cw, ch) = (cv.width_px(), cv.height_px());
                    match island.crop_box().filter(|_| host.resizes_cleanly()) {
                        // Only the rows and columns the island can reach go to the window.
                        Some(b) => {
                            let x0 = ((b.x * geom.k).floor().max(0.0) as u32).min(cw);
                            let x1 = ((b.right() * geom.k).ceil() as u32).clamp(x0, cw);
                            let y1 = ((b.bottom() * geom.k).ceil() as u32).min(ch);
                            let (w, h) = (x1 - x0, y1);
                            crop.clear();
                            let src = cv.pm.data();
                            for row in 0..h as usize {
                                let at = (row * cw as usize + x0 as usize) * 4;
                                crop.extend_from_slice(&src[at..at + w as usize * 4]);
                            }
                            host.present(Some((&crop, w, h, geom.x + x0 as i32, geom.y)));
                        }
                        None => host.present(Some((cv.pm.data(), cw, ch, geom.x, geom.y))),
                    }
                    shown = true;
                    let present_ms = t_render.elapsed().as_secs_f64() * 1000.0 - render_ms;
                    if let Some(f) = frames.as_mut() {
                        use std::io::Write;
                        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0;
                        let _ = writeln!(f, "{at:.1} {:.2} {:.2} {} {render_ms:.2} {present_ms:.2}", dt * 1000.0, work.elapsed().as_secs_f64() * 1000.0, island.is_open() as u8);
                    }
                }
            }
        } else {
            if shown {
                host.present(None);
                shown = false;
            }
            closed_since.get_or_insert_with(Instant::now);
            // Closed for a while: give the frame buffers back.
            if closed_since.is_some_and(|t| t.elapsed() > Duration::from_secs(5)) {
                if canvas.take().is_some() {
                    host.trim();
                }
                crop = Vec::new();
                island.release_buffers();
            }
        }

        // ------------------------------------------------------------------------------ pacing
        if st.visible && st.animating {
            host.vsync();
        } else if st.visible && island.is_open() {
            pending.extend(host.pump(14));
        } else if full {
            // A game has the screen and the notch is hidden: nothing to hover, the hotkey still wakes the pump.
            pending.extend(host.pump(200));
        } else if far {
            // The pointer is far below the top edge: it takes longer than this to reach the zone, so the hover
            // still answers at once, with 10 wake-ups a second instead of 25.
            pending.extend(host.pump(100));
        } else {
            pending.extend(host.pump(40));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(title: &str, playing: bool, pos: i64) -> crate::sys::Media {
        crate::sys::Media { app: "Spotify".into(), source_url: String::new(), title: title.into(), artist: "A".into(), playing, position_ms: pos, duration_ms: 200_000, actions: 0, speed: 1.0 }
    }

    /// The player thread sends again only what the island would draw differently: a new song, play/pause, a seek.
    #[test]
    fn only_changes_are_sent_again() {
        let a = Some(Sent::of(&m("T", true, 10_000), None));
        assert!(Sent::same(&a, &Some(Sent::of(&m("T", true, 10_300), None))), "the clock running is not a change");
        assert!(!Sent::same(&a, &Some(Sent::of(&m("T", true, 40_000), None))), "a seek is");
        assert!(!Sent::same(&a, &Some(Sent::of(&m("U", true, 10_000), None))), "a new song is");
        assert!(!Sent::same(&a, &Some(Sent::of(&m("T", false, 10_000), None))), "a pause is");
        assert!(!Sent::same(&a, &Some(Sent::of(&m("T", true, 10_000), Some(&[1, 2, 3])))), "a cover is");
        assert!(!Sent::same(&a, &None), "the player closing is");
        assert!(Sent::same(&None, &None), "nothing playing, again, is not");
    }
}

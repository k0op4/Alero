// No console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Desktop tray daemon: runs the engine and the tray icon, and serves the Flutter window over `pb_core::ipc`.
//! The window is started on demand and exits when closed, so idle cost is this process only (N2).
//! Started by the window as `alero_daemon <Launch JSON>`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use pb_core::engine::{Engine, Event, EventSink};
use pb_core::ipc::{self, Launch, Push, Subscribers};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

mod batch;
mod hooks;
mod island;
mod lang;
mod lyrics;
mod pc_files;
mod remote;
mod sound;
mod sys;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod win;
// The platform's toasts, clipboard and file helpers, behind one name.
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(windows)]
use win as platform;

use remote::Remote;

struct Ui {
    exe: PathBuf,
    subs: Arc<Subscribers>,
    last_launch: Mutex<Option<Instant>>,
    engine: OnceLock<Arc<Engine>>,
    remote: Arc<Remote>,
    /// Feeds the island (Windows and Linux); events sent before it starts wait in the channel.
    island: island::Handle,
    /// What the toasts need to know about transfers while no window is open.
    toasts: Arc<Mutex<Toasts>>,
    /// The last notification toasted per key (title, text): an app that posts the same one again is not news.
    seen_notifs: Mutex<std::collections::HashMap<String, (String, String)>>,
    /// The daemon's data folder (where `clips-missed.json` goes).
    data: PathBuf,
    /// Incoming transfers in flight (id -> sender's name), for the `on-file-received` hook.
    incoming: Mutex<std::collections::HashMap<String, String>>,
}

/// Clipboard copies received while no window was open, kept for the app to show (most recent last).
const MISSED_MAX: usize = 30;

/// `list` (the file's JSON array, or anything else: then it starts over) with `entry` added, only the newest `max` kept.
fn add_missed(list: &str, entry: serde_json::Value, max: usize) -> serde_json::Value {
    let mut v = match serde_json::from_str::<serde_json::Value>(list) {
        Ok(serde_json::Value::Array(a)) => a,
        _ => Vec::new(),
    };
    v.push(entry);
    let extra = v.len().saturating_sub(max);
    v.drain(..extra);
    serde_json::Value::Array(v)
}

/// Appends a received copy to `clips-missed.json` (written aside, then renamed). Errors are ignored: it is a courtesy.
fn save_missed(dir: &std::path::Path, text: &str, peer: &str) {
    static LOCK: Mutex<()> = Mutex::new(());
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let file = dir.join("clips-missed.json");
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    let out = add_missed(&old, serde_json::json!({"text": text, "peer": peer, "time": time}), MISSED_MAX);
    let tmp = dir.join("clips-missed.json.tmp");
    if std::fs::write(&tmp, out.to_string()).is_ok() && std::fs::rename(&tmp, &file).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Transfers seen by the toasts: one progress card per batch of files (see `batch`), and one result at its end.
struct Toasts {
    t0: Instant,
    batches: batch::Batches,
    /// Batches whose progress card is on screen (key -> the first file's name, which the card's updates repeat).
    cards: std::collections::HashMap<String, String>,
    /// Folder of the last file received in each batch.
    dirs: std::collections::HashMap<String, PathBuf>,
    /// How a lone received file ended (ok, saved path), held back until its batch closes: another may still join.
    lone: std::collections::HashMap<String, (bool, String)>,
    /// Batches a window took over: it shows their result, not a toast.
    silent: std::collections::HashSet<String>,
}

impl Toasts {
    fn now(&self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }

    /// Follows every transfer event, window or not, so a batch never stays open for lack of its end.
    fn track(&mut self, e: &Event) {
        let now = self.now();
        match e {
            Event::TransferStarted { id, peer_id, peer_name, name, size, incoming } => self.batches.start(now, id, peer_id, peer_name, *incoming, name, *size),
            Event::TransferProgress { id, done, total, bytes_per_sec } => self.batches.progress(id, *done, *total, *bytes_per_sec),
            Event::TransferFinished { id, ok, message, .. } => self.batches.finish(now, id, *ok, message),
            _ => {}
        }
    }

    /// Closes the batches that are over: a group of files gets its single result now.
    fn close_over(&mut self) {
        let now = self.now();
        for key in self.batches.poll(now) {
            let dir = self.dirs.remove(&key);
            let had_card = self.cards.remove(&key).is_some();
            let silent = self.silent.remove(&key);
            let lone = self.lone.remove(&key);
            #[cfg(any(windows, target_os = "linux"))]
            if let (Some((ok, path)), false) = (&lone, silent) {
                if self.batches.find(&key).is_some_and(|b| b.n() == 1) {
                    if *ok && !path.is_empty() {
                        // Opening an executable would run it: transfer_done offers only its folder.
                        platform::transfer_done(&key, std::path::Path::new(path));
                    } else if had_card {
                        platform::transfer_clear(&key);
                    }
                    continue;
                }
            }
            let Some(b) = self.batches.find(&key).filter(|b| b.n() > 1) else { continue };
            #[cfg(any(windows, target_os = "linux"))]
            {
                if had_card {
                    platform::transfer_clear(&key);
                }
                if !silent {
                    let (title, body) = if b.failed() == 0 { (b.sent(), b.peer_name.clone()) } else { (b.partial(), format!("{} {}", b.failed(), lang::t("no se completaron", "did not finish"))) };
                    let buttons: Vec<platform::Button> = dir.filter(|_| b.incoming).map(|d| platform::Button::Open(lang::t("Carpeta", "Folder").into(), d)).into_iter().collect();
                    platform::toast_buttons(&title, &body, &buttons, |_| {});
                }
            }
            #[cfg(not(any(windows, target_os = "linux")))]
            let _ = (b, had_card, silent, dir, lone);
        }
    }
}

/// After the last file of a group ended, waits for the gap to pass and closes the batch.
#[cfg(any(windows, target_os = "linux"))]
fn settle(toasts: Arc<Mutex<Toasts>>, incoming: bool) {
    let gap = if incoming { batch::GAP_IN } else { batch::GAP_OUT };
    let _ = std::thread::Builder::new().name("batch-toast".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs_f64(gap + 0.1));
        toasts.lock().unwrap_or_else(|e| e.into_inner()).close_over();
    });
}

/// Sounds the end of the batch of `id` once nothing of it moves, after a moment: another file may still start.
fn cue_when_over(toasts: &Arc<Mutex<Toasts>>, id: &str, data: &std::path::Path) {
    let idle = |toasts: &Arc<Mutex<Toasts>>, id: &str| {
        let t = toasts.lock().unwrap_or_else(|e| e.into_inner());
        t.batches.find(id).filter(|b| b.running() == 0).map(|b| (b.n(), b.cue(sound::is_taken)))
    };
    let Some((n, _)) = idle(toasts, id) else { return };
    let (toasts, id, data) = (toasts.clone(), id.to_string(), data.to_path_buf());
    let _ = std::thread::Builder::new().name("cue-wait".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs_f64(batch::GAP_OUT));
        // More files since then: the last one to end sounds for all.
        if let Some((m, Some(cue))) = idle(&toasts, &id) {
            if m == n {
                sound::play(cue, &data);
            }
        }
    });
}

impl Ui {
    /// `hooks/on-file-received <saved path> <sender name>` when a file from another device has been saved.
    fn hook(&self, e: &Event) {
        let mut m = self.incoming.lock().unwrap_or_else(|x| x.into_inner());
        match e {
            Event::TransferStarted { id, peer_name, incoming: true, .. } => {
                m.insert(id.clone(), peer_name.clone());
            }
            Event::TransferFinished { id, ok, path, .. } => {
                if let (Some(from), true, false) = (m.remove(id), *ok, path.is_empty()) {
                    hooks::run(&self.data, "on-file-received", vec![path.clone(), from]);
                }
            }
            _ => {}
        }
    }

    /// Focuses an open window, or starts one.
    fn show(&self) {
        if !self.subs.push(&Push::Show) {
            self.launch();
        }
    }

    /// A phone control the island asked for that only the app runs: kept for the window it starts if none is open.
    fn control(&self, peer: &str, what: &str) {
        let event = pb_core::engine::Event::Message { peer_id: peer.into(), kind: pb_core::ipc::ISLAND_CONTROL.into(), body: serde_json::json!({"what": what}) };
        if !self.subs.push(&Push::Event { event }) {
            self.launch();
        }
    }

    fn launch(&self) {
        // The window needs ~2 s to connect; don't start several for a burst of events.
        let mut last = self.last_launch.lock().unwrap();
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
            return;
        }
        *last = Some(Instant::now());
        let _ = Command::new(&self.exe).spawn();
    }
}

struct Sink(Arc<Ui>);

impl EventSink for Sink {
    fn on_event(&self, e: Event) {
        self.0.hook(&e);
        self.0.island.feed(e.clone());
        self.0.toasts.lock().unwrap_or_else(|x| x.into_inner()).track(&e);
        if let Event::TransferFinished { id, .. } = &e {
            cue_when_over(&self.0.toasts, id, &self.0.data);
        }
        // Remote control, screen sharing and this computer's own info are answered here, window or not.
        if let Some(engine) = self.0.engine.get() {
            match &e {
                Event::Message { peer_id, kind, body } if self.0.remote.handle(engine, peer_id, kind, body) => return,
                Event::PeerChanged { peer } if peer.trusted && peer.state == pb_core::engine::PeerState::Connected => {
                    self.0.remote.push_info(engine, Some(&peer.id));
                }
                _ => {}
            }
        }
        // An offer the island shows is answered there: opening the window too would replay it once the island is done.
        let island_answers = matches!(e, Event::TransferOffer { .. }) && self.0.island.shows_offers();
        let needs_user = !island_answers && matches!(e, Event::PairRequest { .. } | Event::TransferOffer { .. });
        // Undelivered requests are replayed by `Subscribers` to the window we start here.
        let push = Push::Event { event: e.clone() };
        let delivered = if island_answers { self.0.subs.push_live(&push) } else { self.0.subs.push(&push) };
        if delivered {
            // The window took over mid-transfer: its own UI shows the result, so the card must not linger.
            #[cfg(any(windows, target_os = "linux"))]
            if let Event::TransferFinished { id, .. } = &e {
                let mut t = self.0.toasts.lock().unwrap_or_else(|x| x.into_inner());
                let key = t.batches.find(id).map_or_else(|| id.clone(), |b| b.key().to_string());
                t.silent.insert(key.clone());
                if t.cards.remove(&key).is_some() {
                    platform::transfer_clear(&key);
                }
                // No toast waits for these: tidy the ones that are over.
                t.close_over();
            }
            return;
        }
        if needs_user {
            self.0.launch();
        } else if !island_answers {
            self.0.alone(e);
        }
    }
}

impl Ui {
    /// No window open: what the phone sends still reaches the user (toast, clipboard), and the phone still
    /// learns what this computer is. With a window open, the Flutter side does all of this.
    fn alone(&self, e: Event) {
        let Some(engine) = self.engine.get() else { return };
        match e {
            Event::Message { peer_id, kind, body } => {
                let s = |k: &str| body[k].as_str().unwrap_or("").to_string();
                match kind.as_str() {
                    #[cfg(any(windows, target_os = "linux"))]
                    "pb.x.notif.posted" => {
                        // Your own message last (an answer) and an unchanged repost are not news.
                        let own = body["messages"].as_array().and_then(|m| m.last()).is_some_and(|m| m["out"].as_bool() == Some(true));
                        let (key, now) = (s("key"), (s("title"), s("text")));
                        let mut seen = self.seen_notifs.lock().unwrap_or_else(|x| x.into_inner());
                        if seen.len() >= 64 {
                            seen.clear();
                        }
                        let same = seen.get(&key) == Some(&now);
                        if own {
                            seen.remove(&key);
                        } else {
                            seen.insert(key, now);
                        }
                        if !own && !same {
                            let title = if s("title").is_empty() { s("app") } else { format!("{} · {}", s("app"), s("title")) };
                            platform::toast_icon(&title, &s("text"), &s("pkg"), &s("icon"));
                        }
                    }
                    #[cfg(any(windows, target_os = "linux"))]
                    "pb.x.notif.removed" => {
                        self.seen_notifs.lock().unwrap_or_else(|x| x.into_inner()).remove(&s("key"));
                    }
                    #[cfg(any(windows, target_os = "linux"))]
                    "pb.x.clip" if !s("text").is_empty() => {
                        platform::set_clipboard(&s("text"));
                        let from = engine.peers().into_iter().find(|p| p.id == peer_id).map(|p| p.name).unwrap_or_default();
                        save_missed(&self.data, &s("text"), &from);
                        platform::toast(lang::t("Portapapeles copiado", "Clipboard copied"), &format!("{} {from}", lang::t("Recibido de", "Received from")));
                    }
                    _ => {}
                }
            }
            // A file waits for consent: answer from the toast. Nothing is downloaded until Aceptar.
            #[cfg(any(windows, target_os = "linux"))]
            Event::TransferOffer { id, peer_name, name, size, .. } => {
                let engine = engine.clone();
                let mb = size as f64 / (1024.0 * 1024.0);
                platform::toast_buttons(
                    &if lang::spanish() { format!("{peer_name} quiere enviarte un archivo") } else { format!("{peer_name} wants to send you a file") },
                    &format!("{name} · {mb:.1} MB"),
                    &[platform::Button::Call(lang::t("Rechazar", "Decline").into(), format!("decline:{id}")), platform::Button::Call(lang::t("Aceptar", "Accept").into(), format!("accept:{id}"))],
                    // The engine ignores a second answer, so repeated clicks cannot start two downloads.
                    move |arg| match arg.split_once(':') {
                        Some(("accept", id)) => engine.respond_transfer(id, true),
                        Some(("decline", id)) => engine.respond_transfer(id, false),
                        _ => {}
                    },
                );
            }
            #[cfg(any(windows, target_os = "linux"))]
            Event::TransferStarted { id, peer_name, name, size, incoming, .. } => {
                let mut t = self.toasts.lock().unwrap_or_else(|x| x.into_inner());
                t.close_over();
                // One card for the whole batch, named by its first file; later files only move its bar.
                let key = t.batches.find(&id).map_or_else(|| id.clone(), |b| b.key().to_string());
                if t.cards.insert(key.clone(), name.clone()).is_none() {
                    let (engine, toasts) = (engine.clone(), self.toasts.clone());
                    platform::transfer_start(&key, incoming, &peer_name, &name, size, move |arg| {
                        if let Some(("cancel", key)) = arg.split_once(':') {
                            // On a batch's card it cancels every file still moving.
                            let ids: Vec<String> = toasts.lock().unwrap_or_else(|x| x.into_inner()).batches.find(key).map_or_else(Vec::new, |b| b.items.iter().filter(|i| i.fin == batch::Fin::Running).map(|i| i.id.clone()).collect());
                            ids.iter().for_each(|i| engine.cancel_transfer(i));
                        }
                    });
                }
            }
            #[cfg(any(windows, target_os = "linux"))]
            Event::TransferProgress { id, done, total, bytes_per_sec } => {
                let t = self.toasts.lock().unwrap_or_else(|x| x.into_inner());
                let Some(b) = t.batches.find(&id) else { return };
                let Some(name) = t.cards.get(b.key()) else { return };
                if b.n() > 1 {
                    let (done, total) = b.bytes();
                    platform::transfer_progress(b.key(), &b.title(), done, total, b.rate());
                } else {
                    platform::transfer_progress(b.key(), name, done, total, bytes_per_sec);
                }
            }
            #[cfg(any(windows, target_os = "linux"))]
            Event::TransferFinished { id, ok, path, .. } => {
                let mut t = self.toasts.lock().unwrap_or_else(|x| x.into_inner());
                let Some((key, n, idle, incoming)) = t.batches.find(&id).map(|b| (b.key().to_string(), b.n(), b.running() == 0, b.incoming)) else { return };
                if ok && !path.is_empty() {
                    if let Some(d) = std::path::Path::new(&path).parent() {
                        t.dirs.insert(key.clone(), d.to_path_buf());
                    }
                }
                if n > 1 || incoming {
                    // A file of a group ends silently: the group's result comes once, when all are over. A received
                    // one waits too (another may join), its card staying where it is.
                    if n == 1 {
                        t.lone.insert(key, (ok, path));
                    }
                    if idle {
                        settle(self.toasts.clone(), incoming);
                    }
                    return;
                }
                let had_card = t.cards.remove(&key).is_some();
                if ok && !path.is_empty() {
                    // Opening an executable would run it: transfer_done offers only its folder.
                    platform::transfer_done(&id, std::path::Path::new(&path));
                } else if had_card {
                    platform::transfer_clear(&id);
                }
                if idle {
                    settle(self.toasts.clone(), incoming);
                }
            }
            _ => {}
        }
    }
}

enum UserEvent {
    Menu(MenuEvent),
    Tray(TrayIconEvent),
}

fn main() {
    let launch: Launch = match std::env::args().nth(1).map(|a| serde_json::from_str(&a)) {
        Some(Ok(l)) => l,
        _ => {
            eprintln!("uso: alero_daemon <Launch JSON> (lo lanza la app)");
            std::process::exit(2);
        }
    };
    let data = launch.config.data_dir.clone();
    lang::init(&data);
    let fail = |msg: String| -> ! {
        // The window reads this to explain why it could not connect.
        let _ = std::fs::create_dir_all(&data);
        let _ = std::fs::write(data.join("daemon-error.txt"), &msg);
        std::process::exit(1);
    };
    let subs = Arc::new(Subscribers::default());
    let (island_handle, island_rx, island_tx) = island::channel();
    let ui = Arc::new(Ui {
        island: island_handle,
        exe: launch.ui,
        subs: subs.clone(),
        last_launch: Mutex::new(None),
        engine: OnceLock::new(),
        remote: Remote::new(data.clone()),
        toasts: Arc::new(Mutex::new(Toasts { t0: Instant::now(), batches: Default::default(), cards: Default::default(), dirs: Default::default(), silent: Default::default(), lone: Default::default() })),
        data: data.clone(),
        seen_notifs: Mutex::new(Default::default()),
        incoming: Mutex::new(Default::default()),
    });
    #[cfg(any(windows, target_os = "linux"))]
    platform::register_app();
    sys::keep_com_alive();
    let engine = match Engine::start(launch.config, Arc::new(Sink(ui.clone()))) {
        Ok(e) => Arc::new(e),
        Err(e) => fail(e),
    };
    let _ = ui.engine.set(engine.clone());
    ui.remote.spawn_status(engine.clone());
    {
        let (ui2, ui3) = (ui.clone(), ui.clone());
        island::spawn(island_rx, island_tx, data.clone(), engine.clone(), Box::new(move || ui2.show()), Box::new(move |peer, what| ui3.control(peer, what)));
    }
    let claude: ipc::ClaudeSink = {
        let ui = ui.clone();
        Arc::new(move |hook, reply, gone| ui.island.claude(hook, reply, gone))
    };
    if let Err(e) = ipc::listen(&data, engine.clone(), subs.clone(), claude) {
        fail(format!("canal local: {e}"));
    }
    let _ = std::fs::remove_file(data.join("daemon-error.txt"));

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(move |e| {
        let _ = proxy.send_event(UserEvent::Menu(e));
    }));
    let proxy = event_loop.create_proxy();
    TrayIconEvent::set_event_handler(Some(move |e| {
        let _ = proxy.send_event(UserEvent::Tray(e));
    }));

    let open = MenuItem::new(lang::t("Abrir Alero", "Open Alero"), true, None);
    let quit = MenuItem::new(lang::t("Salir", "Quit"), true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &quit]).expect("tray menu");
    let (open_id, quit_id) = (open.id().clone(), quit.id().clone());
    let _tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Alero")
        .with_icon(icon())
        .build()
        .unwrap_or_else(|e| fail(format!("icono de bandeja: {e}")));

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            tao::event::Event::UserEvent(UserEvent::Tray(TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            })) => ui.show(),
            tao::event::Event::UserEvent(UserEvent::Menu(m)) if m.id == open_id => ui.show(),
            tao::event::Event::UserEvent(UserEvent::Menu(m)) if m.id == quit_id => {
                subs.push(&Push::Quit);
                engine.shutdown();
                let _ = std::fs::remove_file(data.join(ipc::IPC_FILE));
                *flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

fn icon() -> Icon {
    let mut r = png::Decoder::new(std::io::Cursor::new(&include_bytes!("../icon.png")[..])).read_info().expect("icon.png");
    let mut buf = vec![0; r.output_buffer_size().expect("icon size")];
    let info = r.next_frame(&mut buf).expect("icon.png");
    assert_eq!(info.color_type, png::ColorType::Rgba, "icon.png must be RGBA");
    buf.truncate(info.buffer_size());
    Icon::from_rgba(buf, info.width, info.height).expect("icon")
}

#[cfg(test)]
mod tests {
    use super::add_missed;
    use serde_json::json;

    #[test]
    fn missed_copies_are_appended_and_only_the_newest_kept() {
        let mut list = String::new();
        for i in 0..5 {
            list = add_missed(&list, json!({"text": format!("t{i}"), "peer": "P", "time": i}), 3).to_string();
        }
        let v: Vec<serde_json::Value> = serde_json::from_str(&list).unwrap();
        assert_eq!(v.iter().map(|e| e["text"].as_str().unwrap()).collect::<Vec<_>>(), ["t2", "t3", "t4"]);
        assert_eq!(v[0]["peer"], "P");
        // A damaged file starts over instead of failing.
        assert_eq!(add_missed("{oops", json!({"text": "x"}), 3).as_array().unwrap().len(), 1);
    }
}

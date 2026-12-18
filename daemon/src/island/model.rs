//! What the island knows about the connected devices. It is fed with the engine's events (`Event`) and holds just
//! what the screens need: no I/O and no drawing, so it can be tested on its own.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use base64::Engine as _;
use pb_core::engine::{Event, PeerState, PeerView};
use serde_json::Value;

use super::gfx::{decode_image, Image};
use crate::batch::Batches;

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub phone: bool,
    pub battery: i32,
    pub charging: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PhoneSt {
    pub dnd: bool,
    pub torch: bool,
    pub finding: bool,
    pub ringer: String,
    pub media: i32,
    pub media_max: i32,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct Call {
    pub ringing: bool,
    pub can_answer: bool,
    pub name: String,
    pub text: String,
    /// The phone's microphone is muted.
    pub muted: bool,
    /// When it was answered (the compact island's timer); None while it rings.
    pub since: Option<Instant>,
}

#[derive(Clone, Debug)]
pub struct Offer {
    pub id: String,
    pub peer_id: String,
    pub peer_name: String,
    pub name: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum XState {
    Running,
    Done,
    Failed(String),
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct Xfer {
    pub id: String,
    pub name: String,
    pub peer_name: String,
    pub incoming: bool,
    pub done: u64,
    pub total: u64,
    pub rate: u64,
    pub state: XState,
    pub at: Instant,
    /// Where a received file was saved, once it is done.
    pub path: Option<std::path::PathBuf>,
    /// A saved file's preview (decoded off the drawing thread, see `run.rs`).
    pub thumb: Option<Image>,
}

impl Xfer {
    /// A received file, saved: the island asks what to do with it.
    pub fn saved(&self) -> Option<&std::path::Path> {
        self.path.as_deref().filter(|_| self.incoming && self.state == XState::Done)
    }

    /// The saved file's extension, lowercase ("" when it has none).
    pub fn ext(&self) -> String {
        self.saved().and_then(|p| p.extension()).and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
    }
}

impl Xfer {
    /// A download of this computer (see `pc`), not a transfer with a phone.
    pub fn local(&self) -> bool {
        self.id.starts_with(super::pc::PC_ID)
    }

    /// Its size is not known (a browser's partial file): the bar cannot say how far it is.
    pub fn no_total(&self) -> bool {
        self.local() && self.state == XState::Running && self.total == 0
    }

    pub fn fraction(&self) -> f32 {
        if self.state == XState::Done {
            1.0
        } else if self.total == 0 {
            0.0
        } else {
            (self.done as f64 / self.total as f64).clamp(0.0, 1.0) as f32
        }
    }
}

#[derive(Clone)]
pub struct Notif {
    pub key: String,
    /// The phone it came from: its notifications leave with it.
    pub peer: String,
    pub app: String,
    pub pkg: String,
    pub title: String,
    pub text: String,
    pub at: Instant,
    /// The phone can answer it in place (a chat with a reply action).
    pub replyable: bool,
    /// The app has a "mark as read" action.
    pub markable: bool,
    /// The sender's picture (the chat's contact photo), when the app gives one.
    pub avatar: Option<Image>,
}

/// How a notification of this computer's Windows is told from the phone's (a phone's key never starts like this).
pub const WIN: &str = "win:";

impl Notif {
    pub fn is_win(&self) -> bool {
        self.peer.is_empty() && self.key.starts_with(WIN)
    }
}

/// Entries the clipboard history keeps, all of them on its page.
pub const CLIPS: usize = 6;
/// A longer copy is left out: cut, it would no longer be what was copied.
const CLIP_MAX: usize = 100_000;

#[derive(Clone, Debug)]
pub struct Clip {
    pub text: String,
    pub from: String,
}

/// What a media player reports. The computer's own player and the phone's use the same shape.
#[allow(dead_code)]
#[derive(Clone, Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub app: String,
    /// The phone's package (the computer's player id is in `app`).
    pub pkg: String,
    /// The PC media worker verified this source, including the browser when applicable.
    pub approved_source: bool,
    /// The website that plays it, when a browser does ("YouTube"); empty for apps.
    pub site: String,
    pub playing: bool,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub speed: f64,
    pub at: Option<Instant>,
    pub art: Option<Image>,
    /// Icon of the app that plays (Spotify, YouTube, the browser).
    pub icon: Option<Image>,
}

impl Media {
    pub fn island_allowed(&self) -> bool {
        !self.is_empty() && (self.approved_source || super::media::phone_allowed(if self.pkg.is_empty() { &self.app } else { &self.pkg }, &self.title))
    }

    /// Position now, extrapolated from the last report while it plays (reports come only on change: no cap on its age).
    pub fn position_now(&self) -> i64 {
        let extra = match (self.playing, self.at) {
            (true, Some(t)) => (t.elapsed().as_millis() as f64 * self.speed.max(0.0)) as i64,
            _ => 0,
        };
        let p = self.position_ms + extra;
        if self.duration_ms > 0 {
            p.clamp(0, self.duration_ms)
        } else {
            p.max(0)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.title.is_empty() && self.artist.is_empty()
    }
}

/// Something worth waking the island for.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    Call,
    Offer(String),
    XferStarted(String),
    XferDone(String, bool),
    Notif(String),
    Clip,
    /// The phone appeared or disappeared: the screens must pick another target.
    Peers,
    /// The phone answered a reply sent from the island: sent or not.
    Replied(bool),
    /// A paired device connected (true) or disconnected: (peer id, name, up). Debounced by `link`.
    Link(String, String, bool),
    /// A notification left the list (answered, removed, its phone gone): its key.
    NotifGone(String),
    /// A group of transfers is over (nothing running, no more joining): the id that names the batch.
    BatchDone(String),
}

#[derive(Default)]
pub struct Model {
    pub peers: Vec<PeerView>,
    /// Picture of each phone, by peer id (the app finds them; see `load_devices`).
    pub devices: HashMap<String, Image>,
    /// Phones reachable by adb now, with their radios (the island's extra controls).
    pub adb: HashMap<String, super::adb::Radios>,
    /// A phone was just plugged in (taken by the island to show the charging activity).
    pub charging_started: bool,
    pub info: HashMap<String, Info>,
    pub phone: HashMap<String, PhoneSt>,
    pub calls: HashMap<String, Call>,
    /// Calls in progress on a phone that was lost: who, since when, and when it was lost.
    dropped: HashMap<String, (String, Instant, Instant)>,
    /// The call that just ended (taken by the island to say how long it lasted).
    pub ended: Option<Call>,
    pub offers: Vec<Offer>,
    pub xfers: Vec<Xfer>,
    /// Transfers grouped by peer and direction: the island shows one progress for each group.
    pub batches: Batches,
    /// The island's clock in seconds (set every frame): batches measure their gaps with it.
    pub now: f64,
    pub notifs: VecDeque<Notif>,
    pub clips: VecDeque<Clip>,
    /// What the island itself just put back on the clipboard: it is not a new copy.
    pub echo: Option<String>,
    pub phone_media: Option<Media>,
    pub pc_media: Option<Media>,
    /// The device picked with the switch (none: the first phone connected, else this computer).
    pub chosen: Option<String>,
    icons: HashMap<String, Image>,
    media_key: String,
    /// The peer that reported `phone_media`.
    media_peer: Option<String>,
}

/// `island-devices.json` (written by the app): `{"peer id": "path of its picture"}`. Pictures that cannot be read or
/// are not PNG/JPEG are left out (the island then draws its generic phone).
pub fn load_devices(json: &str) -> HashMap<String, Image> {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(json) else { return HashMap::new() };
    map.iter()
        .filter_map(|(id, p)| {
            let bytes = std::fs::read(p.as_str()?).ok()?;
            // Shown about 48 px tall: a 1000 px render sampled straight down that far comes out jagged.
            Some((id.clone(), decode_image(&bytes)?.shrunk(160)))
        })
        .collect()
}

/// A paired device that is connected: the only kind the connect / disconnect alerts are about.
fn linked(p: &PeerView) -> bool {
    p.trusted && p.state == PeerState::Connected
}

/// Dialers and chats wrap names in bidi isolates (U+2066..2069) and marks: invisible, but the fonts draw them as boxes.
fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").chars().filter(|c| !matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')).collect()
}

/// The chat's last message is your own.
fn own_last(b: &Value) -> bool {
    b["messages"].as_array().and_then(|m| m.last()).is_some_and(|m| m["out"].as_bool() == Some(true))
}

fn b64(v: &Value) -> Option<Vec<u8>> {
    let t = v.as_str().filter(|t| !t.is_empty())?;
    base64::engine::general_purpose::STANDARD.decode(t).ok()
}

impl Model {
    pub fn set_peers(&mut self, peers: Vec<PeerView>) {
        self.peers = peers;
    }

    /// Drops what only made sense while the peer was there.
    fn forget(&mut self, id: &str) -> Vec<Notice> {
        // Losing the phone for a moment is not hanging up: if the same call is there when it returns, it goes on counting.
        if let Some((name, since)) = self.calls.remove(id).and_then(|c| c.since.map(|t| (c.name, t))) {
            self.dropped.insert(id.to_string(), (name, since, Instant::now()));
        }
        self.offers.retain(|o| o.peer_id != id);
        if self.media_peer.as_deref() == Some(id) {
            self.phone_media = None;
            self.media_key.clear();
            self.media_peer = None;
        }
        self.drop_notifs(|n| n.peer == id)
    }

    /// Takes out the notifications the test says, saying which went.
    fn drop_notifs(&mut self, gone: impl Fn(&Notif) -> bool) -> Vec<Notice> {
        let keys: Vec<String> = self.notifs.iter().filter(|n| gone(n)).map(|n| n.key.clone()).collect();
        self.notifs.retain(|n| !keys.contains(&n.key));
        keys.into_iter().map(Notice::NotifGone).collect()
    }

    /// A received file that ended while it is still the only one of its batch: another may join within the gap, so
    /// its end is not shown until the batch closes.
    pub fn held(&self, id: &str) -> bool {
        self.batches.find(id).is_some_and(|b| b.incoming && b.n() == 1 && !b.closed && b.running() == 0)
    }

    /// The id that names the batch this transfer belongs to (its own when it is in none).
    pub fn batch_key(&self, id: &str) -> String {
        self.batches.find(id).map_or_else(|| id.to_string(), |b| b.key().to_string())
    }

    /// Paired phones that are connected now.
    pub fn phones(&self) -> Vec<&PeerView> {
        self.peers.iter().filter(|p| p.trusted && p.state == PeerState::Connected && self.info.get(&p.id).is_some_and(|i| i.phone)).collect()
    }

    pub fn is_phone(&self, id: &str) -> bool {
        self.info.get(id).is_some_and(|i| i.phone)
    }

    /// What the switch goes through: the phones, then the other computers. Without a phone this computer
    /// (None) comes first.
    pub fn choices(&self) -> Vec<Option<&PeerView>> {
        let phones = self.phones();
        let computers = self.peers.iter().filter(|p| p.trusted && p.state == PeerState::Connected && self.info.get(&p.id).is_some_and(|i| !i.phone));
        let this = phones.is_empty().then_some(None);
        this.into_iter().chain(phones.iter().copied().chain(computers).map(Some)).collect()
    }

    /// The device files and the clipboard go to. None: this computer.
    pub fn target(&self) -> Option<&PeerView> {
        let all = self.choices();
        all.iter().flatten().find(|p| Some(&p.id) == self.chosen.as_ref()).copied().or_else(|| all.first().copied().flatten())
    }

    /// The phone the phone's own controls talk to, also while a computer is picked.
    pub fn phone_target(&self) -> Option<&PeerView> {
        self.target().filter(|p| self.is_phone(&p.id)).or_else(|| self.phones().first().copied())
    }

    pub fn phone_target_id(&self) -> Option<String> {
        self.phone_target().map(|p| p.id.clone())
    }

    pub fn target_id(&self) -> Option<String> {
        self.target().map(|p| p.id.clone())
    }

    /// Moves to the next choice (when there are several).
    pub fn cycle_target(&mut self) {
        let ids: Vec<Option<String>> = self.choices().iter().map(|p| p.map(|p| p.id.clone())).collect();
        if ids.len() < 2 {
            return;
        }
        let now = self.target_id();
        let cur = ids.iter().position(|i| *i == now).unwrap_or(0);
        self.chosen = ids[(cur + 1) % ids.len()].clone();
    }

    pub fn icon(&self, pkg: &str) -> Option<&Image> {
        self.icons.get(pkg)
    }

    pub fn call(&self) -> Option<(&String, &Call)> {
        self.calls.iter().next()
    }

    #[allow(dead_code)]
    pub fn running(&self) -> impl Iterator<Item = &Xfer> {
        self.xfers.iter().filter(|x| x.state == XState::Running)
    }

    /// A copy made on this computer: newest first, each text once. False when there is nothing to show.
    pub fn copied_here(&mut self, text: String) -> bool {
        let same = |a: &str, b: &str| a.replace("\r\n", "\n") == b.replace("\r\n", "\n");
        if self.echo.take().is_some_and(|e| same(&e, &text)) || text.trim().is_empty() || text.len() > CLIP_MAX || self.clips.front().is_some_and(|c| same(&c.text, &text)) {
            return false;
        }
        self.clips.retain(|c| !same(&c.text, &text));
        self.clips.push_front(Clip { text, from: String::new() });
        self.clips.truncate(CLIPS);
        true
    }

    /// Updates the state from one engine event. The returned notices say what the user should be shown.
    pub fn feed(&mut self, e: &Event) -> Vec<Notice> {
        let mut out = Vec::new();
        match e {
            Event::PeerChanged { peer } => {
                let was = self.peers.iter().any(|p| p.id == peer.id && linked(p));
                match self.peers.iter_mut().find(|p| p.id == peer.id) {
                    Some(p) => *p = peer.clone(),
                    None => self.peers.push(peer.clone()),
                }
                if peer.state != PeerState::Connected {
                    // Files travel on connections of their own: losing the control one does not end them. Only a
                    // disconnection on purpose does (and the engine then reports each one anyway).
                    if peer.detail.starts_with("paused") {
                        self.batches.abort_peer(self.now, &peer.id);
                    }
                    out.extend(self.forget(&peer.id));
                }
                out.push(Notice::Peers);
                if was != linked(peer) {
                    out.push(Notice::Link(peer.id.clone(), peer.name.clone(), !was));
                }
            }
            Event::PeerGone { id } => {
                self.batches.abort_peer(self.now, id);
                let gone = self.peers.iter().find(|p| &p.id == id && linked(p)).map(|p| p.name.clone());
                self.peers.retain(|p| &p.id != id);
                out.extend(self.forget(id));
                out.push(Notice::Peers);
                if let Some(name) = gone {
                    out.push(Notice::Link(id.clone(), name, false));
                }
            }
            Event::TransferOffer { id, peer_id, peer_name, name, size } => {
                self.offers.retain(|o| &o.id != id);
                self.offers.push(Offer { id: id.clone(), peer_id: peer_id.clone(), peer_name: peer_name.clone(), name: name.clone(), size: *size });
                if self.offers.len() > 16 {
                    self.offers.remove(0);
                }
                out.push(Notice::Offer(id.clone()));
            }
            Event::TransferStarted { id, peer_id, peer_name, name, size, incoming } => {
                // The offer is answered: it is a transfer now.
                self.offers.retain(|o| &o.id != id);
                self.xfers.retain(|x| &x.id != id);
                self.xfers.insert(0, Xfer { id: id.clone(), name: name.clone(), peer_name: peer_name.clone(), incoming: *incoming, done: 0, total: *size, rate: 0, state: XState::Running, at: Instant::now(), path: None, thumb: None });
                if !id.starts_with(super::pc::PC_ID) {
                    self.batches.start(self.now, id, peer_id, peer_name, *incoming, name, *size);
                }
                // A burst of downloads of this computer never pushes out a running phone transfer.
                while self.xfers.len() > 8 {
                    let at = self.xfers.iter().rposition(|x| x.state != XState::Running || x.local()).unwrap_or(self.xfers.len() - 1);
                    self.xfers.remove(at);
                }
                if self.xfers.iter().any(|x| &x.id == id) {
                    out.push(Notice::XferStarted(id.clone()));
                }
            }
            Event::TransferProgress { id, done, total, bytes_per_sec } => {
                self.batches.progress(id, *done, *total, *bytes_per_sec);
                if let Some(x) = self.xfers.iter_mut().find(|x| &x.id == id) {
                    x.done = *done;
                    x.total = *total;
                    x.rate = *bytes_per_sec;
                }
            }
            Event::TransferFinished { id, ok, message, path, .. } => {
                self.offers.retain(|o| &o.id != id);
                self.batches.finish(self.now, id, *ok, message);
                if *ok && !path.is_empty() {
                    self.batches.set_path(id, path);
                }
                if let Some(x) = self.xfers.iter_mut().find(|x| &x.id == id) {
                    x.state = if *ok { XState::Done } else { XState::Failed(message.clone()) };
                    x.at = Instant::now();
                    x.path = (*ok && !path.is_empty()).then(|| path.into());
                    // A browser names its file at the end ("Unconfirmed 123.crdownload"): the card shows the real name.
                    if let (true, Some(n)) = (x.local(), x.path.as_ref().and_then(|p| p.file_name())) {
                        x.name = n.to_string_lossy().into_owned();
                    }
                    out.push(Notice::XferDone(id.clone(), *ok));
                }
            }
            Event::Message { peer_id, kind, body } => out.extend(self.message(peer_id, kind, body)),
            _ => {}
        }
        out
    }

    fn message(&mut self, peer: &str, kind: &str, b: &Value) -> Vec<Notice> {
        let mut out: Vec<Notice> = self.message_one(peer, kind, b).into_iter().collect();
        out.extend(self.notif_sync(peer, kind, b));
        out
    }

    /// The messages that take notifications out of the list (the one that puts them in is in `message_one`).
    fn notif_sync(&mut self, peer: &str, kind: &str, b: &Value) -> Vec<Notice> {
        let key = s(b, "key");
        match kind {
            // A chat that ends with your own message was answered: it is not a notification any more.
            "pb.x.notif.posted" if own_last(b) => self.drop_notifs(|n| n.key == key),
            "pb.x.notif.removed" => self.drop_notifs(|n| n.key == key),
            // Whoever sent the reply (the island or the app), it was answered: it is no longer news.
            "pb.x.notif.reply.result" if b["ok"].as_bool() == Some(true) && !key.is_empty() => self.drop_notifs(|n| n.key == key),
            // What the phone lists on connecting is the truth: what it no longer has is gone from here too.
            "pb.x.notif.snapshot" => {
                let keys: Vec<String> = b["items"].as_array().map(|a| a.iter().map(|i| s(i, "key")).collect()).unwrap_or_default();
                self.drop_notifs(|n| n.peer == peer && !keys.contains(&n.key))
            }
            _ => Vec::new(),
        }
    }

    fn message_one(&mut self, peer: &str, kind: &str, b: &Value) -> Option<Notice> {
        match kind {
            "pb.x.info" => {
                let i = self.info.entry(peer.to_string()).or_default();
                i.phone = b["kind"] == "phone";
                i.battery = b["battery"]["level"].as_i64().map_or(-1, |v| v as i32);
                let was = i.charging;
                i.charging = b["battery"]["charging"].as_bool().unwrap_or(false);
                if i.phone && i.charging && !was {
                    self.charging_started = true;
                }
                Some(Notice::Peers)
            }
            "pb.x.phone.state" => {
                let p = self.phone.entry(peer.to_string()).or_default();
                p.dnd = b["dnd"].as_bool().unwrap_or(false);
                p.torch = b["torch"].as_bool().unwrap_or(false);
                p.finding = b["finding"].as_bool().unwrap_or(false);
                p.ringer = b["ringer"].as_str().unwrap_or("normal").to_string();
                p.media = b["media"].as_i64().unwrap_or(0) as i32;
                p.media_max = b["mediaMax"].as_i64().unwrap_or(15).max(1) as i32;
                None
            }
            "pb.x.call" => {
                if b["active"].as_bool() == Some(true) {
                    let was = self.calls.get(peer).map(|c| c.ringing);
                    let ringing = b["ringing"].as_bool().unwrap_or(false);
                    let name = s(b, "name");
                    let known = self.calls.get(peer).and_then(|c| c.since).or_else(|| self.dropped.remove(peer).filter(|(n, _, at)| *n == name && at.elapsed() < Duration::from_secs(300)).map(|(_, since, _)| since));
                    // The phone says how long it has been (the island may have met the call late); it counts on by
                    // itself, so only a real difference moves it.
                    let told = b["elapsed"].as_i64().filter(|e| *e >= 0).and_then(|e| Instant::now().checked_sub(Duration::from_millis(e as u64)));
                    let since = match (ringing, known, told) {
                        (true, ..) => None,
                        (_, Some(k), Some(t)) if k.max(t).duration_since(k.min(t)) < Duration::from_secs(3) => Some(k),
                        (_, _, Some(t)) => Some(t),
                        (_, k, None) => k.or(Some(Instant::now())),
                    };
                    let c = Call { ringing, can_answer: b["canAnswer"].as_bool().unwrap_or(false), name: s(b, "name"), text: s(b, "text"), muted: b["muted"].as_bool().unwrap_or(false), since };
                    let wake = was != Some(c.ringing);
                    self.calls.insert(peer.to_string(), c);
                    wake.then_some(Notice::Call)
                } else {
                    // The snapshot a phone sends on connecting says "no call": that is not a call ending.
                    self.dropped.remove(peer);
                    self.ended = self.calls.remove(peer);
                    self.ended.is_some().then_some(Notice::Call)
                }
            }
            "pb.x.notif.posted" => {
                let key = s(b, "key");
                if own_last(b) {
                    return None;
                }
                let pkg = s(b, "pkg");
                if !pkg.is_empty() && !self.icons.contains_key(&pkg) {
                    if let Some(img) = b64(&b["icon"]).and_then(|d| decode_image(&d)) {
                        if self.icons.len() >= 64 {
                            self.icons.clear();
                        }
                        self.icons.insert(pkg, img);
                    }
                }
                let n = Notif {
                    key: key.clone(),
                    peer: peer.to_string(),
                    app: s(b, "app"),
                    pkg: s(b, "pkg"),
                    title: s(b, "title"),
                    text: s(b, "text"),
                    at: Instant::now(),
                    replyable: b["replyable"].as_bool().unwrap_or(false),
                    markable: b["markable"].as_bool().unwrap_or(false),
                    avatar: b64(&b["avatar"]).and_then(|d| decode_image(&d)),
                };
                // Some apps re-post unchanged: not news, so the list updates but the island does not pop.
                let same = self.notifs.iter().any(|o| o.key == key && o.title == n.title && o.text == n.text);
                self.notifs.retain(|o| o.key != key);
                self.notifs.push_front(n);
                // The phone's, that is: Windows' own are bounded where they are read.
                let mut phone = 0;
                self.notifs.retain(|o| o.is_win() || { phone += 1; phone <= 12 });
                (!same).then_some(Notice::Notif(key))
            }
            // The phone's answer to a reply sent from the island ("island-…"): the app's own answers say nothing here.
            "pb.x.notif.reply.result" => b["request"].as_str().is_some_and(|r| r.starts_with("island-")).then(|| Notice::Replied(b["ok"].as_bool().unwrap_or(false))),
            "pb.x.clip" => {
                let text = s(b, "text");
                if text.is_empty() {
                    return None;
                }
                let from = self.peers.iter().find(|p| p.id == peer).map(|p| p.name.clone()).unwrap_or_default();
                self.clips.push_front(Clip { text, from });
                self.clips.truncate(CLIPS);
                Some(Notice::Clip)
            }
            "pb.x.media.state" => {
                if b["active"].as_bool() != Some(true) {
                    // Only the peer that owns the media can end it; the cover must not outlive it.
                    if self.media_peer.as_deref().is_none_or(|p| p == peer) {
                        self.phone_media = None;
                        self.media_key.clear();
                        self.media_peer = None;
                    }
                    return None;
                }
                self.media_peer = Some(peer.to_string());
                let key = format!("{}|{}|{}", s(b, "title"), s(b, "artist"), b["art"].as_str().map_or(0, str::len));
                let art = if key == self.media_key { self.phone_media.as_ref().and_then(|m| m.art.clone()) } else { b64(&b["art"]).and_then(|d| decode_image(&d)) };
                self.media_key = key;
                let pkg = s(b, "pkg");
                if !pkg.is_empty() && !self.icons.contains_key(&pkg) {
                    if let Some(img) = b64(&b["icon"]).and_then(|d| decode_image(&d)) {
                        if self.icons.len() >= 64 {
                            self.icons.clear();
                        }
                        self.icons.insert(pkg.clone(), img);
                    }
                }
                self.phone_media = Some(Media {
                    icon: self.icons.get(&pkg).cloned(),
                    title: s(b, "title"),
                    artist: s(b, "artist"),
                    app: s(b, "app"),
                    pkg: pkg.clone(),
                    approved_source: false,
                    site: String::new(),
                    playing: b["playing"].as_bool().unwrap_or(false),
                    position_ms: b["position"].as_i64().unwrap_or(0),
                    duration_ms: b["duration"].as_i64().unwrap_or(0),
                    speed: b["speed"].as_f64().unwrap_or(1.0),
                    at: Some(Instant::now()),
                    art,
                });
                None
            }
            _ => None,
        }
    }

    /// Drops finished transfers and old notifications so the lists never grow without bound.
    pub fn tidy(&mut self, now: Instant) {
        self.batches.tidy(self.now, 600.0);
        self.xfers.retain(|x| x.state == XState::Running || now.duration_since(x.at) < Duration::from_secs(600));
        self.notifs.retain(|n| n.is_win() || now.duration_since(n.at) < Duration::from_secs(3600));
    }

    /// Windows' notifications as they are now. True when something changed.
    pub fn set_win_notifs(&mut self, list: Vec<Notif>) -> bool {
        let id = |n: &Notif| (n.key.clone(), n.title.clone(), n.text.clone());
        if self.notifs.iter().filter(|n| n.is_win()).map(id).eq(list.iter().map(id)) {
            return false;
        }
        self.notifs.retain(|n| !n.is_win());
        self.notifs.extend(list);
        self.notifs.make_contiguous().sort_by_key(|n| std::cmp::Reverse(n.at));
        true
    }

    /// How many notifications arrived since `since`.
    pub fn unread(&self, since: Instant) -> usize {
        self.notifs.iter().filter(|n| n.at > since).count()
    }

    pub fn dismiss_notif(&mut self, key: &str) {
        self.notifs.retain(|n| n.key != key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn peer(id: &str, connected: bool) -> PeerView {
        PeerView { id: id.into(), name: format!("Phone {id}"), addr: String::new(), state: if connected { PeerState::Connected } else { PeerState::Disconnected }, trusted: true, detail: String::new() }
    }

    fn msg(peer: &str, kind: &str, body: Value) -> Event {
        Event::Message { peer_id: peer.into(), kind: kind.into(), body }
    }

    #[test]
    fn the_switch_reaches_other_computers() {
        let mut m = Model::default();
        for id in ["pc1", "pc2"] {
            m.feed(&Event::PeerChanged { peer: peer(id, true) });
            m.feed(&msg(id, "pb.x.info", json!({"kind":"desktop","battery":{"level":-1}})));
        }
        assert_eq!(m.choices().len(), 3, "this computer and the two others");
        assert!(m.target().is_none(), "this computer until another is picked");
        m.cycle_target();
        assert_eq!(m.target_id().as_deref(), Some("pc1"));
        assert!(m.phone_target().is_none());
        m.cycle_target();
        m.cycle_target();
        assert!(m.target().is_none(), "round to this computer");
        m.feed(&Event::PeerChanged { peer: peer("a", true) });
        m.feed(&msg("a", "pb.x.info", json!({"kind":"phone","battery":{"level":50}})));
        assert_eq!(m.target_id().as_deref(), Some("a"), "a phone is the default");
        m.cycle_target();
        assert_eq!(m.target_id().as_deref(), Some("pc1"));
        assert_eq!(m.phone_target_id().as_deref(), Some("a"), "phone controls stay on the phone");
    }

    #[test]
    fn target_is_the_first_connected_phone_until_one_is_chosen() {
        let mut m = Model::default();
        m.feed(&Event::PeerChanged { peer: peer("a", true) });
        m.feed(&Event::PeerChanged { peer: peer("b", true) });
        assert!(m.target().is_none(), "not a phone until it says so");
        m.feed(&msg("a", "pb.x.info", json!({"kind":"phone","battery":{"level":80,"charging":true}})));
        m.feed(&msg("b", "pb.x.info", json!({"kind":"phone","battery":{"level":20}})));
        assert_eq!(m.target_id().as_deref(), Some("a"));
        m.cycle_target();
        assert_eq!(m.target_id().as_deref(), Some("b"));
        m.feed(&Event::PeerChanged { peer: peer("b", false) });
        assert_eq!(m.target_id().as_deref(), Some("a"), "a disconnected phone cannot be the target");
        assert_eq!(m.info["a"].battery, 80);
        assert!(m.info["a"].charging);
    }

    #[test]
    fn calls_wake_the_island_when_they_start_change_or_end() {
        let mut m = Model::default();
        assert_eq!(m.feed(&msg("a", "pb.x.call", json!({"active":true,"ringing":true,"canAnswer":true,"name":"Mamá"}))), vec![Notice::Call]);
        assert!(m.call().unwrap().1.ringing);
        // The same state again is not news.
        assert!(m.feed(&msg("a", "pb.x.call", json!({"active":true,"ringing":true,"name":"Mamá"}))).is_empty());
        assert_eq!(m.feed(&msg("a", "pb.x.call", json!({"active":true,"ringing":false,"name":"Mamá"}))), vec![Notice::Call]);
        assert_eq!(m.feed(&msg("a", "pb.x.call", json!({"active":false}))), vec![Notice::Call]);
        assert!(m.call().is_none());
    }

    #[test]
    fn a_calls_timer_survives_a_lost_connection_and_follows_the_phone() {
        let secs = |m: &Model| m.call().unwrap().1.since.unwrap().elapsed().as_secs();
        let call = |e: i64| msg("a", "pb.x.call", json!({"active":true,"ringing":false,"name":"Ana","elapsed":e}));
        let old = || msg("a", "pb.x.call", json!({"active":true,"ringing":false,"name":"Ana"}));
        // Met late (the service just started): the phone's count.
        let mut m = Model::default();
        m.feed(&Event::PeerChanged { peer: peer("a", true) });
        m.feed(&call(95_000));
        assert_eq!(secs(&m), 95);
        // Lost and back, with a phone that says it and with one that does not.
        let since = m.call().unwrap().1.since;
        m.feed(&Event::PeerChanged { peer: peer("a", false) });
        assert!(m.call().is_none());
        m.feed(&Event::PeerChanged { peer: peer("a", true) });
        m.feed(&old());
        assert_eq!(m.call().unwrap().1.since, since);
        // Small differences do not make it jump.
        m.feed(&call(96_500));
        assert_eq!(m.call().unwrap().1.since, since);
        m.feed(&call(300_000));
        assert_eq!(secs(&m), 300);
        // Ringing has no timer; hanging up forgets it; another call starts at 0.
        m.feed(&msg("a", "pb.x.call", json!({"active":false})));
        m.feed(&msg("a", "pb.x.call", json!({"active":true,"ringing":true,"name":"Ana","elapsed":-1})));
        assert!(m.call().unwrap().1.since.is_none());
        m.feed(&old());
        assert_eq!(secs(&m), 0);
        // Someone else's call after a drop is a new one.
        m.feed(&call(60_000));
        m.feed(&Event::PeerChanged { peer: peer("a", false) });
        m.feed(&msg("a", "pb.x.call", json!({"active":true,"ringing":false,"name":"Luis"})));
        assert_eq!(secs(&m), 0);
    }

    #[test]
    fn a_transfer_goes_from_offer_to_progress_to_done() {
        let mut m = Model::default();
        m.feed(&Event::TransferOffer { id: "t".into(), peer_id: "a".into(), peer_name: "Pixel".into(), name: "foto.jpg".into(), size: 4_000_000 });
        assert_eq!(m.offers.len(), 1);
        m.feed(&Event::TransferStarted { id: "t".into(), peer_id: "a".into(), peer_name: "Pixel".into(), name: "foto.jpg".into(), size: 4_000_000, incoming: true });
        assert!(m.offers.is_empty());
        m.feed(&Event::TransferProgress { id: "t".into(), done: 1_000_000, total: 4_000_000, bytes_per_sec: 2_000_000 });
        assert!((m.xfers[0].fraction() - 0.25).abs() < 1e-6);
        let n = m.feed(&Event::TransferFinished { id: "t".into(), ok: true, code: String::new(), message: String::new(), path: "x".into() });
        assert_eq!(n, vec![Notice::XferDone("t".into(), true)]);
        assert_eq!(m.xfers[0].fraction(), 1.0);
        assert_eq!(m.running().count(), 0);
    }

    #[test]
    fn a_download_of_this_computer_has_no_size_and_takes_the_real_name_at_the_end() {
        let mut m = Model::default();
        m.feed(&Event::TransferStarted { id: "pc:/dl/Unconfirmed 1.crdownload".into(), peer_id: String::new(), peer_name: String::new(), name: "Descarga".into(), size: 0, incoming: true });
        assert!(m.xfers[0].local() && m.xfers[0].no_total());
        m.feed(&Event::TransferFinished { id: "pc:/dl/Unconfirmed 1.crdownload".into(), ok: true, code: String::new(), message: String::new(), path: "/dl/foto.png".into() });
        assert_eq!(m.xfers[0].name, "foto.png");
        assert!(!m.xfers[0].no_total());
    }

    #[test]
    fn a_burst_of_downloads_never_evicts_a_running_phone_transfer() {
        let mut m = Model::default();
        m.feed(&Event::TransferStarted { id: "t".into(), peer_id: "a".into(), peer_name: "Pixel".into(), name: "x".into(), size: 9, incoming: true });
        for i in 0..12 {
            m.feed(&Event::TransferStarted { id: format!("pc:/dl/{i}.part"), peer_id: String::new(), peer_name: String::new(), name: "d".into(), size: 0, incoming: true });
        }
        assert_eq!(m.xfers.len(), 8);
        assert!(m.xfers.iter().any(|x| x.id == "t"));
    }

    #[test]
    fn phone_media_carries_its_app_icon() {
        const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let mut m = Model::default();
        m.feed(&msg("a", "pb.x.media.state", json!({"active":true,"playing":true,"title":"T","pkg":"com.spotify.music","icon":PNG})));
        assert!(m.phone_media.as_ref().unwrap().icon.is_some());
        // Later states of the same app keep it without decoding again.
        m.feed(&msg("a", "pb.x.media.state", json!({"active":true,"playing":false,"title":"T","pkg":"com.spotify.music"})));
        assert!(m.phone_media.as_ref().unwrap().icon.is_some());
        m.feed(&msg("a", "pb.x.media.state", json!({"active":true,"playing":true,"title":"U","pkg":"other"})));
        assert!(m.phone_media.as_ref().unwrap().icon.is_none());
    }

    #[test]
    fn notifications_replace_by_key_and_are_bounded() {
        let mut m = Model::default();
        for i in 0..20 {
            m.feed(&msg("a", "pb.x.notif.posted", json!({"key": format!("k{i}"), "app":"WhatsApp","title":"Ana","text":"hola"})));
        }
        assert_eq!(m.notifs.len(), 12);
        m.feed(&msg("a", "pb.x.notif.posted", json!({"key":"k19","app":"WhatsApp","title":"Ana","text":"otra vez"})));
        assert_eq!(m.notifs.len(), 12);
        assert_eq!(m.notifs[0].text, "otra vez");
        m.feed(&msg("a", "pb.x.notif.removed", json!({"key":"k19"})));
        assert_eq!(m.notifs.len(), 11);
    }

    #[test]
    fn only_real_transitions_of_paired_devices_make_a_link_notice() {
        let link = |n: Vec<Notice>| n.into_iter().filter(|n| matches!(n, Notice::Link(..))).collect::<Vec<_>>();
        let mut m = Model::default();
        m.set_peers(vec![peer("a", true)]);
        // Already connected when the island started, and a refresh of the same state: nothing.
        assert!(link(m.feed(&Event::PeerChanged { peer: peer("a", true) })).is_empty());
        assert_eq!(link(m.feed(&Event::PeerChanged { peer: peer("a", false) })), vec![Notice::Link("a".into(), "Phone a".into(), false)]);
        assert!(link(m.feed(&Event::PeerChanged { peer: peer("a", false) })).is_empty());
        assert_eq!(link(m.feed(&Event::PeerChanged { peer: peer("a", true) })), vec![Notice::Link("a".into(), "Phone a".into(), true)]);
        // A device never seen before that connects.
        assert_eq!(link(m.feed(&Event::PeerChanged { peer: peer("b", true) })).len(), 1);
        // Not paired: not announced. Disappearing while connected is a disconnection.
        let stranger = PeerView { trusted: false, ..peer("c", true) };
        assert!(link(m.feed(&Event::PeerChanged { peer: stranger })).is_empty());
        assert_eq!(link(m.feed(&Event::PeerGone { id: "b".into() })), vec![Notice::Link("b".into(), "Phone b".into(), false)]);
        assert!(link(m.feed(&Event::PeerGone { id: "c".into() })).is_empty());
    }

    #[test]
    fn position_keeps_running_long_after_the_report() {
        let at = Instant::now() - Duration::from_secs(60);
        let md = Media { playing: true, position_ms: 1000, duration_ms: 200_000, speed: 1.0, at: Some(at), ..Default::default() };
        assert!((60_900..62_500).contains(&md.position_now()));
        let paused = Media { playing: false, ..md.clone() };
        assert_eq!(paused.position_now(), 1000);
        let end = Media { position_ms: 199_000, ..md };
        assert_eq!(end.position_now(), 200_000);
    }

    #[test]
    fn phone_media_position_runs_while_it_plays() {
        let mut m = Model::default();
        m.feed(&msg("a", "pb.x.media.state", json!({"active":true,"playing":true,"title":"T","artist":"A","position":1000,"duration":60000,"speed":1.0})));
        let md = m.phone_media.as_ref().unwrap();
        assert!(md.position_now() >= 1000 && md.position_now() < 2000);
        m.feed(&msg("a", "pb.x.media.state", json!({"active":false})));
        assert!(m.phone_media.is_none());
    }

    #[test]
    fn a_peer_that_goes_takes_its_offers_and_media_with_it() {
        let mut m = Model::default();
        m.feed(&Event::PeerChanged { peer: peer("a", true) });
        m.feed(&Event::TransferOffer { id: "t".into(), peer_id: "a".into(), peer_name: "Phone a".into(), name: "x".into(), size: 1 });
        m.feed(&msg("a", "pb.x.media.state", json!({"active":true,"title":"T"})));
        // Another peer cannot end the media of the first one.
        m.feed(&msg("b", "pb.x.media.state", json!({"active":false})));
        assert!(m.phone_media.is_some());
        m.feed(&Event::PeerChanged { peer: peer("a", false) });
        assert!(m.offers.is_empty() && m.phone_media.is_none());
        m.feed(&msg("a", "pb.x.media.state", json!({"active":true,"title":"T"})));
        m.feed(&Event::PeerGone { id: "a".into() });
        assert!(m.phone_media.is_none());
    }

    #[test]
    fn own_replies_and_unchanged_reposts_do_not_pop() {
        let mut m = Model::default();
        let n = |out: bool| json!({"key":"k","app":"Chat","title":"Ana","text":"hola","messages":[{"text":"hola","out":out}]});
        assert!(m.feed(&msg("a", "pb.x.notif.posted", n(false))).iter().any(|x| matches!(x, Notice::Notif(_))));
        assert!(m.feed(&msg("a", "pb.x.notif.posted", n(false))).is_empty());
        let mut r = n(true);
        r["text"] = json!("ok");
        assert!(!m.feed(&msg("a", "pb.x.notif.posted", r)).iter().any(|x| matches!(x, Notice::Notif(_))));
        assert!(m.notifs.is_empty(), "your own message is not a notification: the chat leaves the list");
    }

    #[test]
    fn a_chat_notification_carries_the_senders_photo() {
        const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let mut m = Model::default();
        m.feed(&msg("a", "pb.x.notif.posted", json!({"key":"k","app":"WhatsApp","title":"\u{2068}Ana\u{2069}","text":"hola","avatar":PNG})));
        assert!(m.notifs[0].avatar.is_some());
        assert_eq!(m.notifs[0].title, "Ana");
        m.feed(&msg("a", "pb.x.notif.posted", json!({"key":"j","app":"Gmail","title":"B","text":"c","avatar":""})));
        assert!(m.notifs[0].avatar.is_none());
    }

    #[test]
    fn copies_made_here_join_the_history_once() {
        let mut m = Model::default();
        assert!(m.copied_here("uno".into()));
        assert!(m.copied_here("dos".into()));
        // The same again (also what a phone sent and the app then put on the clipboard) adds nothing.
        assert!(!m.copied_here("dos".into()));
        assert!(!m.copied_here("  \n".into()));
        assert!(!m.copied_here("x".repeat(CLIP_MAX + 1)));
        // An old one copied again moves to the top.
        assert!(m.copied_here("uno".into()));
        assert_eq!(m.clips.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["uno", "dos"]);
        // Picked in the island: the order stays, and only that one time.
        m.echo = Some("dos".into());
        assert!(!m.copied_here("dos".into()));
        assert!(m.copied_here("dos".into()));
        for i in 0..10 {
            m.copied_here(i.to_string());
        }
        assert_eq!(m.clips.len(), CLIPS);
    }

    #[test]
    fn clipboard_history_is_kept_newest_first() {
        let mut m = Model::default();
        m.feed(&Event::PeerChanged { peer: peer("a", true) });
        m.feed(&msg("a", "pb.x.clip", json!({"text":"uno"})));
        m.feed(&msg("a", "pb.x.clip", json!({"text":"dos"})));
        m.feed(&msg("a", "pb.x.clip", json!({"text":""})));
        assert_eq!(m.clips.len(), 2);
        assert_eq!(m.clips[0].text, "dos");
        assert_eq!(m.clips[0].from, "Phone a");
    }

    #[test]
    fn batches_follow_the_transfer_events_and_leave_local_downloads_out() {
        let mut m = Model::default();
        let start = |m: &mut Model, id: &str, peer: &str| m.feed(&Event::TransferStarted { id: id.into(), peer_id: peer.into(), peer_name: "P".into(), name: id.into(), size: 10, incoming: false });
        for i in 0..12 {
            start(&mut m, &format!("f{i}"), "a");
        }
        start(&mut m, "pc:/dl/x.part", "");
        start(&mut m, "other", "b");
        assert_eq!(m.xfers.len(), 8, "the list is cut");
        assert_eq!(m.batches.find("f0").unwrap().n(), 12, "the batch is not");
        assert!(m.batches.find("pc:/dl/x.part").is_none());
        assert_eq!(m.batch_key("f7"), "f0");
        assert_eq!(m.batch_key("other"), "other");
        assert_eq!(m.batch_key("unknown"), "unknown");
        m.feed(&Event::TransferProgress { id: "f1".into(), done: 5, total: 10, bytes_per_sec: 3 });
        assert_eq!(m.batches.find("f0").unwrap().bytes(), (5, 120));
        m.feed(&Event::TransferFinished { id: "f1".into(), ok: false, code: String::new(), message: "x".into(), path: String::new() });
        assert_eq!(m.batches.find("f0").unwrap().failed(), 1);
        // A dropped control connection is not the end of files on their way; the phone being gone is.
        m.feed(&Event::PeerChanged { peer: peer("a", false) });
        assert_eq!(m.batches.find("f0").unwrap().running(), 11);
        m.feed(&Event::PeerGone { id: "a".into() });
        assert_eq!(m.batches.find("f0").unwrap().running(), 0);
        assert_eq!(m.batches.find("other").unwrap().running(), 1);
    }

    fn gone(n: &[Notice]) -> Vec<&str> {
        n.iter().filter_map(|n| if let Notice::NotifGone(k) = n { Some(k.as_str()) } else { None }).collect()
    }

    #[test]
    fn a_notification_remembers_its_phone_and_leaves_with_it() {
        let mut m = Model::default();
        m.feed(&msg("a", "pb.x.notif.posted", json!({"key":"k1","app":"Chat","title":"Ana","text":"hola"})));
        m.feed(&msg("b", "pb.x.notif.posted", json!({"key":"k2","app":"Chat","title":"Bea","text":"hola"})));
        assert_eq!(m.notifs.iter().map(|n| n.peer.as_str()).collect::<Vec<_>>(), vec!["b", "a"]);
        m.feed(&Event::PeerChanged { peer: peer("a", true) });
        let n = m.feed(&Event::PeerChanged { peer: peer("a", false) });
        assert_eq!(gone(&n), vec!["k1"]);
        assert_eq!(m.notifs.len(), 1);
        let n = m.feed(&Event::PeerGone { id: "b".into() });
        assert_eq!(gone(&n), vec!["k2"]);
        assert!(m.notifs.is_empty());
    }

    #[test]
    fn your_own_message_takes_the_chat_out_of_the_list() {
        let mut m = Model::default();
        let n = |out: bool, text: &str| json!({"key":"k","app":"Chat","title":"Ana","text":text,"messages":[{"text":text,"out":out}]});
        m.feed(&msg("a", "pb.x.notif.posted", n(false, "hola")));
        m.feed(&msg("a", "pb.x.notif.posted", n(false, "dos")));
        assert_eq!(m.notifs.len(), 1);
        let out = m.feed(&msg("a", "pb.x.notif.posted", n(true, "ok")));
        assert!(m.notifs.is_empty(), "not a notification: removed, not updated");
        assert_eq!(gone(&out), vec!["k"]);
        assert!(!out.iter().any(|x| matches!(x, Notice::Notif(_))));
        // Nothing to remove: nothing to say.
        assert!(m.feed(&msg("a", "pb.x.notif.posted", n(true, "ok"))).is_empty());
        assert_eq!(m.unread(Instant::now() - Duration::from_secs(5)), 0);
    }

    #[test]
    fn a_successful_reply_removes_its_notification_whoever_sent_it() {
        let mut m = Model::default();
        for k in ["k", "j", "l"] {
            m.feed(&msg("a", "pb.x.notif.posted", json!({"key":k,"app":"Chat","title":"Ana","text":"hola"})));
        }
        let island = m.feed(&msg("a", "pb.x.notif.reply.result", json!({"key":"k","ok":true,"request":"island-5"})));
        assert_eq!(gone(&island), vec!["k"]);
        assert!(island.contains(&Notice::Replied(true)));
        let app = m.feed(&msg("a", "pb.x.notif.reply.result", json!({"key":"j","ok":true,"request":"17:1"})));
        assert_eq!(gone(&app), vec!["j"]);
        assert!(!app.iter().any(|x| matches!(x, Notice::Replied(_))), "the app's answers say nothing on the island");
        // A failure keeps the notification; only an island's own failure is announced.
        let bad = m.feed(&msg("a", "pb.x.notif.reply.result", json!({"key":"l","ok":false,"request":"island-6"})));
        assert_eq!(bad, vec![Notice::Replied(false)]);
        assert!(m.feed(&msg("a", "pb.x.notif.reply.result", json!({"key":"l","ok":false,"request":"17:2"}))).is_empty());
        assert_eq!(m.notifs.len(), 1);
        assert_eq!(m.unread(Instant::now() - Duration::from_secs(5)), 1);
    }

    #[test]
    fn a_snapshot_drops_what_its_phone_no_longer_has_and_nothing_else() {
        let mut m = Model::default();
        for (p, k) in [("a", "k1"), ("a", "k2"), ("b", "k3")] {
            m.feed(&msg(p, "pb.x.notif.posted", json!({"key":k,"app":"Chat","title":"T","text":"x"})));
        }
        let n = m.feed(&msg("a", "pb.x.notif.snapshot", json!({"items":[{"key":"k2","app":"Chat"},{"key":"new","app":"Chat"}]})));
        assert_eq!(gone(&n), vec!["k1"]);
        assert!(!n.iter().any(|x| matches!(x, Notice::Notif(_))), "a snapshot opens nothing");
        let keys: Vec<&str> = m.notifs.iter().map(|n| n.key.as_str()).collect();
        assert!(keys.contains(&"k2") && keys.contains(&"k3") && !keys.contains(&"new"), "other phones are left alone");
        let n = m.feed(&msg("a", "pb.x.notif.snapshot", json!({})));
        assert_eq!(gone(&n), vec!["k2"]);
        let n = m.feed(&msg("a", "pb.x.notif.removed", json!({"key":"k3"})));
        assert_eq!(gone(&n), vec!["k3"]);
        assert!(m.notifs.is_empty());
    }

    #[test]
    fn the_clipboard_history_survives_the_phone_going() {
        let mut m = Model::default();
        m.feed(&Event::PeerChanged { peer: peer("a", true) });
        m.feed(&msg("a", "pb.x.clip", json!({"text":"uno"})));
        m.feed(&Event::PeerChanged { peer: peer("a", false) });
        assert_eq!(m.clips.len(), 1);
        m.feed(&Event::PeerGone { id: "a".into() });
        assert_eq!(m.clips.len(), 1);
        m.tidy(Instant::now() + Duration::from_secs(7200));
        assert_eq!(m.clips.len(), 1, "no timeout either");
    }
}

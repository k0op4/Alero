//! The engine: everything a front end needs, with no UI inside (Protocol.md §3–§7).
//!
//! Connections, all TLS 1.3 with mutual pinning (see `tls`). The first frame the initiator sends is
//! `pb.hello {kind}` and decides what the connection is for:
//!   - `pair`    both sides show the same 6-digit code derived from the TLS exporter; trust is stored only if
//!               both users accept (defeats a man in the middle: two TLS sessions have different exporters).
//!   - `control` one per trusted pair, kept alive with ping/pong; the side with the lower deviceId dials.
//!   - `data`    one per file transfer, sender dials (see `transfer`).
//! Unknown devices can only reach `pair`. Identity always comes from the certificate, never from a hello
//! or a discovery announcement.
//!
//! Threads, not async: simple to reason about and to expose over FFI. shortcut: one thread per connection,
//! fine for a handful of devices; revisit if the engine ever serves many peers.

use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rustls::pki_types::ServerName;
use rustls::{ClientConnection, ServerConfig, ServerConnection, StreamOwned};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::frame::{read_frame, read_frame_max, write_frame, write_frame_max, MAX_APP_BODY};
use crate::identity::Identity;
use crate::store::{HistoryEntry, PeerRecord, Store};
use crate::tls::{client_config, peer_device_id, server_config, Verifier};
use crate::transfer::{receive_file_ex, safe_rel, send_file_ex, TransferError, DEFAULT_BLOCK};

pub const PROTOCOL: u64 = 1;
pub const DEFAULT_PORT: u16 = 41420;
/// Incoming connections that have not proven who they are yet: per source address, and four times that in total.
const MAX_HANDSHAKES: usize = 16;
/// An incoming connection must prove who it is (trusted hello, or pairing nonces exchanged) within this time.
const PRE_AUTH: Duration = Duration::from_secs(15);
/// Devices listed at once; unpaired ones leave after 25 s of silence.
const MAX_PEERS: usize = 128;
const PING_EVERY: Duration = Duration::from_secs(10);
const PAIR_TIMEOUT: Duration = Duration::from_secs(120);
/// Pairing handshakes accepted per minute: from one address, and from all of them together.
const PAIR_TRIES_PER_IP: u32 = 6;
const PAIR_TRIES_ALL: u32 = 20;
const OFFER_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_SEND_ATTEMPTS: u32 = 6;
/// A peer silent for this long is not dialed any more (it is off or away); hearing it again resumes at once.
const STALE_PEER: Duration = Duration::from_secs(90);
const MSG_IDLE: Duration = Duration::from_secs(60);
/// A control connection that hears nothing for this long is dropped. Wi-Fi sleeps and roams for tens of seconds;
/// TCP rides those out, so the app should not give up first (pings go every PING_EVERY).
const CONTROL_IDLE: Duration = Duration::from_secs(60);
/// A computer keeps dialing a paired phone's last known address (every 30 s at most) even when it has not been
/// heard for a while: Windows blocks unsolicited UDP on "Public" networks, so hearing it again may never happen.
/// Phones stop instead (battery; they cannot reach a computer that is off).
const KEEP_DIALING: bool = !cfg!(target_os = "android");
/// Phones announce rarely once settled (see discovery_loop).
const QUIET_DISCOVERY: bool = cfg!(target_os = "android");
/// PeerView.detail of a paired device the user disconnected on purpose (not a network loss).
pub const PAUSED: &str = "paused";
/// PeerView.detail when the other device was disconnected on purpose by its user.
pub const PAUSED_REMOTE: &str = "paused_remote";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PeerState {
    Disconnected,
    Connecting,
    Connected,
    /// The other device no longer trusts us (it revoked us). We stop dialing until the user acts.
    Rejected,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PeerView {
    pub id: String,
    pub name: String,
    pub addr: String,
    pub state: PeerState,
    pub trusted: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Event {
    PeerChanged { peer: PeerView },
    PeerGone { id: String },
    PairRequest { peer_id: String, name: String, code: String, incoming: bool },
    PairFinished { peer_id: String, name: String, ok: bool, code: String, message: String },
    /// An incoming transfer waits for `respond_transfer` (only when auto-accept is off).
    TransferOffer { id: String, peer_id: String, peer_name: String, name: String, size: u64 },
    TransferStarted { id: String, peer_id: String, peer_name: String, name: String, size: u64, incoming: bool },
    TransferProgress { id: String, done: u64, total: u64, bytes_per_sec: u64 },
    TransferNote { id: String, message: String },
    TransferFinished { id: String, ok: bool, code: String, message: String, path: String },
    Log { message: String },
    /// An app message (`pb.x.*`) from a paired device: device info, clipboard, notifications, media…
    /// The core only carries it; each app gives it meaning (Protocol.md §6).
    Message { peer_id: String, kind: String, body: Value },
}

pub trait EventSink: Send + Sync {
    fn on_event(&self, e: Event);
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub data_dir: PathBuf,
    pub download_dir: PathBuf,
    pub name: String,
    /// TCP port to listen on; 0 picks a free one (tests).
    pub port: u16,
    /// UDP port for LAN discovery; 0 disables discovery.
    pub discovery_port: u16,
    pub auto_accept: bool,
}

// ---------------------------------------------------------------------------------------------------------
// TLS stream wrapper

enum Tls {
    C(StreamOwned<ClientConnection, TcpStream>),
    S(StreamOwned<ServerConnection, TcpStream>),
}

impl Read for Tls {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Tls::C(s) => s.read(b),
            Tls::S(s) => s.read(b),
        }
    }
}

impl Write for Tls {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        match self {
            Tls::C(s) => s.write(b),
            Tls::S(s) => s.write(b),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Tls::C(s) => s.flush(),
            Tls::S(s) => s.flush(),
        }
    }
}

impl Tls {
    fn tcp(&self) -> &TcpStream {
        match self {
            Tls::C(s) => &s.sock,
            Tls::S(s) => &s.sock,
        }
    }

    fn peer_id(&self) -> Result<String, String> {
        match self {
            Tls::C(s) => peer_device_id(s.conn.peer_certificates()),
            Tls::S(s) => peer_device_id(s.conn.peer_certificates()),
        }
    }

    fn exporter(&self) -> Result<[u8; 32], String> {
        let r = match self {
            Tls::C(s) => s.conn.export_keying_material([0u8; 32], b"pb pairing sas", None),
            Tls::S(s) => s.conn.export_keying_material([0u8; 32], b"pb pairing sas", None),
        };
        r.map_err(|e| e.to_string())
    }

    fn timeouts(&self, d: Duration) {
        let _ = self.tcp().set_read_timeout(Some(d));
        let _ = self.tcp().set_write_timeout(Some(d));
    }
}

/// 6-digit code both users compare. Binds the TLS session (exporter), both identities and one fresh nonce
/// from each side (see [`pair_nonces`]).
pub fn sas_code(exporter: &[u8; 32], id_a: &str, id_b: &str, dialer_nonce: &[u8; 32], listener_nonce: &[u8; 32]) -> String {
    let (lo, hi) = if id_a <= id_b { (id_a, id_b) } else { (id_b, id_a) };
    let mut h = Sha256::new();
    h.update(b"pb-sas-v2");
    h.update(exporter);
    h.update(lo.as_bytes());
    h.update(hi.as_bytes());
    h.update(dialer_nonce);
    h.update(listener_nonce);
    let d = h.finalize();
    format!("{:06}", u32::from_be_bytes([d[0], d[1], d[2], d[3]]) % 1_000_000)
}

/// The nonces that go into the pairing code, as (dialer's, listener's). The dialer first commits to its own
/// (sends its hash), the listener answers with its nonce, and only then the dialer reveals.
///
/// The exporter alone is not enough: whoever answers a TLS handshake picks the last inputs of that secret, so
/// a device sitting between two others could retry its answer until both sessions gave the same six digits.
/// With the nonces, neither side can choose its own after learning the other's, and a wrong guess shows.
fn pair_nonces(tls: &mut Tls, incoming: bool) -> Result<([u8; 32], [u8; 32]), String> {
    fn hex32(v: &Value, ty: &str, key: &str) -> Result<[u8; 32], String> {
        let s = if v["type"] == ty { v["body"][key].as_str().unwrap_or("") } else { "" };
        let mut out = [0u8; 32];
        if s.len() != 64 || !s.is_ascii() {
            return Err("OUTDATED".into());
        }
        for (i, b) in out.iter_mut().enumerate() {
            *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| "OUTDATED".to_string())?;
        }
        Ok(out)
    }
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    // A device that never answers this step runs a version from before it.
    let read = |tls: &mut Tls| read_frame(tls).map_err(|_| "OUTDATED".to_string());
    let write = |tls: &mut Tls, v: Value| write_frame(tls, &v).map_err(|e| e.code().to_string());
    let mut mine = [0u8; 32];
    rustls::crypto::ring::default_provider().secure_random.fill(&mut mine).map_err(|_| "no secure randomness".to_string())?;
    if incoming {
        let commit = hex32(&read(tls)?, "pb.pair.commit", "hash")?;
        write(tls, json!({"type":"pb.pair.nonce","body":{"nonce":hex(&mine)}}))?;
        let theirs = hex32(&read(tls)?, "pb.pair.reveal", "nonce")?;
        if Sha256::digest(theirs).as_slice() != commit {
            return Err("pairing nonce does not match its commitment".into());
        }
        Ok((theirs, mine))
    } else {
        write(tls, json!({"type":"pb.pair.commit","body":{"hash":hex(&Sha256::digest(mine))}}))?;
        let theirs = hex32(&read(tls)?, "pb.pair.nonce", "nonce")?;
        write(tls, json!({"type":"pb.pair.reveal","body":{"nonce":hex(&mine)}}))?;
        Ok((mine, theirs))
    }
}

// ---------------------------------------------------------------------------------------------------------
// State

struct Peer {
    name: String,
    addr: Option<SocketAddr>,
    state: PeerState,
    detail: String,
    seen: Instant,
    next_try: Instant,
    backoff: Duration,
    wait_since: Option<Instant>,
    busy: bool,
    /// Last time we answered its announcement (see discovery_loop).
    replied: Option<Instant>,
    /// The user tapped "Conectar" here: the next control dials ask the other side to resume too, so one tap on
    /// either device reconnects a pair that was disconnected from the other one. Cleared once connected.
    resume: bool,
}

struct ConnHandle {
    initiator_id: String,
    sock: TcpStream,
    gen: u64,
}

struct Xfer {
    id: String,
    peer_id: String,
    peer_name: String,
    name: String,
    size: u64,
    incoming: bool,
    /// Source path of an outgoing transfer, for history/retry.
    src: String,
    cancel: Arc<AtomicBool>,
    sock: Mutex<Option<TcpStream>>,
}

/// Where an outgoing transfer reads from (see `Engine::transfer_source`).
fn source_path(x: &Xfer) -> Option<PathBuf> {
    (!x.incoming && !x.src.is_empty() && !x.src.starts_with("fd:")).then(|| PathBuf::from(&x.src))
}

struct Meter {
    t: Instant,
    b: Option<u64>,
    rate: f64,
}

impl Meter {
    fn new() -> Self {
        Self { t: Instant::now(), b: None, rate: 0.0 }
    }
}

struct Inner {
    id: Identity,
    store: Store,
    download_dir: PathBuf,
    name: RwLock<String>,
    auto_accept: AtomicBool,
    port: u16,
    discovery_port: u16,
    trusted: Arc<RwLock<HashSet<String>>>,
    server_cfg: Arc<ServerConfig>,
    peers: Mutex<HashMap<String, Peer>>,
    pair_wait: Mutex<HashMap<String, Sender<bool>>>,
    /// Pairing attempts per source address (None = all of them) in the current minute.
    pair_tries: Mutex<HashMap<Option<IpAddr>, (Instant, u32)>>,
    conns: Mutex<HashMap<String, ConnHandle>>,
    xfers: Mutex<HashMap<String, Arc<Xfer>>>,
    cancelled: Mutex<HashSet<String>>,
    offers: Mutex<HashMap<String, Sender<bool>>>,
    sink: Arc<dyn EventSink>,
    stop: AtomicBool,
    seq: AtomicU64,
    /// Unauthenticated incoming connections per source address (see [`Unproven`]).
    unproven: Mutex<HashMap<IpAddr, usize>>,
    disco_status: Mutex<String>,
    /// One ordered queue (and one kept-open connection) per peer for app messages.
    msg_queues: Mutex<HashMap<String, Sender<Value>>>,
    /// Paired devices the user disconnected: no control, message or file connection either way.
    paused: RwLock<HashSet<String>>,
}

/// An incoming connection that has not proven who it is yet. It holds an admission slot (see [`admit`]) and a
/// watchdog cuts its socket at PRE_AUTH; `release` frees both once it is a trusted device or a real pairing.
struct Unproven {
    inner: Arc<Inner>,
    ip: IpAddr,
    /// Dropping it stops the watchdog.
    watchdog: Option<Sender<()>>,
}

impl Unproven {
    fn release(&mut self) {
        if self.watchdog.take().is_some() {
            unadmit(&mut lk(&self.inner.unproven), self.ip);
        }
    }
}

impl Drop for Unproven {
    fn drop(&mut self) {
        self.release();
    }
}

fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Names come from the network: bound them and drop control characters before any UI sees them.
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(64).collect::<String>().trim().to_string()
}

/// App messages live in their own namespace so they can never be mistaken for protocol frames.
fn app_kind(k: &str) -> bool {
    k.len() <= 64 && k.starts_with("pb.x.") && k[5..].chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn random_id() -> String {
    let mut b = [0u8; 12];
    let _ = rustls::crypto::ring::default_provider().secure_random.fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Primary LAN IPv4 address (no packet is sent).
fn primary_ip() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_unspecified() => Some(v4),
        _ => None,
    }
}

fn err_code(e: &TransferError) -> (&'static str, String) {
    match e {
        TransferError::Io(m) => ("NETWORK", m.clone()),
        TransferError::Protocol(m) => ("PROTOCOL", m.clone()),
        TransferError::Integrity => ("INTEGRITY", "checksum mismatch".into()),
        TransferError::InvalidName => ("INVALID_NAME", "file name not allowed".into()),
        TransferError::Aborted => ("ABORTED", "aborted".into()),
        TransferError::Cancelled => ("CANCELLED", "cancelled".into()),
        TransferError::Rejected(r) => ("REJECTED", r.clone()),
    }
}

impl Inner {
    fn emit(&self, e: Event) {
        self.sink.on_event(e);
    }

    fn log(&self, m: impl Into<String>) {
        self.emit(Event::Log { message: m.into() });
    }

    fn my_name(&self) -> String {
        self.name.read().map(|n| n.clone()).unwrap_or_default()
    }

    fn is_trusted(&self, id: &str) -> bool {
        self.trusted.read().map_or(false, |t| t.contains(id))
    }

    fn is_paused(&self, id: &str) -> bool {
        self.paused.read().map_or(false, |t| t.contains(id))
    }

    /// Remembers the choice on disk, so a restart does not reconnect a device the user disconnected.
    fn set_paused(&self, id: &str, on: bool) -> Result<(), String> {
        if let Ok(mut p) = self.paused.write() {
            if on {
                p.insert(id.to_string());
            } else {
                p.remove(id);
            }
        }
        self.store.update_peers(|list| match list.iter_mut().find(|r| r.id == id) {
            Some(r) if r.paused != on => {
                r.paused = on;
                true
            }
            _ => false,
        })
    }

    fn hello(&self, kind: &str) -> Value {
        json!({"type":"pb.hello","body":{"name":self.my_name(),"port":self.port,"protocol":PROTOCOL,"kind":kind}})
    }

    /// A control hello that also asks the other side to drop its "Desconectar" (the user tapped "Conectar" here).
    fn hello_resume(&self) -> Value {
        let mut h = self.hello("control");
        h["body"]["resume"] = json!(true);
        h
    }

    // --- peers -------------------------------------------------------------------------------------------

    fn view(&self, id: &str) -> PeerView {
        let trusted = self.is_trusted(id);
        let known = self.store.peers().into_iter().find(|p| p.id == id).map(|p| p.name);
        let peers = lk(&self.peers);
        match peers.get(id) {
            Some(p) => PeerView {
                id: id.into(),
                name: if p.name.is_empty() { known.unwrap_or_default() } else { p.name.clone() },
                addr: p.addr.map(|a| a.to_string()).unwrap_or_default(),
                state: p.state.clone(),
                trusted,
                detail: p.detail.clone(),
            },
            None => PeerView {
                id: id.into(),
                name: known.unwrap_or_default(),
                addr: String::new(),
                state: PeerState::Disconnected,
                trusted,
                detail: String::new(),
            },
        }
    }

    fn changed(&self, id: &str) {
        self.emit(Event::PeerChanged { peer: self.view(id) });
    }

    fn with_peer<R>(&self, id: &str, f: impl FnOnce(&mut Peer) -> R) -> R {
        let mut peers = lk(&self.peers);
        let p = peers.entry(id.to_string()).or_insert_with(|| Peer {
            name: String::new(),
            addr: None,
            state: PeerState::Disconnected,
            detail: String::new(),
            seen: Instant::now(),
            next_try: Instant::now(),
            backoff: Duration::from_secs(1),
            wait_since: None,
            busy: false,
            replied: None,
            resume: false,
        });
        f(p)
    }

    /// Records what we just heard about a peer. True when it is new, changed, or had been silent for a while.
    /// `authenticated`: it came over a connection pinned to the peer's certificate. An announcement is not: it may
    /// still point a paired device's dials elsewhere (needed after an IP change), but not rename it or save the address.
    fn note_peer(&self, id: &str, name: &str, addr: Option<SocketAddr>, authenticated: bool) -> bool {
        if id == self.id.device_id {
            return false;
        }
        let paired = self.is_trusted(id);
        let name = if authenticated || !paired { clean(name) } else { String::new() };
        let mut moved = None;
        let changed = self.with_peer(id, |p| {
            let c = (!name.is_empty() && p.name != name) || (addr.is_some() && p.addr != addr) || p.seen.elapsed() > Duration::from_secs(25);
            if !name.is_empty() {
                p.name = name.clone();
            }
            if addr.is_some() && p.addr != addr {
                p.addr = addr;
                p.next_try = Instant::now();
                moved = addr;
            }
            if p.seen.elapsed() > Duration::from_secs(25) {
                // Back after a silence (Wi-Fi rejoined, computer restarted): redial now, not after the old backoff.
                p.next_try = Instant::now();
                p.backoff = Duration::from_secs(1);
            }
            p.seen = Instant::now();
            c
        });
        if let Some(a) = moved.filter(|_| authenticated) {
            self.remember_addr(id, a);
        }
        if changed {
            self.changed(id);
        }
        changed
    }

    /// Keeps the last address of a paired device on disk. A USB tunnel (loopback) is not an address worth keeping.
    fn remember_addr(&self, id: &str, addr: SocketAddr) {
        if addr.ip().is_loopback() || !self.is_trusted(id) {
            return;
        }
        let text = addr.to_string();
        // Trust is checked again inside the update: a revoke that landed meanwhile wins.
        let r = self.store.update_peers(|list| match list.iter_mut().find(|r| r.id == id) {
            Some(r) if self.is_trusted(id) && r.addr.as_deref() != Some(text.as_str()) => {
                r.addr = Some(text);
                true
            }
            _ => false,
        });
        if let Err(e) = r {
            self.log(format!("could not save peers: {e}"));
        }
    }

    fn set_state(&self, id: &str, state: PeerState, detail: &str) {
        let diff = self.with_peer(id, |p| {
            let d = p.state != state || p.detail != detail;
            p.state = state;
            p.detail = detail.into();
            d
        });
        if diff {
            self.changed(id);
        }
    }

    fn add_trust(&self, id: &str, name: &str) {
        if let Ok(mut t) = self.trusted.write() {
            t.insert(id.to_string());
        }
        let addr = self.with_peer(id, |p| p.addr).filter(|a| !a.ip().is_loopback()).map(|a| a.to_string());
        if let Ok(mut p) = self.paused.write() {
            p.remove(id); // pairing again is an explicit choice to connect
        }
        let saved = self.store.update_peers(|list| {
            list.retain(|p| p.id != id);
            list.push(PeerRecord { id: id.into(), name: clean(name), addr, paused: false });
            true
        });
        if let Err(e) = saved {
            self.log(format!("could not save peers: {e}"));
        }
        self.with_peer(id, |p| {
            p.next_try = Instant::now();
            p.backoff = Duration::from_secs(1);
            p.state = PeerState::Disconnected;
            p.detail.clear();
        });
        self.changed(id);
    }

    // --- TLS plumbing ------------------------------------------------------------------------------------

    fn accept_tls(&self, tcp: TcpStream) -> Result<Tls, String> {
        let _ = tcp.set_nodelay(true);
        let mut tcp = tcp;
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
        let mut conn = ServerConnection::new(self.server_cfg.clone()).map_err(|e| e.to_string())?;
        while conn.is_handshaking() {
            conn.complete_io(&mut tcp).map_err(|e| format!("handshake: {e}"))?;
        }
        Ok(Tls::S(StreamOwned::new(conn, tcp)))
    }

    /// `expected = Some(id)` pins the peer; `None` accepts any certificate (pairing only).
    fn dial(&self, addr: SocketAddr, expected: Option<&str>) -> Result<Tls, String> {
        let mut tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| e.to_string())?;
        let _ = tcp.set_nodelay(true);
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
        let verifier = match expected {
            Some(id) => Verifier::new([id.to_string()], false),
            None => Verifier::new([], true),
        };
        let cfg = client_config(&self.id, verifier).map_err(|e| e.to_string())?;
        let mut conn = ClientConnection::new(cfg, ServerName::try_from("phonebridge").unwrap()).map_err(|e| e.to_string())?;
        while conn.is_handshaking() {
            conn.complete_io(&mut tcp).map_err(|e| format!("handshake: {e}"))?;
        }
        let tls = Tls::C(StreamOwned::new(conn, tcp));
        if let Some(id) = expected {
            if tls.peer_id()? != id {
                return Err("peer identity changed".into());
            }
        }
        Ok(tls)
    }

    /// Initiator side of the hello exchange. Returns the peer's cleaned name.
    fn hello_out(&self, tls: &mut Tls, kind: &str) -> Result<String, String> {
        write_frame(tls, &self.hello(kind)).map_err(|e| e.code().to_string())?;
        let r = read_frame(tls).map_err(|e| e.code().to_string())?;
        match r["type"].as_str() {
            Some("pb.hello") => Ok(clean(r["body"]["name"].as_str().unwrap_or(""))),
            Some("pb.error") => Err(r["body"]["code"].as_str().unwrap_or("ERROR").to_string()),
            _ => Err("PROTOCOL".into()),
        }
    }

    // --- incoming connections ----------------------------------------------------------------------------

    fn handle_incoming(self: &Arc<Self>, tcp: TcpStream, slot: &mut Unproven) -> Result<(), String> {
        let ip = tcp.peer_addr().map_err(|e| e.to_string())?.ip();
        let mut tls = self.accept_tls(tcp)?;
        let peer_id = tls.peer_id()?;
        let hello = read_frame(&mut tls).map_err(|e| e.code().to_string())?;
        if hello["type"] != "pb.hello" {
            return Err("first frame is not hello".into());
        }
        let b = &hello["body"];
        let (name, port, kind) = (clean(b["name"].as_str().unwrap_or("")), b["port"].as_u64().unwrap_or(0), b["kind"].as_str().unwrap_or("").to_string());
        if b["protocol"].as_u64() != Some(PROTOCOL) {
            let _ = write_frame(&mut tls, &json!({"type":"pb.error","body":{"code":"VERSION","protocol":PROTOCOL}}));
            return Err(format!("peer speaks protocol {}", b["protocol"]));
        }
        let ok = match kind.as_str() {
            "pair" => true,
            "control" | "data" | "msg" => self.is_trusted(&peer_id),
            _ => false,
        };
        if !ok {
            let _ = write_frame(&mut tls, &json!({"type":"pb.error","body":{"code":"NOT_TRUSTED"}}));
            return Ok(());
        }
        if kind == "pair" && !self.pair_attempt_allowed(ip) {
            // A code is 6 digits: without a limit, a host could abort handshakes until one matches.
            let _ = write_frame(&mut tls, &json!({"type":"pb.error","body":{"code":"BUSY"}}));
            return Ok(());
        }
        if kind != "pair" && self.is_paused(&peer_id) {
            // "Conectar" on the other device is as good as "Conectar" here: the pairing stands (this is a trusted
            // device, checked above), so the user does not have to tap it on both sides.
            if kind == "control" && b["resume"] == true {
                self.set_paused(&peer_id, false)?;
                self.with_peer(&peer_id, |p| p.detail.clear());
                self.log(format!("{peer_id} asked to reconnect: resuming"));
            } else {
                let _ = write_frame(&mut tls, &json!({"type":"pb.error","body":{"code":"PAUSED"}}));
                return Ok(());
            }
        }
        if kind != "pair" {
            slot.release(); // a trusted device: its connection may last, and must not hold a stranger's slot
        }
        write_frame(&mut tls, &self.hello(&kind)).map_err(|e| e.code().to_string())?;
        let addr = (port > 0 && port < 65536).then(|| SocketAddr::new(ip, port as u16));
        self.note_peer(&peer_id, &name, addr, true);
        match kind.as_str() {
            "pair" => self.run_pair(tls, &peer_id, &name, true, Some(slot)),
            "control" => self.run_control(tls, peer_id, false),
            "msg" => self.run_msg_in(tls, &peer_id),
            _ => self.run_data_in(tls, &peer_id),
        }
    }

    /// At most PAIR_TRIES_PER_IP pairing handshakes a minute from one address and PAIR_TRIES_ALL in total.
    fn pair_attempt_allowed(&self, ip: IpAddr) -> bool {
        allow_pair_try(&mut lk(&self.pair_tries), ip, Instant::now())
    }

    // --- app messages ------------------------------------------------------------------------------------
    // One msg connection per peer stays open and carries messages in order, each answered with pb.ack
    // (a handshake per message made remote-control input laggy and unordered). The sender closes it after a
    // minute without traffic; the receiver also gives up on a silent connection.

    fn run_msg_in(&self, mut tls: Tls, peer_id: &str) -> Result<(), String> {
        tls.timeouts(MSG_IDLE + Duration::from_secs(30));
        loop {
            // A closed or silent connection simply ends the loop.
            let Ok(m) = read_frame_max(&mut tls, MAX_APP_BODY) else { return Ok(()) };
            let kind = m["type"].as_str().unwrap_or("");
            if !app_kind(kind) {
                let _ = write_frame(&mut tls, &json!({"type":"pb.error","body":{"code":"PROTOCOL"}}));
                return Err(format!("not an app message: {kind}"));
            }
            // Revoked or disconnected by the user: the connection opened before stops carrying anything.
            if !self.is_trusted(peer_id) || self.is_paused(peer_id) {
                let _ = write_frame(&mut tls, &json!({"type":"pb.error","body":{"code":"PAUSED"}}));
                return Ok(());
            }
            if kind == "pb.x.history.remove" {
                // Handled here so it works while the app's UI is closed; the UI still gets the message to refresh.
                let ids: Vec<String> = m["body"]["ids"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
                let _ = self.store.remove_history_of(peer_id, &ids);
            }
            self.emit(Event::Message { peer_id: peer_id.into(), kind: kind.into(), body: m["body"].clone() });
            write_frame(&mut tls, &json!({"type":"pb.ack","body":{}})).map_err(|e| e.code().to_string())?;
        }
    }

    /// Sends one message over the kept-open connection, opening it first if needed.
    fn msg_once(&self, conn: &mut Option<Tls>, peer_id: &str, m: &Value) -> Result<(), String> {
        // Messages queued before a revoke or a pause stay in the queue: they must not go out after it.
        if !self.is_trusted(peer_id) {
            return Err("NOT_TRUSTED".into());
        }
        if self.is_paused(peer_id) {
            return Err("PAUSED".into());
        }
        if conn.is_none() {
            let addr = self.with_peer(peer_id, |p| p.addr).ok_or("that device has not been seen on the network")?;
            let mut tls = self.dial(addr, Some(peer_id))?;
            tls.timeouts(Duration::from_secs(10));
            self.hello_out(&mut tls, "msg")?;
            *conn = Some(tls);
        }
        let tls = conn.as_mut().expect("just opened");
        write_frame_max(tls, m, MAX_APP_BODY).map_err(|e| e.code().to_string())?;
        let r = read_frame(tls).map_err(|e| e.code().to_string())?;
        if r["type"] == "pb.ack" { Ok(()) } else { Err(r["body"]["code"].as_str().unwrap_or("PROTOCOL").to_string()) }
    }

    fn msg_worker(self: Arc<Self>, id: String, rx: Receiver<Value>) {
        let mut conn: Option<Tls> = None;
        while !self.stop.load(Ordering::Relaxed) {
            let m = match rx.recv_timeout(MSG_IDLE) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => {
                    // Idle: close. Under the lock, so a message queued just now is not lost.
                    let mut q = lk(&self.msg_queues);
                    match rx.try_recv() {
                        Ok(m) => m,
                        Err(_) => {
                            q.remove(&id);
                            return;
                        }
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            };
            for attempt in 0..2 {
                match self.msg_once(&mut conn, &id, &m) {
                    Ok(()) => break,
                    Err(e) => {
                        conn = None; // a stale connection (peer restarted) is replaced once
                        if attempt == 1 || !self.is_trusted(&id) {
                            self.log(format!("{} to {id} failed: {e}", m["type"].as_str().unwrap_or("message")));
                        }
                    }
                }
            }
        }
    }
    // --- pairing -----------------------------------------------------------------------------------------

    fn run_pair(self: &Arc<Self>, mut tls: Tls, peer_id: &str, name: &str, incoming: bool, slot: Option<&mut Unproven>) -> Result<(), String> {
        // Still on the short handshake timeouts and the PRE_AUTH watchdog: a stranger cannot hold this step open.
        let (dialer, listener) = pair_nonces(&mut tls, incoming)?;
        // A real pairing from here on; the wait for the user is bounded by the pair_wait cap and the rate limit.
        if let Some(s) = slot {
            s.release();
        }
        tls.timeouts(PAIR_TIMEOUT + Duration::from_secs(10));
        let code = sas_code(&tls.exporter()?, &self.id.device_id, peer_id, &dialer, &listener);
        let (tx, rx) = channel();
        {
            let mut w = lk(&self.pair_wait);
            if w.len() >= 3 && !w.contains_key(peer_id) {
                return Err("too many pending pairings".into());
            }
            w.insert(peer_id.to_string(), tx);
        }
        // Pairing again with a device this side still trusts (the other one tapped "Olvidar" and paired again):
        // its certificate is the one we already checked once, so this side accepts by itself and only the device
        // that forgot asks. One confirmation, on one device, instead of one on each.
        let local = if self.is_trusted(peer_id) {
            true
        } else {
            self.emit(Event::PairRequest { peer_id: peer_id.into(), name: name.into(), code, incoming });
            rx.recv_timeout(PAIR_TIMEOUT).unwrap_or(false)
        };
        lk(&self.pair_wait).remove(peer_id);
        write_frame(&mut tls, &json!({"type":"pb.pair.response","body":{"accept":local}})).map_err(|e| e.code().to_string())?;
        let remote = read_frame(&mut tls).ok().map_or(false, |r| r["type"] == "pb.pair.response" && r["body"]["accept"] == true);
        let (ok, code, message) = match (local, remote) {
            (true, true) => (true, "", "paired"),
            (false, _) => (false, "DECLINED", "you declined or did not answer in time"),
            (true, false) => (false, "DECLINED_BY_PEER", "the other device declined or did not answer in time"),
        };
        if ok {
            self.add_trust(peer_id, name);
        }
        self.emit(Event::PairFinished { peer_id: peer_id.into(), name: name.into(), ok, code: code.into(), message: message.into() });
        Ok(())
    }

    // --- control connection ------------------------------------------------------------------------------

    fn run_control(self: &Arc<Self>, tls: Tls, peer_id: String, initiator: bool) -> Result<(), String> {
        let initiator_id = if initiator { self.id.device_id.clone() } else { peer_id.clone() };
        let gen = self.seq.fetch_add(1, Ordering::Relaxed);
        let sock = tls.tcp().try_clone().map_err(|e| e.to_string())?;
        {
            // One control connection per peer. On a simultaneous open the one dialed by the lower id wins,
            // and the same dialer replaces its own stale connection (peer restarted).
            let mut conns = lk(&self.conns);
            if let Some(old) = conns.get(&peer_id) {
                if old.initiator_id == initiator_id || initiator_id < old.initiator_id {
                    let _ = old.sock.shutdown(std::net::Shutdown::Both);
                } else {
                    let _ = tls.tcp().shutdown(std::net::Shutdown::Both);
                    return Ok(());
                }
            }
            conns.insert(peer_id.clone(), ConnHandle { initiator_id, sock, gen });
        }
        self.with_peer(&peer_id, |p| {
            p.backoff = Duration::from_secs(1);
            p.wait_since = None;
        });
        self.set_state(&peer_id, PeerState::Connected, "");
        tls.timeouts(CONTROL_IDLE);
        let r = if initiator { self.control_dialer(tls, &peer_id, gen) } else { self.control_listener(tls, &peer_id) };
        let mine = {
            let mut conns = lk(&self.conns);
            if conns.get(&peer_id).map_or(false, |c| c.gen == gen) {
                conns.remove(&peer_id);
                true
            } else {
                false
            }
        };
        if mine {
            // Dropped just now: keep redialing for a while (a Wi-Fi blip), then give up until it is heard again.
            self.with_peer(&peer_id, |p| p.seen = Instant::now());
            // An old control socket can finish *after* the user taps
            // Disconnect. Do not overwrite the explicit paused state with
            // "connection lost": the user must still see Conectar and the
            // peer must remain paused until they request reconnection.
            let detail = if self.is_paused(&peer_id) {
                PAUSED
            } else if self.is_trusted(&peer_id) {
                "connection lost"
            } else {
                ""
            };
            self.set_state(&peer_id, PeerState::Disconnected, detail);
        }
        r
    }

    fn still_current(&self, peer_id: &str, gen: u64) -> bool {
        !self.stop.load(Ordering::Relaxed) && self.is_trusted(peer_id) && lk(&self.conns).get(peer_id).map_or(false, |c| c.gen == gen)
    }

    fn control_dialer(&self, mut tls: Tls, peer_id: &str, gen: u64) -> Result<(), String> {
        loop {
            let until = Instant::now() + PING_EVERY;
            while Instant::now() < until {
                if !self.still_current(peer_id, gen) {
                    let _ = write_frame(&mut tls, &json!({"type":"pb.bye","body":{}}));
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(250));
            }
            write_frame(&mut tls, &json!({"type":"pb.ping","body":{}})).map_err(|e| e.code().to_string())?;
            let r = read_frame(&mut tls).map_err(|e| e.code().to_string())?;
            if r["type"] != "pb.pong" {
                return Err("expected pong".into());
            }
        }
    }

    fn control_listener(&self, mut tls: Tls, peer_id: &str) -> Result<(), String> {
        loop {
            let m = read_frame(&mut tls).map_err(|e| e.code().to_string())?;
            if !self.is_trusted(peer_id) {
                return Ok(());
            }
            match m["type"].as_str() {
                Some("pb.ping") => write_frame(&mut tls, &json!({"type":"pb.pong","body":{}})).map_err(|e| e.code().to_string())?,
                Some("pb.bye") => return Ok(()),
                _ => {}
            }
        }
    }

    // --- connector: keeps control connections to trusted peers alive -------------------------------------

    fn connector_loop(self: Arc<Self>) {
        while !self.stop.load(Ordering::Relaxed) {
            let ids: Vec<String> = self.trusted.read().map(|t| t.iter().cloned().collect()).unwrap_or_default();
            for id in ids {
                let go = self.with_peer(&id, |p| {
                    if p.busy || p.state == PeerState::Connected || p.state == PeerState::Rejected || self.is_paused(&id) {
                        return None;
                    }
                    let addr = p.addr?;
                    let stale = p.seen.elapsed() > STALE_PEER;
                    if stale && !KEEP_DIALING {
                        return None; // off or away: wait to hear it instead of dialing a dead address forever
                    }
                    let now = Instant::now();
                    let since = *p.wait_since.get_or_insert(now);
                    // The lower id dials at once; the other waits a moment so we do not dial each other.
                    let grace = if self.id.device_id < id { Duration::ZERO } else { Duration::from_secs(6) };
                    if now < p.next_try || now.duration_since(since) < grace {
                        return None;
                    }
                    p.busy = true;
                    Some((addr, stale, p.resume))
                });
                if let Some((addr, quiet, resume)) = go {
                    if !quiet {
                        self.set_state(&id, PeerState::Connecting, "");
                    }
                    let me = self.clone();
                    thread::spawn(move || me.dial_control(id, addr, quiet, resume));
                }
            }
            thread::sleep(Duration::from_millis(1000));
        }
    }

    /// `quiet`: a blind retry of a device not heard for a while; its failure is not news for the UI.
    fn dial_control(self: Arc<Self>, id: String, addr: SocketAddr, quiet: bool, resume: bool) {
        let r = (|| {
            let mut tls = self.dial(addr, Some(&id))?;
            let name = if resume {
                write_frame(&mut tls, &self.hello_resume()).map_err(|e| e.code().to_string())?;
                let r = read_frame(&mut tls).map_err(|e| e.code().to_string())?;
                match r["type"].as_str() {
                    Some("pb.hello") => {}
                    Some("pb.error") => return Err(r["body"]["code"].as_str().unwrap_or("ERROR").to_string()),
                    _ => return Err("PROTOCOL".into()),
                }
                self.with_peer(&id, |p| p.resume = false);
                clean(r["body"]["name"].as_str().unwrap_or(""))
            } else {
                self.hello_out(&mut tls, "control")?
            };
            // The pinned dial answered: this address and name are the device's own, not an announcement's claim.
            self.note_peer(&id, &name, None, true);
            self.remember_addr(&id, addr);
            self.run_control(tls, id.clone(), true)
        })();
        let mut state = (PeerState::Disconnected, String::new());
        let ok = r.is_ok();
        if let Err(e) = &r {
            if e == "NOT_TRUSTED" {
                state = (PeerState::Rejected, "the other device no longer trusts this one".into());
            } else if e == "PAUSED" {
                state.1 = PAUSED_REMOTE.into();
            } else if !self.stop.load(Ordering::Relaxed) {
                state.1 = format!("cannot reach {addr}: {e}");
            }
        }
        self.with_peer(&id, |p| {
            p.busy = false;
            p.wait_since = None;
            p.backoff = if ok {
                Duration::from_secs(1)
            } else if state.1 == PAUSED_REMOTE {
                Duration::from_secs(10) // cheap refusal; picks up "Conectar" on the other side within seconds
            } else {
                (p.backoff * 2).min(Duration::from_secs(30))
            };
            p.next_try = Instant::now() + p.backoff;
        });
        if !(quiet && !ok && state.1 != PAUSED_REMOTE) && self.view(&id).state != PeerState::Connected && !self.is_paused(&id) {
            self.set_state(&id, state.0, &state.1);
        }
    }

    // --- transfers ---------------------------------------------------------------------------------------

    fn emit_progress(&self, m: &mut Meter, id: &str, done: u64, total: u64) {
        let now = Instant::now();
        match m.b {
            None => {
                m.b = Some(done);
                m.t = now;
                self.emit(Event::TransferProgress { id: id.into(), done, total, bytes_per_sec: 0 });
            }
            Some(b) => {
                let dt = now.duration_since(m.t).as_secs_f64();
                if dt >= 0.25 || done == total {
                    let inst = done.saturating_sub(b) as f64 / dt.max(1e-3);
                    m.rate = if m.rate == 0.0 { inst } else { 0.7 * m.rate + 0.3 * inst };
                    m.t = now;
                    m.b = Some(done);
                    self.emit(Event::TransferProgress { id: id.into(), done, total, bytes_per_sec: m.rate as u64 });
                }
            }
        }
    }

    fn finish(&self, x: &Xfer, r: Result<String, (&str, String)>) {
        {
            // Only its own record: a newer transfer with the same id (the sender retried) stays listed.
            let mut xs = lk(&self.xfers);
            if xs.get(&x.id).is_some_and(|c| std::ptr::eq(Arc::as_ptr(c), x)) {
                xs.remove(&x.id);
            }
        }
        let (ok, code, message, path) = match r {
            Ok(path) => (true, String::new(), String::new(), path),
            Err((c, m)) => (false, c.to_string(), m, String::new()),
        };
        let status = if ok { "done" } else if code == "CANCELLED" { "cancelled" } else { "failed" };
        let keep = if ok && x.incoming { path.clone() } else if x.src.starts_with("fd:") { String::new() } else { x.src.clone() };
        let _ = self.store.push_history(HistoryEntry {
            id: x.id.clone(),
            peer_id: x.peer_id.clone(),
            peer_name: x.peer_name.clone(),
            name: x.name.clone(),
            size: x.size,
            incoming: x.incoming,
            status: status.into(),
            code: code.clone(),
            message: message.clone(),
            time: now_secs(),
            path: keep,
        });
        self.emit(Event::TransferFinished { id: x.id.clone(), ok, code, message, path });
    }

    fn run_data_in(self: &Arc<Self>, tls: Tls, peer_id: &str) -> Result<(), String> {
        let mut tls = tls;
        tls.timeouts(Duration::from_secs(30));
        let peer_name = self.view(peer_id).name;
        let cancel = Arc::new(AtomicBool::new(false));
        let cell: Mutex<Option<Arc<Xfer>>> = Mutex::new(None);
        let sock = tls.tcp().try_clone().ok();
        // Trust and pause were checked at hello; the offer can come much later (or wait for the user), after a revoke.
        let allowed = || self.is_trusted(peer_id) && !self.is_paused(peer_id);
        let mut decide = |id: &str, name: &str, size: u64| -> Result<(), String> {
            let id = if id.is_empty() || id.len() > 64 { random_id() } else { id.to_string() };
            if !allowed() {
                return Err("not trusted".into());
            }
            if lk(&self.cancelled).contains(&id) {
                return Err("cancelled".into());
            }
            let x = Arc::new(Xfer {
                id: id.clone(),
                peer_id: peer_id.into(),
                peer_name: peer_name.clone(),
                name: name.into(),
                size,
                incoming: true,
                src: String::new(),
                cancel: cancel.clone(),
                sock: Mutex::new(sock.as_ref().and_then(|s| s.try_clone().ok())),
            });
            if !self.auto_accept.load(Ordering::Relaxed) {
                let (tx, rx) = channel();
                {
                    // The id is the sender's choice: one offer must not take over another's answer.
                    let mut o = lk(&self.offers);
                    if o.contains_key(&id) {
                        return Err("busy".into());
                    }
                    o.insert(id.clone(), tx);
                }
                self.emit(Event::TransferOffer { id: id.clone(), peer_id: peer_id.into(), peer_name: peer_name.clone(), name: name.into(), size });
                let yes = rx.recv_timeout(OFFER_TIMEOUT).unwrap_or(false);
                lk(&self.offers).remove(&id);
                if !yes {
                    return Err("declined".into());
                }
            }
            {
                // Checked under the lock revoke/disconnect take to cancel the peer's transfers (after dropping trust):
                // either they see this transfer, or this sees the revoke.
                let mut xs = lk(&self.xfers);
                if !allowed() {
                    return Err("not trusted".into());
                }
                if let Some(old) = xs.get(&id) {
                    if !old.incoming || old.peer_id != peer_id {
                        return Err("busy".into()); // another device's transfer (or one of ours) has this id
                    }
                    old.cancel.store(true, Ordering::Relaxed); // stale record of a dropped connection
                }
                xs.insert(id.clone(), x.clone());
            }
            self.emit(Event::TransferStarted { id, peer_id: peer_id.into(), peer_name: peer_name.clone(), name: name.into(), size, incoming: true });
            *lk(&cell) = Some(x);
            Ok(())
        };
        let mut meter = Meter::new();
        let mut progress = |done: u64, total: u64| {
            if let Some(x) = lk(&cell).as_ref() {
                self.emit_progress(&mut meter, &x.id, done, total);
            }
        };
        // Each device writes its own `.part`, so another paired device cannot reach a partial it did not send.
        let r = receive_file_ex(&mut tls, &self.download_dir, peer_id.get(..16).unwrap_or(peer_id), &mut decide, &cancel, &mut progress);
        let x = lk(&cell).take();
        match (r, x) {
            (Ok((_, path)), Some(x)) => self.finish(&x, Ok(path.to_string_lossy().into_owned())),
            (Err(TransferError::Rejected(_)), None) => {}
            (Err(e), Some(x)) => {
                let (c, m) = err_code(&e);
                self.finish(&x, Err((c, m)));
            }
            (Err(e), None) => return Err(format!("{e:?}")),
            (Ok(_), None) => {}
        }
        Ok(())
    }

    fn run_send(self: Arc<Self>, x: Arc<Xfer>, path: PathBuf) {
        let mut attempt = 0u32;
        let mut meter = Meter::new();
        let result = loop {
            // Also stops redialing a device forgotten or disconnected meanwhile (revoke/disconnect cancel it too).
            if x.cancel.load(Ordering::Relaxed) || !self.is_trusted(&x.peer_id) || self.is_paused(&x.peer_id) {
                break Err(("CANCELLED", "cancelled".to_string()));
            }
            let outcome: Result<(), TransferError> = (|| {
                let addr = self.with_peer(&x.peer_id, |p| p.addr).ok_or_else(|| TransferError::Io("peer address unknown".into()))?;
                let mut tls = self.dial(addr, Some(&x.peer_id)).map_err(TransferError::Io)?;
                self.hello_out(&mut tls, "data").map_err(|e| if e == "NOT_TRUSTED" { TransferError::Rejected("the other device does not trust this one".into()) } else { TransferError::Io(e) })?;
                tls.timeouts(Duration::from_secs(30));
                *lk(&x.sock) = tls.tcp().try_clone().ok();
                // The receiver may wait for a person to accept; the first progress call means it did.
                let tcp = tls.tcp().try_clone().ok();
                if let Some(t) = &tcp {
                    let _ = t.set_read_timeout(Some(OFFER_TIMEOUT + Duration::from_secs(10)));
                }
                let mut accepted = false;
                let mut progress = |d: u64, t: u64| {
                    if !std::mem::replace(&mut accepted, true) {
                        if let Some(c) = &tcp {
                            let _ = c.set_read_timeout(Some(Duration::from_secs(30)));
                        }
                    }
                    self.emit_progress(&mut meter, &x.id, d, t)
                };
                send_file_ex(&mut tls, &path, &x.name, &x.id, DEFAULT_BLOCK, None, &x.cancel, &mut progress).map(|_| ())
            })();
            match outcome {
                Ok(()) => break Ok(String::new()),
                Err(e @ (TransferError::Cancelled | TransferError::Rejected(_) | TransferError::InvalidName | TransferError::Protocol(_))) => {
                    let (c, m) = err_code(&e);
                    break Err((c, m));
                }
                Err(e) => {
                    attempt += 1;
                    let (c, m) = err_code(&e);
                    if attempt >= MAX_SEND_ATTEMPTS || self.stop.load(Ordering::Relaxed) {
                        break Err((c, m));
                    }
                    let wait = Duration::from_secs((1u64 << attempt).min(30));
                    self.emit(Event::TransferNote { id: x.id.clone(), message: format!("{m}; retrying in {}s ({attempt}/{MAX_SEND_ATTEMPTS})", wait.as_secs()) });
                    let until = Instant::now() + wait;
                    while Instant::now() < until && !x.cancel.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(200));
                    }
                    meter = Meter::new();
                }
            }
        };
        self.finish(&x, result);
    }

    // --- discovery ---------------------------------------------------------------------------------------

    /// UDP broadcast announcements. They only say "something is at ip:port"; identity is checked by the
    /// certificate when we connect. shortcut: assumes a /24 subnet for the directed broadcast; add
    /// interface enumeration (or mDNS) if it misses networks.
    fn discovery_loop(self: Arc<Self>) {
        let sock = match UdpSocket::bind(("0.0.0.0", self.discovery_port)) {
            Ok(s) => s,
            Err(e) => {
                *lk(&self.disco_status) = format!("discovery disabled: cannot bind UDP {}: {e}", self.discovery_port);
                return;
            }
        };
        let _ = sock.set_broadcast(true);
        let _ = sock.set_read_timeout(Some(Duration::from_secs(1)));
        *lk(&self.disco_status) = format!("discovery on UDP {}", self.discovery_port);
        let started = Instant::now();
        let mut next = Instant::now();
        let mut buf = [0u8; 1024];
        let announce = |to: SocketAddr| {
            let msg = json!({"type":"pb.announce","body":{"id":self.id.device_id,"name":self.my_name(),"port":self.port,"protocol":PROTOCOL}});
            let _ = sock.send_to(msg.to_string().as_bytes(), to);
        };
        while !self.stop.load(Ordering::Relaxed) {
            if Instant::now() >= next {
                // A phone only shouts for its first minutes; after that it listens and answers whoever appears
                // (battery, and no endless "searching" when the computer is off). Desktops keep the fast cadence.
                let quiet = QUIET_DISCOVERY && started.elapsed() > Duration::from_secs(120);
                next = Instant::now() + Duration::from_secs(if quiet { 30 } else { 4 });
                announce(SocketAddr::from((Ipv4Addr::BROADCAST, self.discovery_port)));
                if let Some(ip) = primary_ip() {
                    let o = ip.octets();
                    announce(SocketAddr::from((Ipv4Addr::new(o[0], o[1], o[2], 255), self.discovery_port)));
                }
            }
            if let Ok((n, from)) = sock.recv_from(&mut buf) {
                let Ok(v) = serde_json::from_slice::<Value>(&buf[..n]) else { continue };
                let b = &v["body"];
                if v["type"] != "pb.announce" || b["protocol"].as_u64() != Some(PROTOCOL) {
                    continue;
                }
                let (Some(id), Some(port)) = (b["id"].as_str(), b["port"].as_u64()) else { continue };
                if id.len() != 64 || port == 0 || port > 65535 {
                    continue;
                }
                // Someone new (or back after a silence): answer at once so they find us without waiting our slow cadence.
                // A paired device we are not connected to is answered every time (at most every 5 s): Windows lets a
                // unicast reply to its broadcast in for 3 s even on a "Public" network, and nothing else gets in.
                // Announcements are not authenticated. Anyone can send one with any id: they must not fill the
                // table, nor move a device we are connected to (its real address) somewhere else.
                let (known, connected, total) = {
                    let peers = lk(&self.peers);
                    (peers.contains_key(id), peers.get(id).is_some_and(|p| p.state == PeerState::Connected), peers.len())
                };
                if !known && !self.is_trusted(id) && total >= MAX_PEERS {
                    continue;
                }
                let addr = (!connected).then(|| SocketAddr::new(from.ip(), port as u16));
                let new = self.note_peer(id, b["name"].as_str().unwrap_or(""), addr, false);
                let again = self.is_trusted(id)
                    && self.with_peer(id, |p| {
                        let due = p.state != PeerState::Connected && p.replied.map_or(true, |t| t.elapsed() > Duration::from_secs(5));
                        if due {
                            p.replied = Some(Instant::now());
                        }
                        due
                    });
                if new || again {
                    announce(SocketAddr::new(from.ip(), self.discovery_port));
                }
            }
        }
    }

    fn sweep_loop(self: Arc<Self>) {
        while !self.stop.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_secs(5));
            let gone: Vec<String> = {
                let mut peers = lk(&self.peers);
                let dead: Vec<String> = peers
                    .iter()
                    .filter(|(id, p)| !self.is_trusted(id) && p.state != PeerState::Connected && p.seen.elapsed() > Duration::from_secs(25))
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in &dead {
                    peers.remove(id);
                }
                dead
            };
            for id in gone {
                self.emit(Event::PeerGone { id });
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Public API

pub struct Engine {
    inner: Arc<Inner>,
}

impl Engine {
    pub fn start(cfg: Config, sink: Arc<dyn EventSink>) -> Result<Engine, String> {
        let store = Store::open(&cfg.data_dir)?;
        let id = store.identity(&cfg.name)?;
        let trusted = Arc::new(RwLock::new(store.peers().into_iter().map(|p| p.id).collect::<HashSet<_>>()));
        let store_paused = store.peers().into_iter().filter(|p| p.paused).map(|p| p.id).collect::<HashSet<_>>();
        let server_cfg = server_config(&id, Verifier::shared(trusted.clone(), true)).map_err(|e| e.to_string())?;
        let listener = TcpListener::bind(("0.0.0.0", cfg.port)).map_err(|e| format!("cannot listen on TCP {}: {e}", cfg.port))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        std::fs::create_dir_all(&cfg.download_dir).map_err(|e| e.to_string())?;
        let inner = Arc::new(Inner {
            id,
            store,
            download_dir: cfg.download_dir,
            name: RwLock::new(clean(&cfg.name)),
            auto_accept: AtomicBool::new(cfg.auto_accept),
            port,
            discovery_port: cfg.discovery_port,
            trusted,
            server_cfg,
            peers: Mutex::new(HashMap::new()),
            pair_wait: Mutex::new(HashMap::new()),
            pair_tries: Mutex::new(HashMap::new()),
            conns: Mutex::new(HashMap::new()),
            xfers: Mutex::new(HashMap::new()),
            cancelled: Mutex::new(HashSet::new()),
            offers: Mutex::new(HashMap::new()),
            sink,
            stop: AtomicBool::new(false),
            seq: AtomicU64::new(1),
            unproven: Mutex::new(HashMap::new()),
            disco_status: Mutex::new(if cfg.discovery_port == 0 { "discovery off".into() } else { "starting".into() }),
            msg_queues: Mutex::new(HashMap::new()),
            paused: RwLock::new(store_paused),
        });
        let me = inner.clone();
        thread::spawn(move || {
            let mut listener = listener;
            loop {
                let c = next_conn(&listener, port);
                if me.stop.load(Ordering::Relaxed) {
                    break;
                }
                let tcp = match c {
                    Ok(t) => t,
                    Err(e) => {
                        // The socket is gone (iOS closes a suspended app's): bind again, or nobody can dial in.
                        me.log(format!("listener lost ({e}); binding TCP {port} again"));
                        match rebind(listener, port, &me.stop) {
                            Some(l) => {
                                listener = l;
                                continue;
                            }
                            None => break,
                        }
                    }
                };
                let (Ok(ip), Ok(cut)) = (tcp.peer_addr().map(|a| a.ip()), tcp.try_clone()) else { continue };
                if !admit(&mut lk(&me.unproven), ip) {
                    continue; // shortcut: per-address cap; many addresses together can still fill the total
                }
                // Per-read timeouts do not end a handshake fed one byte at a time: this cuts it at PRE_AUTH.
                let (tx, rx) = channel::<()>();
                thread::spawn(move || {
                    if matches!(rx.recv_timeout(PRE_AUTH), Err(RecvTimeoutError::Timeout)) {
                        let _ = cut.shutdown(std::net::Shutdown::Both);
                    }
                });
                let mut slot = Unproven { inner: me.clone(), ip, watchdog: Some(tx) };
                let me2 = me.clone();
                thread::spawn(move || {
                    if let Err(e) = me2.handle_incoming(tcp, &mut slot) {
                        me2.log(format!("incoming connection: {e}"));
                    }
                });
            }
        });
        // Paired devices come back with the address they had: dial it before anything is heard on the network.
        for r in inner.store.peers() {
            if let Some(a) = r.addr.as_deref().and_then(|a| a.parse::<SocketAddr>().ok()) {
                inner.with_peer(&r.id, |p| {
                    p.name = r.name.clone();
                    p.addr = Some(a);
                });
            }
            if r.paused {
                inner.with_peer(&r.id, |p| p.detail = PAUSED.into());
            }
        }
        let me = inner.clone();
        thread::spawn(move || me.connector_loop());
        let me = inner.clone();
        thread::spawn(move || me.sweep_loop());
        if cfg.discovery_port != 0 {
            let me = inner.clone();
            thread::spawn(move || me.discovery_loop());
        }
        Ok(Engine { inner })
    }

    pub fn device_id(&self) -> String {
        self.inner.id.device_id.clone()
    }

    pub fn port(&self) -> u16 {
        self.inner.port
    }

    pub fn name(&self) -> String {
        self.inner.my_name()
    }

    pub fn set_name(&self, name: &str) {
        if let Ok(mut n) = self.inner.name.write() {
            *n = clean(name);
        }
    }

    pub fn set_auto_accept(&self, on: bool) {
        self.inner.auto_accept.store(on, Ordering::Relaxed);
    }

    /// Trusted devices plus everything discovered recently.
    pub fn peers(&self) -> Vec<PeerView> {
        let mut ids: HashSet<String> = lk(&self.inner.peers).keys().cloned().collect();
        ids.extend(self.inner.store.peers().into_iter().map(|p| p.id));
        let mut v: Vec<PeerView> = ids.iter().map(|i| self.inner.view(i)).collect();
        v.sort_by(|a, b| b.trusted.cmp(&a.trusted).then(a.name.cmp(&b.name)));
        v
    }

    /// Start pairing with a device by id (its address must be known) or directly by `ip[:port]`.
    pub fn pair_with_peer(&self, peer_id: &str) -> Result<(), String> {
        let addr = self.inner.with_peer(peer_id, |p| p.addr).ok_or("address of that device is unknown")?;
        // The device picked from the list is the one paired: its identity is pinned, so a forged announce
        // cannot slip another device in.
        self.pair_addr_parsed(addr, Some(peer_id.to_string()));
        Ok(())
    }

    pub fn pair_with_addr(&self, addr: &str) -> Result<(), String> {
        let with_port = if addr.contains(':') && !addr.ends_with(']') { addr.to_string() } else { format!("{addr}:{DEFAULT_PORT}") };
        let a = with_port.to_socket_addrs().map_err(|e| format!("bad address: {e}"))?.next().ok_or("bad address")?;
        self.pair_addr_parsed(a, None);
        Ok(())
    }

    fn pair_addr_parsed(&self, addr: SocketAddr, expected: Option<String>) {
        let me = self.inner.clone();
        thread::spawn(move || {
            let r = (|| {
                let mut tls = me.dial(addr, expected.as_deref())?;
                let peer_id = tls.peer_id()?;
                if me.is_trusted(&peer_id) {
                    // We still trust it, but it may have unpaired us: ask on this route before calling it paired.
                    let answer = if me.is_paused(&peer_id) { Err(String::new()) } else { me.hello_out(&mut tls, "control") };
                    match answer {
                        Ok(_) => {
                            // Already paired: this address is one more route to it (USB cable, VPN).
                            me.note_peer(&peer_id, "", Some(addr), true);
                            return me.run_control(tls, peer_id, true);
                        }
                        Err(e) if e == "NOT_TRUSTED" => {
                            // Stale trust on our side only: pair again on a fresh connection.
                            me.set_state(&peer_id, PeerState::Disconnected, "");
                            tls = me.dial(addr, Some(&peer_id))?;
                        }
                        Err(_) => {
                            me.note_peer(&peer_id, "", Some(addr), true);
                            me.with_peer(&peer_id, |p| p.wait_since = Instant::now().checked_sub(Duration::from_secs(6)));
                            return Ok(());
                        }
                    }
                }
                let name = me.hello_out(&mut tls, "pair")?;
                me.note_peer(&peer_id, &name, Some(addr), true);
                me.run_pair(tls, &peer_id, &name, false, None)
            })();
            if let Err(e) = r {
                me.emit(Event::PairFinished { peer_id: String::new(), name: String::new(), ok: false, code: "CONNECT".into(), message: e });
            }
        });
    }

    /// Answer a `PairRequest`.
    pub fn respond_pair(&self, peer_id: &str, accept: bool) {
        if let Some(tx) = lk(&self.inner.pair_wait).get(peer_id) {
            let _ = tx.send(accept);
        }
    }

    /// Forget a device: its next handshake is refused and any open connection is closed.
    pub fn revoke(&self, peer_id: &str) -> Result<(), String> {
        if let Ok(mut t) = self.inner.trusted.write() {
            t.remove(peer_id);
        }
        if let Ok(mut p) = self.inner.paused.write() {
            p.remove(peer_id);
        }
        // Before saving: a peers.json that cannot be written must not leave its transfers running.
        self.cut(peer_id);
        self.inner.store.update_peers(|list| {
            let before = list.len();
            list.retain(|p| p.id != peer_id);
            list.len() != before
        })?;
        self.inner.set_state(peer_id, PeerState::Disconnected, "");
        self.inner.changed(peer_id);
        Ok(())
    }

    /// "Desconectar": closes the connection, cancels its transfers and stops reconnecting either way, keeping
    /// the pairing. Survives restarts until [`Engine::connect`]. The detail tells the UI it was the user's choice.
    pub fn disconnect(&self, peer_id: &str) -> Result<(), String> {
        if !self.inner.is_trusted(peer_id) {
            return Err("that device is not paired".into());
        }
        self.inner.set_paused(peer_id, true)?;
        self.inner.with_peer(peer_id, |p| p.resume = false);
        self.cut(peer_id);
        self.inner.set_state(peer_id, PeerState::Disconnected, PAUSED);
        Ok(())
    }

    /// Closes the control and message connections of a peer and cancels its transfers. Callers drop trust or set
    /// the pause first, so a transfer starting meanwhile is refused (see `run_data_in`).
    fn cut(&self, peer_id: &str) {
        lk(&self.inner.msg_queues).remove(peer_id); // its worker ends and closes the message connection
        if let Some(c) = lk(&self.inner.conns).remove(peer_id) {
            let _ = c.sock.shutdown(std::net::Shutdown::Both);
        }
        let active: Vec<String> = lk(&self.inner.xfers).values().filter(|x| x.peer_id == peer_id).map(|x| x.id.clone()).collect();
        for id in active {
            self.cancel_transfer(&id);
        }
    }

    /// "Conectar": a paired device the user disconnected (or that went away) is dialed again now.
    pub fn connect(&self, peer_id: &str) -> Result<(), String> {
        if !self.inner.is_trusted(peer_id) {
            return Err("that device is not paired".into());
        }
        self.inner.set_paused(peer_id, false)?;
        self.inner.with_peer(peer_id, |p| {
            p.next_try = Instant::now();
            p.backoff = Duration::from_secs(1);
            p.wait_since = None;
            p.resume = true; // the other device may have disconnected: one tap here reconnects both
            p.seen = Instant::now(); // dial even a device not heard for a while: the user asked
            if p.state == PeerState::Rejected {
                p.state = PeerState::Disconnected;
            }
        });
        let state = self.inner.view(peer_id).state;
        self.inner.set_state(peer_id, state, "");
        Ok(())
    }

    /// Queue a file for a trusted peer. `display_name` overrides the name the receiver sees.
    pub fn send_file(&self, peer_id: &str, path: &Path, display_name: Option<&str>) -> Result<String, String> {
        if !self.inner.is_trusted(peer_id) {
            return Err("that device is not paired".into());
        }
        if self.inner.is_paused(peer_id) {
            return Err("that device is disconnected: connect it first".into());
        }
        let name = match display_name {
            Some(n) => n.to_string(),
            None => path.file_name().and_then(|n| n.to_str()).ok_or("file has no usable name")?.to_string(),
        };
        safe_rel(&name).map_err(|_| "file name not allowed".to_string())?;
        let size = crate::transfer::open_source(path).and_then(|f| f.metadata()).map_err(|e| format!("cannot read file: {e}"))?.len();
        let id = random_id();
        let x = Arc::new(Xfer {
            id: id.clone(),
            peer_id: peer_id.into(),
            peer_name: self.inner.view(peer_id).name,
            name: name.clone(),
            size,
            incoming: false,
            src: path.to_string_lossy().into_owned(),
            cancel: Arc::new(AtomicBool::new(false)),
            sock: Mutex::new(None),
        });
        lk(&self.inner.xfers).insert(id.clone(), x.clone());
        self.inner.emit(Event::TransferStarted { id: id.clone(), peer_id: peer_id.into(), peer_name: x.peer_name.clone(), name, size, incoming: false });
        let me = self.inner.clone();
        let p = path.to_path_buf();
        thread::spawn(move || me.run_send(x, p));
        Ok(id)
    }

    /// Sends an app message (`kind` must start with `pb.x.`) to a paired, reachable device. Returns at once;
    /// delivery runs in the background and a failure is reported as a `Log` event.
    pub fn send_message(&self, peer_id: &str, kind: &str, body: Value) -> Result<(), String> {
        if !app_kind(kind) {
            return Err("message kind must start with pb.x.".into());
        }
        if !self.inner.is_trusted(peer_id) {
            return Err("that device is not paired".into());
        }
        if self.inner.is_paused(peer_id) {
            return Err("that device is disconnected: connect it first".into());
        }
        self.inner.with_peer(peer_id, |p| p.addr).ok_or("that device has not been seen on the network")?;
        let m = json!({"type": kind, "body": body});
        if m.to_string().len() > MAX_APP_BODY {
            return Err("message too large".into());
        }
        let mut q = lk(&self.inner.msg_queues);
        if let Some(tx) = q.get(peer_id) {
            if tx.send(m.clone()).is_ok() {
                return Ok(());
            }
        }
        let (tx, rx) = channel();
        let _ = tx.send(m);
        q.insert(peer_id.to_string(), tx);
        let (me, id) = (self.inner.clone(), peer_id.to_string());
        thread::spawn(move || me.msg_worker(id, rx));
        Ok(())
    }

    pub fn respond_transfer(&self, id: &str, accept: bool) {
        if let Some(tx) = lk(&self.inner.offers).get(id) {
            let _ = tx.send(accept);
        }
    }

    /// Cancel an active transfer. Cancelling a receive deletes its `.part`; cancelling a send tells the receiver.
    pub fn cancel_transfer(&self, id: &str) {
        self.respond_transfer(id, false);
        let Some(x) = lk(&self.inner.xfers).get(id).cloned() else { return };
        x.cancel.store(true, Ordering::Relaxed);
        if x.incoming {
            lk(&self.inner.cancelled).insert(id.to_string());
        }
        // A sender notices the flag at the next block and says goodbye; the socket is cut only if it is stuck.
        let delay = if x.incoming { Duration::ZERO } else { Duration::from_secs(5) };
        thread::spawn(move || {
            thread::sleep(delay);
            if let Some(s) = lk(&x.sock).as_ref() {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
        });
    }

    /// The file a running outgoing transfer reads from, for a preview. None for a received file or a source without a
    /// path (`fd:`), and once the transfer is over.
    pub fn transfer_source(&self, id: &str) -> Option<PathBuf> {
        if let Some(x) = lk(&self.inner.xfers).get(id) {
            return source_path(x);
        }
        // A small file can be over before anyone asks: the history keeps where it was sent from.
        self.inner.store.history().into_iter().find(|h| h.id == id && !h.incoming && !h.path.is_empty()).map(|h| PathBuf::from(h.path))
    }

    pub fn history(&self) -> Vec<HistoryEntry> {
        self.inner.store.history()
    }

    pub fn remove_history(&self, id: &str) -> Result<(), String> {
        self.inner.store.remove_history(id)
    }

    pub fn clear_history(&self) -> Result<(), String> {
        self.inner.store.clear_history()
    }

    /// Send a failed outgoing transfer again (the receiver resumes from its `.part`).
    pub fn retry(&self, history_id: &str) -> Result<String, String> {
        let h = self.inner.store.history().into_iter().find(|h| h.id == history_id).ok_or("no such transfer")?;
        if h.incoming || h.path.is_empty() {
            return Err("this transfer cannot be retried".into());
        }
        self.send_file(&h.peer_id, Path::new(&h.path), Some(&h.name))
    }

    /// Human-readable network facts for the "why can't I connect" screen (F14).
    pub fn diagnostics(&self) -> Vec<String> {
        vec![
            format!("device id: {}", self.inner.id.device_id),
            format!("listening on TCP {}", self.inner.port),
            lk(&self.inner.disco_status).clone(),
            format!("local address: {}", primary_ip().map_or("none (no network?)".to_string(), |i| i.to_string())),
        ]
    }

    pub fn shutdown(&self) {
        self.inner.stop.store(true, Ordering::Relaxed);
        for c in lk(&self.inner.conns).values() {
            let _ = c.sock.shutdown(std::net::Shutdown::Both);
        }
        // Cut running transfers without the cancel flag: the receiver keeps its `.part` so a restart resumes.
        for x in lk(&self.inner.xfers).values() {
            if let Some(s) = lk(&x.sock).as_ref() {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
        }
        let _ = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.inner.port)), Duration::from_millis(300));
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Counts one pairing handshake from `ip` unless that address or all of them used up this minute.
fn allow_pair_try(tries: &mut HashMap<Option<IpAddr>, (Instant, u32)>, ip: IpAddr, now: Instant) -> bool {
    tries.retain(|_, (since, _)| now.duration_since(*since) < Duration::from_secs(60));
    let over = |k: Option<IpAddr>, max: u32| tries.get(&k).is_some_and(|(_, n)| *n >= max);
    if over(Some(ip), PAIR_TRIES_PER_IP) || over(None, PAIR_TRIES_ALL) {
        return false;
    }
    for k in [Some(ip), None] {
        tries.entry(k).or_insert((now, 0)).1 += 1;
    }
    true
}

/// Counts one unauthenticated connection from `ip` unless that address, or all of them together, are at their cap.
fn admit(m: &mut HashMap<IpAddr, usize>, ip: IpAddr) -> bool {
    if m.get(&ip).is_some_and(|n| *n >= MAX_HANDSHAKES) || m.values().sum::<usize>() >= MAX_HANDSHAKES * 4 {
        return false;
    }
    *m.entry(ip).or_insert(0) += 1;
    true
}

fn unadmit(m: &mut HashMap<IpAddr, usize>, ip: IpAddr) {
    if let Some(n) = m.get_mut(&ip) {
        *n -= 1;
        if *n == 0 {
            m.remove(&ip);
        }
    }
}

/// The next connection to the listener. Errors mean the listening socket is no longer usable.
#[cfg(not(target_os = "ios"))]
fn next_conn(l: &TcpListener, _port: u16) -> io::Result<TcpStream> {
    loop {
        match l.accept() {
            Ok((s, _)) => return Ok(s),
            Err(e) if matches!(e.kind(), io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted) => {}
            Err(e) => return Err(e),
        }
    }
}

/// iOS closes the listening socket of a suspended app and the pending accept never learns of it: the phone keeps
/// dialing out, but a computer's connection to it is refused (a send from the PC fails after a reconnect). So the
/// wait is polled and, every 3 s, the port is tried from inside: a refusal is an error and the caller binds again.
#[cfg(target_os = "ios")]
fn next_conn(l: &TcpListener, port: u16) -> io::Result<TcpStream> {
    l.set_nonblocking(true)?;
    let mut idle = 0u32;
    loop {
        match l.accept() {
            Ok((s, from)) => {
                if from.ip().is_loopback() {
                    continue; // our own probe
                }
                s.set_nonblocking(false)?;
                return Ok(s);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(100));
                idle += 1;
                if idle % 30 == 0 && TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(500)).is_err() {
                    return Err(io::ErrorKind::NotConnected.into());
                }
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted) => {}
            Err(e) => return Err(e),
        }
    }
}

/// Closes the dead listener and binds the port again, trying every second; None when the engine stops meanwhile.
fn rebind(old: TcpListener, port: u16, stop: &AtomicBool) -> Option<TcpListener> {
    drop(old);
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        if let Ok(l) = TcpListener::bind(("0.0.0.0", port)) {
            return Some(l);
        }
        thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod rebind_tests {
    use super::*;

    #[test]
    fn rebind_listens_on_the_same_port_again() {
        let old = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = old.local_addr().unwrap().port();
        let stop = AtomicBool::new(false);
        let fresh = rebind(old, port, &stop).expect("binds again");
        assert!(TcpStream::connect(("127.0.0.1", port)).is_ok());
        assert_eq!(fresh.local_addr().unwrap().port(), port);
    }
}

#[cfg(test)]
mod admit_tests {
    use super::*;

    #[test]
    fn one_address_cannot_take_every_unauthenticated_slot() {
        let mut m = HashMap::new();
        let a: IpAddr = "192.168.1.9".parse().unwrap();
        for _ in 0..MAX_HANDSHAKES {
            assert!(admit(&mut m, a));
        }
        assert!(!admit(&mut m, a));
        // Other devices still get in, up to the total.
        let n = (0..100u8).filter(|i| admit(&mut m, IpAddr::from([10, 0, 0, *i]))).count();
        assert_eq!(n, MAX_HANDSHAKES * 3);
        // A slot freed (the connection proved who it is, or was cut) is usable again.
        unadmit(&mut m, a);
        assert!(admit(&mut m, a));
        for _ in 0..MAX_HANDSHAKES {
            unadmit(&mut m, a);
        }
        assert!(!m.contains_key(&a));
    }
}

#[cfg(test)]
mod source_tests {
    use super::*;

    fn xfer(incoming: bool, src: &str) -> Xfer {
        Xfer { id: "x".into(), peer_id: "p".into(), peer_name: "P".into(), name: "n".into(), size: 1, incoming, src: src.into(), cancel: Arc::new(AtomicBool::new(false)), sock: Mutex::new(None) }
    }

    #[test]
    fn only_an_outgoing_transfer_with_a_real_path_has_a_source() {
        assert_eq!(source_path(&xfer(false, "C:/a/b.png")), Some(PathBuf::from("C:/a/b.png")));
        assert_eq!(source_path(&xfer(true, "C:/a/b.png")), None);
        assert_eq!(source_path(&xfer(false, "fd:12")), None);
        assert_eq!(source_path(&xfer(false, "")), None);
    }
}

#[cfg(test)]
mod pair_limit_tests {
    use super::*;

    #[test]
    fn pairing_handshakes_are_limited_per_address_and_overall() {
        let (mut t, now) = (HashMap::new(), Instant::now());
        let a: IpAddr = "192.168.1.9".parse().unwrap();
        for _ in 0..PAIR_TRIES_PER_IP {
            assert!(allow_pair_try(&mut t, a, now));
        }
        assert!(!allow_pair_try(&mut t, a, now)); // a code cannot be ground by aborting handshakes
        assert!(allow_pair_try(&mut t, a, now + Duration::from_secs(61))); // a minute later it may try again
        let mut t = HashMap::new();
        let n = (0..100u8).filter(|i| allow_pair_try(&mut t, IpAddr::from([10, 0, 0, *i]), now)).count();
        assert_eq!(n, PAIR_TRIES_ALL as usize); // many addresses together share one budget
    }
}

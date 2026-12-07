//! Forgetting or disconnecting a device stops its transfers, even on connections it opened before; strangers
//! cannot hold the listener's slots with slow or idle handshakes.
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pb_core::engine::{Config, Engine, Event, EventSink, PeerState};
use pb_core::frame::{read_frame, write_frame};
use pb_core::store::Store;
use pb_core::tls::{client_config, Verifier};
use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};
use serde_json::json;
use sha2::{Digest, Sha256};

struct Sink(Mutex<Sender<Event>>);
impl EventSink for Sink {
    fn on_event(&self, e: Event) {
        let _ = self.0.lock().unwrap().send(e);
    }
}

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("alero-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn start(d: &PathBuf, name: &str) -> (Engine, Receiver<Event>) {
    let (tx, rx) = channel();
    let e = Engine::start(
        Config { data_dir: d.join("data"), download_dir: d.join("dl"), name: name.into(), port: 0, discovery_port: 0, auto_accept: true },
        Arc::new(Sink(Mutex::new(tx))),
    )
    .unwrap();
    (e, rx)
}

fn wait(what: &str, mut ok: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(25);
    while Instant::now() < until {
        if ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("timed out waiting for {what}");
}

fn connected(e: &Engine, id: &str) -> bool {
    e.peers().iter().any(|p| p.id == id && p.state == PeerState::Connected)
}

type Raw = StreamOwned<ClientConnection, TcpStream>;

/// A data connection to `port` made with the identity stored in `data` (the paired device's own key).
fn data_conn(port: u16, data: &PathBuf, server_id: &str) -> Raw {
    let id = Store::open(data).unwrap().identity("x").unwrap();
    let cfg = client_config(&id, Verifier::new([server_id.to_string()], false)).unwrap();
    let conn = ClientConnection::new(cfg, ServerName::try_from("phonebridge").unwrap()).unwrap();
    let tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut s = StreamOwned::new(conn, tcp);
    write_frame(&mut s, &json!({"type":"pb.hello","body":{"name":"Pixel","port":0,"protocol":1,"kind":"data"}})).unwrap();
    assert_eq!(read_frame(&mut s).unwrap()["type"], "pb.hello");
    s
}

const BS: usize = 4096;

fn offer(s: &mut Raw, id: &str) -> String {
    write_frame(s, &json!({"type":"pb.transfer.offer","body":{"id":id,"name":"x.bin","size":BS * 2,"blockSize":BS}})).unwrap();
    read_frame(s).unwrap()["type"].as_str().unwrap().to_string()
}

#[test]
fn revoke_or_pause_stops_data_connections_opened_before() {
    let (da, db) = (dir("ra"), dir("rb"));
    let (a, ra) = start(&da, "PC");
    let (b, rb) = start(&db, "Pixel");
    let (ia, ib) = (a.device_id(), b.device_id());
    a.pair_with_addr(&format!("127.0.0.1:{}", b.port())).unwrap();
    for (rx, e) in [(&ra, &a), (&rb, &b)] {
        wait("pair request", || matches!(rx.try_recv(), Ok(Event::PairRequest { peer_id, .. }) if { e.respond_pair(&peer_id, true); true }));
    }
    wait("connected", || connected(&a, &ib) && connected(&b, &ia));

    // Opened while connected, offered after "Desconectar": refused.
    let mut d1 = data_conn(a.port(), &db.join("data"), &ia);
    a.disconnect(&ib).unwrap();
    assert_eq!(offer(&mut d1, "t1"), "pb.transfer.reject");
    a.connect(&ib).unwrap();

    // Two connections opened while trusted; one transfer is running when A forgets B.
    let mut d2 = data_conn(a.port(), &db.join("data"), &ia);
    let mut d3 = data_conn(a.port(), &db.join("data"), &ia);
    assert_eq!(offer(&mut d2, "t2"), "pb.transfer.accept");
    write_frame(&mut d2, &json!({"type":"pb.transfer.start","body":{"fromBlock":0}})).unwrap();
    let send_block = |d: &mut Raw| {
        let block = vec![7u8; BS];
        d.write_all(&[1])?;
        d.write_all(&(BS as u32).to_be_bytes())?;
        d.write_all(&Sha256::digest(&block))?;
        d.write_all(&block)?;
        d.flush()
    };
    send_block(&mut d2).unwrap();
    wait("transfer running", || matches!(ra.try_recv(), Ok(Event::TransferStarted { id, .. }) if id == "t2"));
    std::thread::sleep(Duration::from_millis(300)); // the first block lands in the .part
    a.revoke(&ib).unwrap();
    // The forgotten device keeps sending, as if it had not noticed: the file must still not be kept.
    let _ = send_block(&mut d2);
    wait("transfer cancelled", || matches!(ra.try_recv(), Ok(Event::TransferFinished { id, ok: false, code, .. }) if id == "t2" && code == "CANCELLED"));
    assert_eq!(offer(&mut d3, "t3"), "pb.transfer.reject");
    let left: Vec<_> = std::fs::read_dir(da.join("dl")).unwrap().collect();
    assert!(left.is_empty(), "nothing of the forgotten device's transfer stays: {left:?}");
    drop((a, b));
    let _ = (std::fs::remove_dir_all(da), std::fs::remove_dir_all(db));
}

/// True once the server closed the connection (a read gives EOF or an error other than a timeout).
fn closed(s: &mut TcpStream) -> bool {
    let mut b = [0u8; 64];
    match s.read(&mut b) {
        Ok(0) => true,
        Ok(_) => false,
        Err(e) => !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
    }
}

#[test]
fn strangers_cannot_hold_the_listener() {
    let d = dir("adm");
    let (a, _ra) = start(&d, "PC");
    let raw = || {
        let s = TcpStream::connect(("127.0.0.1", a.port())).unwrap();
        s.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
        s
    };

    // One address gets 16 unauthenticated connections at a time; the next is turned away at once.
    let mut held: Vec<TcpStream> = (0..16).map(|_| raw()).collect();
    std::thread::sleep(Duration::from_millis(300));
    assert!(held.iter_mut().all(|s| !closed(s)));
    assert!(closed(&mut raw()), "a 17th unauthenticated connection from one address is refused");
    drop(held);
    std::thread::sleep(Duration::from_millis(500)); // the server sees them close and frees the slots
    assert!(!closed(&mut raw()), "slots are freed when those connections end");

    // A handshake fed one byte at a time never trips the per-read timeout; the watchdog cuts it anyway.
    let mut s = raw();
    s.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    s.write_all(&[0x16, 3, 1, 0x40, 0]).unwrap(); // a TLS record header announcing 16 KiB
    let t = Instant::now();
    let cut = loop {
        if s.write_all(&[0]).is_err() || closed(&mut s) {
            break t.elapsed();
        }
        assert!(t.elapsed() < Duration::from_secs(30), "a trickled handshake was never cut");
        std::thread::sleep(Duration::from_millis(500));
    };
    assert!(cut > Duration::from_secs(11), "cut by the deadline, not by a per-read timeout ({cut:?})");
    drop(a);
    let _ = std::fs::remove_dir_all(d);
}

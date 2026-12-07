//! Resumable file transfer over any `Read + Write` stream (Protocol.md §7).
//!
//! Wire after the TLS handshake:
//!   S→R frame `pb.transfer.offer {name,size,blockSize}`
//!   R→S frame `pb.transfer.accept {blocks,prefixRoot}`  (R re-hashes its `.part` prefix from disk)
//!        or frame `pb.transfer.reject {reason}` (R declines; S stops and must not retry)
//!   S→R frame `pb.transfer.start {fromBlock}`           (S re-hashes the same prefix; equal ⇒ resume, else 0)
//!   S→R repeated `0x01 | u32 len | sha256(block) | block`, then `0x02` + frame `pb.transfer.done {root}`
//!        or a single `0x03` byte if the sender cancels (R then deletes its `.part`)
//!   R→S frame `pb.transfer.result {ok}`
//! `root` = SHA-256 over the concatenated per-block hashes of the whole file, so a resumed file is
//! checked end to end without a second full-file pass.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::frame::{read_frame, write_frame, FrameError};

pub const DEFAULT_BLOCK: u32 = 1024 * 1024;
const MIN_BLOCK: u32 = 4096;
const MAX_BLOCK: u32 = 16 * 1024 * 1024;
const TAG_BLOCK: u8 = 1;
const TAG_DONE: u8 = 2;
const TAG_CANCEL: u8 = 3;

#[derive(Debug, PartialEq, Eq)]
pub enum TransferError {
    Io(String),
    Protocol(String),
    Integrity,
    InvalidName,
    /// Test hook: the sender stopped on purpose.
    Aborted,
    /// The user cancelled this transfer on this side or the peer said so with a cancel tag.
    Cancelled,
    /// The receiver declined the offer; retrying is pointless.
    Rejected(String),
}

impl From<std::io::Error> for TransferError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

impl From<FrameError> for TransferError {
    fn from(e: FrameError) -> Self {
        Self::Protocol(e.code().into())
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub name: String,
    pub size: u64,
    /// First block this run actually sent/received (0 = from scratch).
    pub resumed_from_block: u64,
    /// File payload bytes moved in this run.
    pub bytes: u64,
}

/// Opens the source of an outgoing transfer. `fd:N` means "duplicate descriptor N that the host app already opened"
/// (Android content URIs: re-opening `/proc/self/fd/N` by path is denied without storage permission).
/// The duplicate shares the file offset with the original, so only one transfer may use a descriptor at a time.
pub fn open_source(path: &Path) -> std::io::Result<File> {
    #[cfg(unix)]
    if let Some(n) = path.to_str().and_then(|p| p.strip_prefix("fd:")) {
        use std::os::fd::{BorrowedFd, RawFd};
        let fd: RawFd = n.parse().map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "bad fd"))?;
        // SAFETY: the host promises `fd` stays open for the duration of the transfer; we only duplicate it.
        return Ok(File::from(unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()?));
    }
    File::open(path)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn proto<T>(msg: &str) -> Result<T, TransferError> {
    Err(TransferError::Protocol(msg.into()))
}

/// Rejects names that could escape the destination or break on Windows (Protocol.md §8).
/// shortcut: no Unicode normalization, add the `unicode-normalization` crate before 1.0.
pub fn safe_name(name: &str) -> Result<(), TransferError> {
    const RESERVED: [&str; 30] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "COM¹",
        "COM²", "COM³", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "LPT¹", "LPT²", "LPT³",
        "CONIN$", "CONOUT$",
    ];
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let bad = name.is_empty()
        || name.len() > 255
        || name == "."
        || name == ".."
        || name.ends_with('.')
        || name.ends_with(' ')
        || name.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
        || RESERVED.contains(&stem.as_str());
    if bad { Err(TransferError::InvalidName) } else { Ok(()) }
}

/// A file inside a sent folder travels as `Folder/sub/name`: every segment must be a safe name, and at most
/// 16 deep, so a peer can never climb out of the download folder or reach a drive or device path.
pub fn safe_rel(name: &str) -> Result<(), TransferError> {
    let parts: Vec<&str> = name.split('/').collect();
    if parts.len() > 16 || name.len() > 1024 {
        return Err(TransferError::InvalidName);
    }
    parts.iter().try_for_each(|p| safe_name(p))
}

/// Hasher state after folding in the per-block hashes of the first `n` blocks of `f`.
fn hash_prefix(f: &mut File, n: u64, bs: u32) -> std::io::Result<Sha256> {
    let mut root = Sha256::new();
    let mut buf = vec![0u8; bs as usize];
    f.seek(SeekFrom::Start(0))?;
    for _ in 0..n {
        f.read_exact(&mut buf)?;
        root.update(Sha256::digest(&buf));
    }
    Ok(root)
}

fn field<'a>(v: &'a Value, ty: &str) -> Result<&'a Value, TransferError> {
    if v["type"] != ty {
        return proto(&format!("expected {ty}"));
    }
    Ok(&v["body"])
}

pub fn send_file<S: Read + Write>(
    s: &mut S,
    path: &Path,
    block_size: u32,
    abort_after_blocks: Option<u64>,
) -> Result<Report, TransferError> {
    let name = path.file_name().and_then(|n| n.to_str()).ok_or(TransferError::InvalidName)?.to_string();
    send_file_ex(s, path, &name, "", block_size, abort_after_blocks, &AtomicBool::new(false), &mut |_, _| {})
}

/// `name` is what the receiver will call the file (it may differ from `path`, e.g. `/proc/self/fd/N` on Android).
/// `id` identifies the transfer across retries. `progress(done, total)` runs after every block.
#[allow(clippy::too_many_arguments)]
pub fn send_file_ex<S: Read + Write>(
    s: &mut S,
    path: &Path,
    name: &str,
    id: &str,
    block_size: u32,
    abort_after_blocks: Option<u64>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Report, TransferError> {
    let r = send_inner(s, path, name, id, block_size, abort_after_blocks, cancel, progress);
    match r {
        Err(_) if cancel.load(Ordering::Relaxed) => Err(TransferError::Cancelled),
        other => other,
    }
}

#[allow(clippy::too_many_arguments)]
fn send_inner<S: Read + Write>(
    s: &mut S,
    path: &Path,
    name: &str,
    id: &str,
    block_size: u32,
    abort_after_blocks: Option<u64>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Report, TransferError> {
    safe_rel(name)?;
    let name = name.to_string();
    if !(MIN_BLOCK..=MAX_BLOCK).contains(&block_size) {
        return proto("block size out of range");
    }
    let mut f = open_source(path)?;
    let size = f.metadata()?.len();
    write_frame(s, &json!({"type":"pb.transfer.offer","body":{"id":id,"name":name,"size":size,"blockSize":block_size}}))?;

    let acc = read_frame(s)?;
    if acc["type"] == "pb.transfer.reject" {
        return Err(TransferError::Rejected(acc["body"]["reason"].as_str().unwrap_or("rejected").to_string()));
    }
    let acc = field(&acc, "pb.transfer.accept")?;
    let (blocks, their_root) = (acc["blocks"].as_u64().ok_or(TransferError::Protocol("blocks".into()))?, acc["prefixRoot"].as_str().unwrap_or(""));
    let bs = block_size as u64;
    if blocks.checked_mul(bs).map_or(true, |b| b > size) {
        return proto("accept.blocks beyond file size");
    }
    let mut root = hash_prefix(&mut f, blocks, block_size)?;
    let from = if hex(&root.clone().finalize()) == their_root { blocks } else { 0 };
    if from == 0 {
        root = Sha256::new();
    }
    write_frame(s, &json!({"type":"pb.transfer.start","body":{"fromBlock":from}}))?;

    f.seek(SeekFrom::Start(from * bs))?;
    // One buffer per block: tag | len | hash | data, sent with a single write. Separate small writes
    // interact with Nagle + delayed ACK and cost ~300 ms per block (measured: 3.3 MB/s on Wi-Fi).
    const HDR: usize = 1 + 4 + 32;
    let mut buf = vec![0u8; HDR + block_size as usize];
    let (mut sent_blocks, mut bytes) = (0u64, 0u64);
    progress(from * bs, size);
    loop {
        if cancel.load(Ordering::Relaxed) {
            s.write_all(&[TAG_CANCEL])?;
            s.flush()?;
            return Err(TransferError::Cancelled);
        }
        let mut n = 0;
        while n < block_size as usize {
            let r = f.read(&mut buf[HDR + n..])?;
            if r == 0 {
                break;
            }
            n += r;
        }
        if n == 0 {
            break;
        }
        let h = Sha256::digest(&buf[HDR..HDR + n]);
        root.update(h);
        buf[0] = TAG_BLOCK;
        buf[1..5].copy_from_slice(&(n as u32).to_be_bytes());
        buf[5..HDR].copy_from_slice(&h);
        s.write_all(&buf[..HDR + n])?;
        sent_blocks += 1;
        bytes += n as u64;
        progress(from * bs + bytes, size);
        if abort_after_blocks == Some(sent_blocks) {
            s.flush()?;
            return Err(TransferError::Aborted);
        }
        if n < block_size as usize {
            break;
        }
    }
    s.write_all(&[TAG_DONE])?;
    write_frame(s, &json!({"type":"pb.transfer.done","body":{"root":hex(&root.finalize())}}))?;
    s.flush()?;
    let res = read_frame(s)?;
    if field(&res, "pb.transfer.result")?["ok"] != true {
        return Err(TransferError::Integrity);
    }
    Ok(Report { name, size, resumed_from_block: from, bytes })
}

/// Windows: tags a received file as coming from another computer (Mark of the Web, Internet zone), so
/// SmartScreen, Office Protected View and the macro block treat it like a download. Best effort.
fn mark_from_elsewhere(path: &Path) {
    #[cfg(windows)]
    {
        let mut ads = path.as_os_str().to_owned();
        ads.push(":Zone.Identifier");
        let _ = std::fs::write(ads, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    #[cfg(not(windows))]
    let _ = path;
}

fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(name);
    let (stem, ext) = (p.file_stem().and_then(|s| s.to_str()).unwrap_or(name), p.extension().and_then(|s| s.to_str()));
    (1..)
        .map(|i| dir.join(match ext { Some(e) => format!("{stem} ({i}).{e}"), None => format!("{stem} ({i})") }))
        .find(|c| !c.exists())
        .unwrap()
}

/// `.part` files being written right now (lowercased: Windows names ignore case). Also held while a finished file
/// gets its final name, so two receives never pick the same one.
static PARTS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn parts() -> MutexGuard<'static, BTreeSet<String>> {
    PARTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// One receive's exclusive claim on its `.part` path; released on drop.
struct PartLease(PathBuf);

impl Drop for PartLease {
    fn drop(&mut self) {
        parts().remove(&self.0.to_string_lossy().to_lowercase());
    }
}

/// `<file>.<tag>.part`, or `<file>.<tag>.<n>.part` while another receive writes that one: a partial is never shared,
/// so nobody else can truncate or rewrite it under a running transfer. The name is cut to fit 255 bytes.
fn lease_part(dir: &Path, file: &str, tag: &str) -> PartLease {
    let mut held = parts();
    let tag = if tag.is_empty() { String::new() } else { format!(".{tag}") };
    (0..)
        .find_map(|n| {
            let suffix = if n == 0 { format!("{tag}.part") } else { format!("{tag}.{n}.part") };
            let mut cut = 255usize.saturating_sub(suffix.len()).min(file.len());
            while !file.is_char_boundary(cut) {
                cut -= 1;
            }
            let p = dir.join(format!("{}{suffix}", &file[..cut]));
            // Lazily: a lease built and dropped on a busy path would free the other receive's claim.
            held.insert(p.to_string_lossy().to_lowercase()).then(|| PartLease(p))
        })
        .unwrap()
}

pub fn receive_file<S: Read + Write>(s: &mut S, dest_dir: &Path) -> Result<(Report, PathBuf), TransferError> {
    receive_file_ex(s, dest_dir, "", &mut |_, _, _| Ok(()), &AtomicBool::new(false), &mut |_, _| {})
}

/// `decide(id, name, size)` may refuse the offer with a reason. `part_tag` names the sender in its `.part` (resume
/// only finds what the same sender left). `.part` files are removed on cancel.
pub fn receive_file_ex<S: Read + Write>(
    s: &mut S,
    dest_dir: &Path,
    part_tag: &str,
    decide: &mut dyn FnMut(&str, &str, u64) -> Result<(), String>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(Report, PathBuf), TransferError> {
    let mut part = None;
    let r = receive_inner(s, dest_dir, part_tag, decide, cancel, progress, &mut part);
    match r {
        Err(_) if cancel.load(Ordering::Relaxed) => {
            // Still leased while it is deleted: nobody else can have opened this path.
            if let Some(p) = &part {
                let _ = std::fs::remove_file(&p.0);
            }
            Err(TransferError::Cancelled)
        }
        other => other,
    }
}

fn receive_inner<S: Read + Write>(
    s: &mut S,
    dest_dir: &Path,
    part_tag: &str,
    decide: &mut dyn FnMut(&str, &str, u64) -> Result<(), String>,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
    part_out: &mut Option<PartLease>,
) -> Result<(Report, PathBuf), TransferError> {
    let offer = read_frame(s)?;
    let o = field(&offer, "pb.transfer.offer")?;
    let name = o["name"].as_str().ok_or(TransferError::InvalidName)?.to_string();
    safe_rel(&name)?;
    let size = o["size"].as_u64().ok_or(TransferError::Protocol("size".into()))?;
    let bs = o["blockSize"].as_u64().unwrap_or(0) as u32;
    if !(MIN_BLOCK..=MAX_BLOCK).contains(&bs) {
        return proto("block size out of range");
    }
    if let Err(reason) = decide(o["id"].as_str().unwrap_or(""), &name, size) {
        write_frame(s, &json!({"type":"pb.transfer.reject","body":{"reason":reason}}))?;
        s.flush()?;
        return Err(TransferError::Rejected(reason));
    }

    // A file of a folder lands in the same subfolders under the download folder.
    let (sub, file) = name.rsplit_once('/').unwrap_or(("", name.as_str()));
    let dest_dir = &dest_dir.join(sub);
    std::fs::create_dir_all(dest_dir)?;
    let part_path = part_out.insert(lease_part(dest_dir, file, part_tag)).0.clone();
    let mut part = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&part_path)?;
    let blocks = (part.metadata()?.len() / bs as u64).min(size / bs as u64);
    let prefix = hash_prefix(&mut part, blocks, bs)?;
    write_frame(s, &json!({"type":"pb.transfer.accept","body":{"blocks":blocks,"prefixRoot":hex(&prefix.clone().finalize())}}))?;

    let start = read_frame(s)?;
    let from = field(&start, "pb.transfer.start")?["fromBlock"].as_u64().unwrap_or(u64::MAX);
    let mut root = if from == blocks && from > 0 {
        prefix
    } else if from == 0 {
        Sha256::new()
    } else {
        return proto("start.fromBlock does not match the accepted prefix");
    };
    part.set_len(from * bs as u64)?;
    part.seek(SeekFrom::Start(from * bs as u64))?;

    let (mut written, mut buf) = (from * bs as u64, vec![0u8; bs as usize]);
    let mut tag = [0u8; 1];
    progress(written, size);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(TransferError::Cancelled);
        }
        s.read_exact(&mut tag)?;
        match tag[0] {
            TAG_BLOCK => {
                let mut hdr = [0u8; 36];
                s.read_exact(&mut hdr)?;
                let n = u32::from_be_bytes(hdr[..4].try_into().unwrap()) as usize;
                if n == 0 || n > bs as usize || written + n as u64 > size {
                    return proto("bad block length");
                }
                s.read_exact(&mut buf[..n])?;
                let h = Sha256::digest(&buf[..n]);
                if h.as_slice() != &hdr[4..] {
                    return Err(TransferError::Integrity);
                }
                part.write_all(&buf[..n])?;
                root.update(h);
                written += n as u64;
                progress(written, size);
            }
            TAG_DONE => break,
            TAG_CANCEL => {
                cancel.store(true, Ordering::Relaxed);
                return Err(TransferError::Cancelled);
            }
            _ => return proto("unknown tag"),
        }
    }
    let done = read_frame(s)?;
    let their_root = field(&done, "pb.transfer.done")?["root"].as_str().unwrap_or("").to_string();
    let ok = written == size && hex(&root.finalize()) == their_root;
    write_frame(s, &json!({"type":"pb.transfer.result","body":{"ok":ok}}))?;
    s.flush()?;
    if !ok {
        drop(part);
        let _ = std::fs::remove_file(&part_path);
        return Err(TransferError::Integrity);
    }
    part.sync_all()?;
    drop(part);
    let final_path = {
        let _g = parts(); // two receives finishing together must not both pick the same free name
        let p = unique_path(dest_dir, file);
        std::fs::rename(&part_path, &p)?;
        p
    };
    mark_from_elsewhere(&final_path);
    Ok((Report { name, size, resumed_from_block: from, bytes: written - from * bs as u64 }, final_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_paths_are_checked_segment_by_segment() {
        assert!(safe_rel("Viaje/día 1/foto.jpg").is_ok());
        for bad in ["../x", "a/../b", "/abs", "a//b", "C:/x", r"a\b", "a/NUL", "a/b."] {
            assert!(safe_rel(bad).is_err(), "{bad}");
        }
        assert!(safe_rel(&vec!["a"; 17].join("/")).is_err());
        for bad in ["com¹", "LPT³.txt", "conin$", "CONOUT$.log"] {
            assert!(safe_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_partial_is_never_shared_and_always_fits() {
        let dir = Path::new("d");
        let a = lease_part(dir, "x.bin", "peer1");
        let b = lease_part(dir, "X.BIN", "peer1"); // same file on Windows
        assert_eq!(a.0, dir.join("x.bin.peer1.part"));
        assert_eq!(b.0, dir.join("X.BIN.peer1.1.part"));
        assert_eq!(lease_part(dir, "x.bin", "peer2").0, dir.join("x.bin.peer2.part"));
        drop(a);
        assert_eq!(lease_part(dir, "x.bin", "peer1").0, dir.join("x.bin.peer1.part")); // free again
        let long = "é".repeat(127) + ".b"; // 256 bytes would not fit with any suffix
        let p = lease_part(dir, &long, "0123456789abcdef").0.clone();
        assert!(p.file_name().unwrap().len() <= 255 && p.to_string_lossy().ends_with(".0123456789abcdef.part"));
    }

    /// Two transfers of the same name at once, the second answering fromBlock=0: the first file stays intact.
    #[test]
    fn concurrent_same_name_receives_do_not_corrupt_each_other() {
        let dir = std::env::temp_dir().join(format!("alero-same-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bs = MIN_BLOCK as usize;
        let (c_data, b_data) = (vec![b'C'; bs * 2], vec![b'B'; bs * 2]);
        let b_src = dir.join("b.bin");
        std::fs::write(&b_src, &b_data).unwrap();
        let out = dir.join("out");
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let o = out.clone();
        let rx = std::thread::spawn(move || {
            let r1 = { let (mut s, _) = l.accept().unwrap(); let o = o.clone(); std::thread::spawn(move || receive_file_ex(&mut s, &o, "tag", &mut |_, _, _| Ok(()), &AtomicBool::new(false), &mut |_, _| {})) };
            let r2 = receive_file_ex(&mut l.accept().unwrap().0, &o, "tag", &mut |_, _, _| Ok(()), &AtomicBool::new(false), &mut |_, _| {});
            (r1.join().unwrap().unwrap().1, r2.unwrap().1)
        });
        // C sends one block by hand, then waits.
        let mut c = std::net::TcpStream::connect(addr).unwrap();
        write_frame(&mut c, &json!({"type":"pb.transfer.offer","body":{"id":"c","name":"x.bin","size":c_data.len(),"blockSize":bs}})).unwrap();
        assert_eq!(read_frame(&mut c).unwrap()["type"], "pb.transfer.accept");
        write_frame(&mut c, &json!({"type":"pb.transfer.start","body":{"fromBlock":0}})).unwrap();
        let mut root = Sha256::new();
        let block = |c: &mut std::net::TcpStream, root: &mut Sha256, data: &[u8]| {
            let h = Sha256::digest(data);
            root.update(h);
            c.write_all(&[TAG_BLOCK]).unwrap();
            c.write_all(&(data.len() as u32).to_be_bytes()).unwrap();
            c.write_all(&h).unwrap();
            c.write_all(data).unwrap();
            c.flush().unwrap();
        };
        block(&mut c, &mut root, &c_data[..bs]);
        std::thread::sleep(std::time::Duration::from_millis(300));
        // B sends the same name in full meanwhile.
        let mut b = std::net::TcpStream::connect(addr).unwrap();
        send_file_ex(&mut b, &b_src, "x.bin", "b", MIN_BLOCK, None, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        // C finishes.
        block(&mut c, &mut root, &c_data[bs..]);
        c.write_all(&[TAG_DONE]).unwrap();
        write_frame(&mut c, &json!({"type":"pb.transfer.done","body":{"root":hex(&root.finalize())}})).unwrap();
        assert_eq!(read_frame(&mut c).unwrap()["body"]["ok"], true);
        let (got_c, got_b) = rx.join().unwrap();
        assert_ne!(got_c, got_b);
        assert_eq!(std::fs::read(&got_c).unwrap(), c_data);
        assert_eq!(std::fs::read(&got_b).unwrap(), b_data);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_of_a_folder_lands_in_its_subfolder() {
        let dir = std::env::temp_dir().join(format!("alero-rel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.txt");
        std::fs::write(&src, b"hola").unwrap();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let out = dir.join("out");
        let rx = std::thread::spawn(move || receive_file(&mut l.accept().unwrap().0, &out).unwrap().1);
        let mut s = std::net::TcpStream::connect(addr).unwrap();
        send_file_ex(&mut s, &src, "Viaje/día 1/nota.txt", "t", DEFAULT_BLOCK, None, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        let got = rx.join().unwrap();
        assert_eq!(got, dir.join("out").join("Viaje").join("día 1").join("nota.txt"));
        assert_eq!(std::fs::read(&got).unwrap(), b"hola");
        // Marked as coming from another computer, like a download.
        #[cfg(windows)]
        {
            let mut ads = got.as_os_str().to_owned();
            ads.push(":Zone.Identifier");
            assert!(std::fs::read_to_string(ads).unwrap().contains("ZoneId=3"));
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

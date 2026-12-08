//! `alero-cli`: talks to the running Alero daemon over `pb_core::ipc` (127.0.0.1 + the token in `ipc.json`).

mod claude;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use pb_core::engine::Event;
use pb_core::ipc::{Client, Cmd, Push};
use serde_json::Value;

const HELP: &str = "alero-cli: control the running Alero from a terminal or a script

Usage:
  alero-cli devices                           paired devices: id, name, state
  alero-cli send <file>... [--to <name|id>]   send files; waits for each one, exit 1 if any fails
  alero-cli watch                             print engine events as JSON lines
  alero-cli claude install [--no-stop] [--settings <file>]
                                              let Alero's island answer Claude Code's permission requests and
                                              questions (adds hooks to ~/.claude/settings.json, with a backup)
  alero-cli claude uninstall [--settings <file>]   remove them; everything else in the file stays
  alero-cli claude status [--settings <file>]      which hooks are installed
  alero-cli claude-hook                       what those hooks run (not for typing): reads Claude Code's JSON on stdin
  alero-cli --help

Without --to, `send` uses the only connected device. Alero must be running (tray icon).
Data folder: $ALERO_DATA, or the app's default (Windows %APPDATA%\\Alero\\Alero\\pb, Linux ~/.local/share/dev.alero.app/pb).";

#[derive(Debug, PartialEq)]
enum Args {
    Help,
    Devices,
    Watch,
    Send { files: Vec<String>, to: Option<String> },
    ClaudeHook,
    Claude { action: claude::Action, settings: Option<PathBuf> },
}

fn parse(a: &[String]) -> Result<Args, String> {
    match a.first().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => Ok(Args::Help),
        Some("devices") if a.len() == 1 => Ok(Args::Devices),
        Some("watch") if a.len() == 1 => Ok(Args::Watch),
        Some("claude-hook") => Ok(Args::ClaudeHook),
        Some("claude") => {
            let sub = a.get(1).map(String::as_str).ok_or("claude needs install, uninstall or status")?;
            let (mut settings, mut stop) = (None, true);
            let mut it = a[2..].iter();
            while let Some(x) = it.next() {
                match x.as_str() {
                    "--settings" => settings = Some(PathBuf::from(it.next().ok_or("--settings needs a file")?)),
                    s if s.starts_with("--settings=") => settings = Some(PathBuf::from(&s[11..])),
                    "--no-stop" if sub == "install" => stop = false,
                    s => return Err(format!("unknown option {s}")),
                }
            }
            let action = match sub {
                "install" => claude::Action::Install { stop },
                "uninstall" => claude::Action::Uninstall,
                "status" => claude::Action::Status,
                s => return Err(format!("unknown claude command `{s}` (install, uninstall, status)")),
            };
            Ok(Args::Claude { action, settings })
        }
        Some("devices" | "watch") => Err(format!("`{}` takes no arguments", a[0])),
        Some("send") => {
            let (mut files, mut to) = (Vec::new(), None);
            let mut it = a[1..].iter();
            while let Some(x) = it.next() {
                match x.as_str() {
                    "--to" | "-t" => to = Some(it.next().ok_or("--to needs a device name or id")?.clone()),
                    s if s.starts_with("--to=") => to = Some(s[5..].to_string()),
                    s if s.starts_with('-') && s.len() > 1 => return Err(format!("unknown option {s}")),
                    _ => files.push(x.clone()),
                }
            }
            if files.is_empty() {
                return Err("send needs at least one file".into());
            }
            Ok(Args::Send { files, to })
        }
        Some(c) => Err(format!("unknown command `{c}` (try --help)")),
    }
}

fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("ALERO_DATA") {
        return d.into();
    }
    #[cfg(windows)]
    let base = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Alero").join("Alero");
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
        .join("dev.alero.app");
    base.join("pb")
}

fn connect(data: &Path) -> Result<Client, String> {
    Client::connect(data).map_err(|e| format!("Alero is not running (open it first): {e}"))
}

/// The id of the device to send to: `to` matches an id, a name (any case) or a unique part of a name; without it, the only connected paired one.
fn resolve(peers: &[Value], to: Option<&str>) -> Result<String, String> {
    let trusted: Vec<&Value> = peers.iter().filter(|p| p["trusted"] == true).collect();
    let id = |p: &Value| p["id"].as_str().unwrap_or("").to_string();
    let name = |p: &Value| p["name"].as_str().unwrap_or("").to_lowercase();
    let pick = |v: Vec<&Value>| -> Result<String, String> {
        match v.len() {
            1 => Ok(id(v[0])),
            0 => Err(format!("no paired device matches `{}`", to.unwrap_or(""))),
            _ => Err(format!("`{}` matches several devices; use the id from `alero-cli devices`", to.unwrap_or(""))),
        }
    };
    match to {
        Some(t) => {
            let t = t.to_lowercase();
            let exact: Vec<&Value> = trusted.iter().copied().filter(|p| id(p).to_lowercase() == t || name(p) == t).collect();
            if !exact.is_empty() {
                return pick(exact);
            }
            pick(trusted.iter().copied().filter(|p| name(p).contains(&t)).collect())
        }
        None => {
            let on: Vec<&Value> = trusted.iter().copied().filter(|p| p["state"] == "Connected").collect();
            match on.len() {
                1 => Ok(id(on[0])),
                0 => Err("no connected device (open Alero on the phone, or see `alero-cli devices`)".into()),
                _ => Err("several devices are connected: choose one with --to <name|id>".into()),
            }
        }
    }
}

fn peers(c: &mut Client) -> Result<Vec<Value>, String> {
    match c.call(&Cmd::Peers)? {
        Value::Array(a) => Ok(a),
        _ => Err("unexpected reply to Peers".into()),
    }
}

fn devices(data: &Path) -> Result<(), String> {
    let list = peers(&mut connect(data)?)?;
    let t: Vec<&Value> = list.iter().filter(|p| p["trusted"] == true).collect();
    if t.is_empty() {
        println!("No paired devices.");
    }
    for p in t {
        println!("{}\t{}\t{}", p["id"].as_str().unwrap_or(""), p["name"].as_str().unwrap_or(""), p["state"].as_str().unwrap_or(""));
    }
    Ok(())
}

/// Pushes of the daemon on a channel; it closes when the daemon goes away.
fn events(data: &Path) -> Result<mpsc::Receiver<Push>, String> {
    let c = connect(data)?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = c.subscribe(|p| {
            let _ = tx.send(p);
        });
    });
    Ok(rx)
}

fn watch(data: &Path) -> Result<(), String> {
    for p in events(data)? {
        println!("{}", serde_json::to_string(&p).map_err(|e| e.to_string())?);
    }
    Err("the connection to Alero closed".into())
}

fn send(data: &Path, files: &[String], to: Option<&str>) -> Result<(), String> {
    // Subscribe first, so no end of transfer is missed while the files are being queued.
    let rx = events(data)?;
    let mut c = connect(data)?;
    let peer = resolve(&peers(&mut c)?, to)?;
    let mut pending = std::collections::HashMap::new(); // transfer id -> file as typed
    let mut failed = false;
    for f in files {
        let path = std::fs::canonicalize(f).map_err(|e| format!("{f}: {e}"))?;
        let path = path.to_string_lossy();
        let path = path.strip_prefix(r"\\?\").unwrap_or(&path).to_string();
        match c.call(&Cmd::SendFile { peer: peer.clone(), path, name: None }) {
            Ok(id) => {
                println!("{f}: sending");
                pending.insert(id.as_str().unwrap_or("").to_string(), f.clone());
            }
            Err(e) => {
                eprintln!("{f}: {e}");
                failed = true;
            }
        }
    }
    let mut last = Instant::now();
    while !pending.is_empty() {
        let Push::Event { event } = rx.recv_timeout(Duration::from_secs(600)).map_err(|_| "lost the connection to Alero".to_string())? else { continue };
        match event {
            Event::TransferProgress { id, done, total, .. } if pending.contains_key(&id) && total > 0 && last.elapsed() >= Duration::from_secs(1) => {
                last = Instant::now();
                println!("{}: {}%", pending[&id], done * 100 / total);
            }
            Event::TransferFinished { id, ok, message, .. } => {
                if let Some(f) = pending.remove(&id) {
                    if ok {
                        println!("{f}: done");
                    } else {
                        eprintln!("{f}: failed: {message}");
                        failed = true;
                    }
                }
            }
            _ => {}
        }
    }
    if failed { Err("some files were not sent".into()) } else { Ok(()) }
}

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let data = data_dir();
    let r = match parse(&a) {
        Ok(Args::Help) => {
            println!("{HELP}");
            Ok(())
        }
        Ok(Args::Devices) => devices(&data),
        Ok(Args::Watch) => watch(&data),
        Ok(Args::Send { files, to }) => send(&data, &files, to.as_deref()),
        // A hook never fails Claude Code: whatever happens inside, the exit code is 0.
        Ok(Args::ClaudeHook) => {
            claude::run_hook(&data);
            return ExitCode::SUCCESS;
        }
        Ok(Args::Claude { action, settings }) => std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| claude::manage(action, settings, &exe)).map(|m| println!("{m}")),
        Err(e) => Err(e),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("alero-cli: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn parses_commands() {
        assert_eq!(parse(&[]), Ok(Args::Help));
        assert_eq!(parse(&v(&["devices"])), Ok(Args::Devices));
        assert!(parse(&v(&["devices", "x"])).is_err());
        assert!(parse(&v(&["nope"])).is_err());
        assert_eq!(parse(&v(&["send", "a", "--to", "Pixel", "b"])), Ok(Args::Send { files: v(&["a", "b"]), to: Some("Pixel".into()) }));
        assert_eq!(parse(&v(&["send", "--to=x", "a"])), Ok(Args::Send { files: v(&["a"]), to: Some("x".into()) }));
        assert!(parse(&v(&["send"])).is_err());
        assert!(parse(&v(&["send", "a", "--to"])).is_err());
        assert!(parse(&v(&["send", "a", "--bad"])).is_err());
    }

    #[test]
    fn parses_the_claude_commands() {
        assert_eq!(parse(&v(&["claude-hook"])), Ok(Args::ClaudeHook));
        assert_eq!(parse(&v(&["claude", "install"])), Ok(Args::Claude { action: claude::Action::Install { stop: true }, settings: None }));
        assert_eq!(parse(&v(&["claude", "install", "--no-stop", "--settings", "x.json"])), Ok(Args::Claude { action: claude::Action::Install { stop: false }, settings: Some("x.json".into()) }));
        assert_eq!(parse(&v(&["claude", "status", "--settings=y.json"])), Ok(Args::Claude { action: claude::Action::Status, settings: Some("y.json".into()) }));
        assert_eq!(parse(&v(&["claude", "uninstall"])), Ok(Args::Claude { action: claude::Action::Uninstall, settings: None }));
        for bad in [&["claude"][..], &["claude", "nope"], &["claude", "status", "--no-stop"], &["claude", "install", "--settings"], &["claude", "install", "--x"]] {
            assert!(parse(&v(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn picks_device() {
        let p = vec![
            json!({"id": "a1", "name": "Pixel 8", "trusted": true, "state": "Connected"}),
            json!({"id": "b2", "name": "Tablet", "trusted": true, "state": "Disconnected"}),
            json!({"id": "c3", "name": "Stranger", "trusted": false, "state": "Connected"}),
        ];
        assert_eq!(resolve(&p, None), Ok("a1".into()));
        assert_eq!(resolve(&p, Some("tablet")), Ok("b2".into()));
        assert_eq!(resolve(&p, Some("pix")), Ok("a1".into()));
        assert_eq!(resolve(&p, Some("b2")), Ok("b2".into()));
        assert!(resolve(&p, Some("Stranger")).is_err());
        assert!(resolve(&p[1..], None).is_err());
    }
}

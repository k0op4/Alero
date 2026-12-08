//! `alero-cli claude-hook` (the bridge Claude Code's hooks call) and `alero-cli claude install|uninstall|status`.
//!
//! The bridge reads the hook's JSON from stdin, asks the running Alero (the island) and prints the hook's answer. It
//! fails safe: whatever goes wrong (Alero not running, the module off, no answer in time) it prints nothing and exits 0,
//! so Claude Code asks in the terminal as usual. It never answers "allow" without the person's click.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use pb_core::claude::{self, Answer, Request};
use pb_core::ipc::{Client, Cmd};
use serde_json::{json, Map, Value};

/// The bridge gives up after this (the daemon's own wait tops out at 300 s); Claude Code's hook timeout is a bit longer.
const WAIT_SECS: u64 = 320;
const HOOK_TIMEOUT: u64 = 330;
/// What follows the executable in the stored command: how an Alero hook is recognised.
const MARK: &str = "claude-hook";

/// Reads the hook's stdin, asks Alero and returns what to print (None: print nothing).
pub fn hook(data: &Path, stdin: &str, wait: Duration) -> Option<Value> {
    let v: Value = serde_json::from_str(stdin.trim_start_matches('\u{feff}')).ok()?;
    let req = Request::parse(&v).ok()?;
    let mut c = Client::connect(data).ok()?;
    c.set_wait(Some(wait)).ok()?;
    let answer: Answer = serde_json::from_value(c.call(&Cmd::Claude { hook: v }).ok()?).ok()?;
    claude::output(&req, &answer)
}

/// The bridge as the hook runs it: stdin in, stdout out, exit code 0 always.
pub fn run_hook(data: &Path) {
    let mut raw = String::new();
    if std::io::stdin().take(2_000_000).read_to_string(&mut raw).is_err() {
        return;
    }
    if let Some(out) = hook(data, &raw, Duration::from_secs(WAIT_SECS)) {
        println!("{out}");
    }
}

// ---------------------------------------------------------------------------------------------- settings.json

/// The three hooks: event, matcher, timeout in seconds, async.
fn wanted(stop: bool) -> Vec<(&'static str, Option<&'static str>, u64, bool)> {
    let mut v = vec![("PermissionRequest", Some("*"), HOOK_TIMEOUT, false), ("PreToolUse", Some("AskUserQuestion"), HOOK_TIMEOUT, false)];
    if stop {
        v.push(("Stop", None, 10, true));
    }
    v
}

/// The command stored: the executable in quotes (slashes forward, as Git Bash on Windows wants) and the bridge's name.
pub fn command(exe: &Path) -> String {
    let p = exe.to_string_lossy();
    let p = p.strip_prefix(r"\\?\").unwrap_or(&p).replace('\\', "/");
    let mut q = String::new();
    for ch in p.chars() {
        if matches!(ch, '"' | '$' | '`' | '\\') {
            q.push('\\');
        }
        q.push(ch);
    }
    format!("\"{q}\" {MARK}")
}

/// Is this command one of Alero's own: `<program> claude-hook` where the program is `alero-cli` (or `.exe`), in quotes or not.
/// Anything else, even if it mentions Alero, is someone else's and is left alone.
fn own(cmd: &str) -> bool {
    let Some(prog) = cmd.trim_end().strip_suffix(&format!(" {MARK}")) else { return false };
    let prog = prog.trim();
    let prog = ['"', '\''].iter().find_map(|q| prog.strip_prefix(*q).and_then(|p| p.strip_suffix(*q))).unwrap_or(prog);
    let name = prog.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    name == "alero-cli" || name == "alero-cli.exe"
}

fn is_own_hook(h: &Value) -> bool {
    h["command"].as_str().is_some_and(own)
}

fn group(matcher: Option<&str>, cmd: &str, timeout: u64, is_async: bool) -> Value {
    let mut hook = json!({"type": "command", "command": cmd, "timeout": timeout});
    if is_async {
        hook["async"] = json!(true);
    }
    let mut g = json!({"hooks": [hook]});
    if let Some(m) = matcher {
        g["matcher"] = json!(m);
    }
    g
}

fn list<'a>(settings: &'a mut Value, event: &str) -> Result<Option<&'a mut Vec<Value>>, String> {
    match settings.get_mut("hooks") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(_)) => {}
        Some(_) => return Err("`hooks` in the settings file is not an object".into()),
    }
    match settings["hooks"].get_mut(event) {
        None => Ok(None),
        Some(Value::Array(a)) => Ok(Some(a)),
        Some(_) => Err(format!("`hooks.{event}` in the settings file is not a list")),
    }
}

/// Takes Alero's hooks out of `arr` (a group left empty goes with them). Returns where the first of its own groups was.
fn strip(arr: &mut Vec<Value>) -> (bool, Option<usize>) {
    let (mut changed, mut at, mut k) = (false, None, 0);
    while k < arr.len() {
        let before = arr[k]["hooks"].as_array().map_or(0, Vec::len);
        let mut empty = false;
        if let Some(hs) = arr[k]["hooks"].as_array_mut() {
            hs.retain(|h| !is_own_hook(h));
            empty = hs.is_empty() && before > 0;
        }
        let touched = arr[k]["hooks"].as_array().map_or(0, Vec::len) != before;
        changed |= touched;
        if empty {
            at.get_or_insert(k);
            arr.remove(k);
        } else {
            k += 1;
        }
    }
    (changed, at)
}

/// Adds Alero's hooks to `settings` (replacing older ones of its own). True when anything changed.
pub fn install(settings: &mut Value, cmd: &str, stop: bool) -> Result<bool, String> {
    if !settings.is_object() {
        return Err("the settings file is not a JSON object".into());
    }
    let before = settings.clone();
    let hooks = settings.as_object_mut().unwrap().entry("hooks").or_insert_with(|| json!({}));
    if hooks.is_null() {
        *hooks = json!({});
    }
    // Without a Stop hook asked for, an older one of ours goes away too.
    for event in ["PermissionRequest", "PreToolUse", "Stop"] {
        let want = wanted(stop).into_iter().find(|w| w.0 == event);
        // A file with something else under this event is refused, not overwritten.
        list(settings, event)?;
        if want.is_some() {
            settings["hooks"].as_object_mut().unwrap().entry(event).or_insert_with(|| json!([]));
        }
        let Some(arr) = list(settings, event)? else { continue };
        let (_, at) = strip(arr);
        if let Some((_, matcher, timeout, is_async)) = want {
            let at = at.unwrap_or(arr.len()).min(arr.len());
            arr.insert(at, group(matcher, cmd, timeout, is_async));
        }
        if arr.is_empty() {
            settings["hooks"].as_object_mut().unwrap().remove(event);
        }
    }
    Ok(*settings != before)
}

/// Takes Alero's hooks out of `settings`, leaving everything else. True when anything changed.
pub fn uninstall(settings: &mut Value) -> Result<bool, String> {
    let mut changed = false;
    for event in ["PermissionRequest", "PreToolUse", "Stop"] {
        let Some(arr) = list(settings, event)? else { continue };
        let (c, _) = strip(arr);
        changed |= c;
        if c && arr.is_empty() {
            settings["hooks"].as_object_mut().unwrap().remove(event);
        }
    }
    if changed && settings["hooks"].as_object().is_some_and(Map::is_empty) {
        settings.as_object_mut().unwrap().remove("hooks");
    }
    Ok(changed)
}

/// Per event, the command of Alero's hook installed there (None: not installed).
pub fn status(settings: &Value) -> Vec<(&'static str, Option<String>)> {
    ["PermissionRequest", "PreToolUse", "Stop"]
        .into_iter()
        .map(|e| {
            let cmd = settings["hooks"][e].as_array().into_iter().flatten().flat_map(|g| g["hooks"].as_array().into_iter().flatten()).find(|h| is_own_hook(h)).and_then(|h| h["command"].as_str().map(str::to_string));
            (e, cmd)
        })
        .collect()
}

/// Claude Code's user settings: in `CLAUDE_CONFIG_DIR` when it is set, else in `~/.claude`.
pub fn default_settings() -> Result<PathBuf, String> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    settings_in(var("CLAUDE_CONFIG_DIR"), var("USERPROFILE").or_else(|| var("HOME")))
}

fn settings_in(config_dir: Option<std::ffi::OsString>, home: Option<std::ffi::OsString>) -> Result<PathBuf, String> {
    if let Some(dir) = config_dir {
        return Ok(PathBuf::from(dir).join("settings.json"));
    }
    let home = home.ok_or("cannot find your home folder (use --settings <file>)")?;
    Ok(PathBuf::from(home).join(".claude").join("settings.json"))
}

fn read(path: &Path) -> Result<Value, String> {
    match std::fs::read_to_string(path) {
        Ok(t) if t.trim().is_empty() => Ok(json!({})),
        Ok(t) => serde_json::from_str(t.trim_start_matches('\u{feff}')).map_err(|e| format!("{}: not valid JSON, left untouched ({e})", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// A backup name that is free: `<file>.alero-bak`, else `.alero-bak.1`, `.2`... The first backup is the person's original and
/// is never overwritten.
fn backup_name(path: &Path) -> PathBuf {
    let base = format!("{}.alero-bak", path.display());
    let mut cand = PathBuf::from(&base);
    let mut n = 0;
    while cand.symlink_metadata().is_ok() && n < 10_000 {
        n += 1;
        cand = PathBuf::from(format!("{base}.{n}"));
    }
    cand
}

/// Copies the file to a backup, then writes the new one aside (with the old one's permissions) and renames it into place.
/// A symlink is followed: the file it points to is the one rewritten, the link stays.
fn write(path: &Path, v: &Value) -> Result<Option<PathBuf>, String> {
    let io = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let old = std::fs::metadata(&real).ok();
    let bak = old.is_some().then(|| backup_name(&real));
    if let Some(b) = &bak {
        std::fs::copy(&real, b).map_err(io)?;
    }
    let tmp = PathBuf::from(format!("{}.alero-tmp", real.display()));
    let _ = std::fs::remove_file(&tmp);
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())? + "\n";
    let put = || -> std::io::Result<()> {
        use std::io::Write;
        std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?.write_all(text.as_bytes())?;
        if let Some(m) = &old {
            std::fs::set_permissions(&tmp, m.permissions())?;
        }
        std::fs::rename(&tmp, &real)
    };
    put().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io(e)
    })?;
    Ok(bak)
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Action {
    Install { stop: bool },
    Uninstall,
    Status,
}

/// Runs `claude install|uninstall|status` and returns what to print.
pub fn manage(action: Action, settings: Option<PathBuf>, exe: &Path) -> Result<String, String> {
    let path = match settings {
        Some(p) => p,
        None => default_settings()?,
    };
    let mut v = read(&path)?;
    match action {
        Action::Status => {
            let mut out = format!("{}\n", path.display());
            for (event, cmd) in status(&v) {
                out += &match cmd {
                    Some(c) => format!("  {event}: installed ({c})\n"),
                    None => format!("  {event}: not installed\n"),
                };
            }
            Ok(out.trim_end().to_string())
        }
        Action::Install { stop } => {
            if !install(&mut v, &command(exe), stop)? {
                return Ok(format!("Already installed in {}: nothing to change.", path.display()));
            }
            let bak = write(&path, &v)?;
            let events: Vec<&str> = wanted(stop).iter().map(|w| w.0).collect();
            let kept = bak.map_or(String::new(), |b| format!(" Backup: {}.", b.display()));
            Ok(format!("Installed in {}: {} (Alero decides; without Alero running, Claude Code asks in the terminal).{kept}", path.display(), events.join(", ")))
        }
        Action::Uninstall => {
            if !uninstall(&mut v)? {
                return Ok(format!("No Alero hooks in {}: nothing to change.", path.display()));
            }
            let bak = write(&path, &v)?;
            Ok(format!("Removed Alero's hooks from {}.{}", path.display(), bak.map_or(String::new(), |b| format!(" Backup: {}.", b.display()))))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    const CMD: &str = "\"C:/Apps/Alero/alero-cli.exe\" claude-hook";

    fn other_hooks() -> Value {
        json!({
            "model": "opus", "env": {"A": "1"},
            "hooks": {
                "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "echo mine"}]}],
                "PermissionRequest": [{"matcher": "*", "hooks": [{"type": "command", "command": "other-tool"}]}],
                "SessionStart": [{"hooks": [{"type": "command", "command": "hello"}]}]
            }
        })
    }

    #[test]
    fn install_adds_three_hooks_keeps_everything_else_and_is_idempotent() {
        let mut s = other_hooks();
        assert!(install(&mut s, CMD, true).unwrap());
        assert_eq!(s["model"], "opus");
        assert_eq!(s["hooks"]["SessionStart"], other_hooks()["hooks"]["SessionStart"]);
        let pre = s["hooks"]["PreToolUse"].as_array().unwrap();
        assert_eq!(pre.len(), 2);
        assert_eq!(pre[0]["hooks"][0]["command"], "echo mine");
        assert_eq!((pre[1]["matcher"].as_str(), pre[1]["hooks"][0]["command"].as_str()), (Some("AskUserQuestion"), Some(CMD)));
        let perm = s["hooks"]["PermissionRequest"].as_array().unwrap();
        assert_eq!((perm.len(), perm[0]["hooks"][0]["command"].as_str()), (2, Some("other-tool")));
        assert_eq!(perm[1]["hooks"][0]["timeout"], HOOK_TIMEOUT);
        assert_eq!(s["hooks"]["Stop"][0]["hooks"][0]["async"], true);
        let once = s.clone();
        assert!(!install(&mut s, CMD, true).unwrap(), "a second run changes nothing");
        assert_eq!(s, once);
        // A new place for the program replaces the old command, in the same spot.
        assert!(install(&mut s, "\"D:/x/alero-cli\" claude-hook", true).unwrap());
        assert_eq!(s["hooks"]["PermissionRequest"].as_array().unwrap().len(), 2);
        assert_eq!(status(&s).iter().filter(|(_, c)| c.as_deref() == Some("\"D:/x/alero-cli\" claude-hook")).count(), 3);
        // Without the Stop hook, an older one goes.
        assert!(install(&mut s, "\"D:/x/alero-cli\" claude-hook", false).unwrap());
        assert!(s["hooks"].get("Stop").is_none());
    }

    #[test]
    fn uninstall_leaves_only_what_was_there_before() {
        let mut s = other_hooks();
        install(&mut s, CMD, true).unwrap();
        assert!(uninstall(&mut s).unwrap());
        assert_eq!(s, other_hooks());
        assert!(!uninstall(&mut s).unwrap());
        // From nothing: the hooks key goes too.
        let mut s = json!({"theme": "dark"});
        install(&mut s, CMD, true).unwrap();
        uninstall(&mut s).unwrap();
        assert_eq!(s, json!({"theme": "dark"}));
        // A group of ours that shares a hook with someone else's keeps the other one.
        let mut s = json!({"hooks": {"Stop": [{"hooks": [{"type": "command", "command": CMD}, {"type": "command", "command": "keep-me"}]}]}});
        uninstall(&mut s).unwrap();
        assert_eq!(s["hooks"]["Stop"][0]["hooks"], json!([{"type": "command", "command": "keep-me"}]));
    }

    #[test]
    fn odd_files_are_refused_not_rewritten() {
        assert!(install(&mut json!([]), CMD, true).is_err());
        assert!(install(&mut json!({"hooks": []}), CMD, true).is_err());
        assert!(install(&mut json!({"hooks": {"Stop": {}}}), CMD, true).is_err());
        assert!(uninstall(&mut json!({"hooks": {"PreToolUse": "x"}})).is_err());
        assert!(own(CMD) && own("'/usr/bin/alero-cli' claude-hook") && !own("echo claude-hook") && !own("alero-cli devices"));
        // Only the program named alero-cli: a command that merely mentions Alero is someone else's.
        assert!(own("\"C:/Apps/ALERO-CLI.EXE\" claude-hook") && own(r"C:\Apps\alero-cli.exe claude-hook"));
        assert!(!own("\"/opt/alero-tools/other\" claude-hook") && !own("echo alero && my-claude-hook claude-hook") && !own("\"/x/alero\" claude-hook"));
        let mut s = json!({"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "\"/opt/alero-tools/other\" claude-hook"}]}]}});
        assert!(!uninstall(&mut s).unwrap(), "not ours: left alone");
    }

    #[test]
    fn the_command_quotes_the_path_with_forward_slashes() {
        assert_eq!(command(Path::new(r"C:\Users\Ana María\bin\alero-cli.exe")), "\"C:/Users/Ana María/bin/alero-cli.exe\" claude-hook");
        assert_eq!(command(Path::new(r"\\?\C:\x\alero-cli.exe")), "\"C:/x/alero-cli.exe\" claude-hook");
        assert_eq!(command(Path::new("/home/a$b/alero-cli")), "\"/home/a\\$b/alero-cli\" claude-hook");
    }

    #[test]
    fn the_file_is_backed_up_written_and_restored() {
        let dir = std::env::temp_dir().join(format!("alero-cli-claude-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("sub").join("settings.json");
        let exe = Path::new("C:/Apps/alero-cli.exe");
        // No file yet: it is made.
        assert!(manage(Action::Install { stop: true }, Some(file.clone()), exe).unwrap().contains("Installed"));
        assert!(!dir.join("sub").join("settings.json.alero-bak").exists());
        assert!(manage(Action::Install { stop: true }, Some(file.clone()), exe).unwrap().contains("Already"));
        assert!(manage(Action::Status, Some(file.clone()), exe).unwrap().contains("PermissionRequest: installed"));
        // With a file: its text is kept in the backup.
        std::fs::write(&file, serde_json::to_string(&other_hooks()).unwrap()).unwrap();
        let before = std::fs::read_to_string(&file).unwrap();
        let msg = manage(Action::Install { stop: false }, Some(file.clone()), exe).unwrap();
        assert!(msg.contains("Backup"));
        assert_eq!(std::fs::read_to_string(dir.join("sub").join("settings.json.alero-bak")).unwrap(), before);
        manage(Action::Uninstall, Some(file.clone()), exe).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()).unwrap(), other_hooks());
        // The first backup is the original and stays; the next ones take another name.
        assert_eq!(std::fs::read_to_string(dir.join("sub").join("settings.json.alero-bak")).unwrap(), before);
        assert!(dir.join("sub").join("settings.json.alero-bak.1").exists());
        // Not JSON: refused, file untouched.
        std::fs::write(&file, "{oops").unwrap();
        assert!(manage(Action::Install { stop: true }, Some(file.clone()), exe).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{oops");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rest_of_the_file_keeps_its_order_and_its_text() {
        let dir = std::env::temp_dir().join(format!("alero-cli-order-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        // Keys in no alphabetical order, in the layout the writer uses.
        let original = "{
  \"zeta\": 1,
  \"model\": \"opus\",
  \"hooks\": {
    \"SessionStart\": [
      {
        \"hooks\": [
          {
            \"type\": \"command\",
            \"command\": \"hello\"
          }
        ]
      }
    ]
  },
  \"alpha\": {
    \"y\": 2,
    \"x\": 1
  }
}
";
        std::fs::write(&file, original).unwrap();
        let exe = Path::new("C:/Apps/alero-cli.exe");
        manage(Action::Install { stop: true }, Some(file.clone()), exe).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let at = |k: &str| text.find(&format!("\"{k}\"")).unwrap();
        assert!(at("zeta") < at("model") && at("model") < at("hooks") && at("hooks") < at("alpha") && text.find("\"y\"").unwrap() < text.find("\"x\"").unwrap(), "{text}");
        assert!(text.ends_with("\"x\": 1
  }
}
"));
        manage(Action::Uninstall, Some(file.clone()), exe).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), original, "install and uninstall leave the very same text");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_linked_settings_file_is_written_where_it_lives_and_the_link_stays() {
        let dir = std::env::temp_dir().join(format!("alero-cli-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("real")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let (real, link) = (dir.join("real").join("settings.json"), dir.join("home").join("settings.json"));
        std::fs::write(&real, "{\"theme\": \"dark\"}").unwrap();
        #[cfg(windows)]
        let made = std::os::windows::fs::symlink_file(&real, &link);
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&real, &link);
        if made.is_err() {
            eprintln!("no symlinks here: skipped");
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        manage(Action::Install { stop: true }, Some(link.clone()), Path::new("C:/Apps/alero-cli.exe")).unwrap();
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink(), "the link is still a link");
        assert!(std::fs::read_to_string(&real).unwrap().contains("claude-hook"), "the target holds the hooks");
        assert!(dir.join("real").join("settings.json.alero-bak").exists() && !dir.join("home").join("settings.json.alero-bak").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_config_dir_wins_over_the_home_folder() {
        let o = |s: &str| Some(std::ffi::OsString::from(s));
        assert_eq!(settings_in(o("/cfg"), o("/home/a")).unwrap(), Path::new("/cfg").join("settings.json"));
        assert_eq!(settings_in(None, o("/home/a")).unwrap(), Path::new("/home/a").join(".claude").join("settings.json"));
        assert!(settings_in(None, None).is_err());
    }

    /// A stand-in for the daemon: checks the token, reads the command and answers with `reply` (None: hangs up).
    fn stub(reply: Option<&'static str>) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("alero-cli-stub-{}-{:?}", std::process::id(), reply.map(str::len)));
        std::fs::create_dir_all(&dir).unwrap();
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        std::fs::write(dir.join(pb_core::ipc::IPC_FILE), json!({"port": l.local_addr().unwrap().port(), "token": "tok"}).to_string()).unwrap();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), "tok");
            line.clear();
            r.read_line(&mut line).unwrap();
            assert!(line.contains("\"cmd\":\"Claude\"") && line.contains("PermissionRequest"), "{line}");
            if let Some(re) = reply {
                s.write_all(format!("{re}\n").as_bytes()).unwrap();
            }
        });
        dir
    }

    const HOOK: &str = r#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","cwd":"/p","tool_input":{"command":"ls"}}"#;

    #[test]
    fn the_bridge_prints_what_the_person_chose_and_nothing_otherwise() {
        let w = Duration::from_secs(5);
        let allow = hook(&stub(Some(r#"{"Ok":{"answer":"Allow"}}"#)), HOOK, w).unwrap();
        assert_eq!(allow["hookSpecificOutput"]["decision"]["behavior"], "allow");
        let deny = hook(&stub(Some(r#"{"Ok":{"answer":"Deny"}}"#)), HOOK, w).unwrap();
        assert_eq!(deny["hookSpecificOutput"]["decision"]["behavior"], "deny");
        // Every other way it can go: the terminal asks.
        assert!(hook(&stub(Some(r#"{"Ok":{"answer":"Pass"}}"#)), HOOK, w).is_none());
        assert!(hook(&stub(Some(r#"{"Err":"no"}"#)), HOOK, w).is_none());
        assert!(hook(&stub(Some(r#"{"Ok":"garbage"}"#)), HOOK, w).is_none());
        assert!(hook(&stub(None), HOOK, w).is_none(), "daemon hung up");
        assert!(hook(&std::env::temp_dir().join("alero-cli-nobody-home"), HOOK, w).is_none(), "Alero not running");
        assert!(hook(&stub(Some("{}")), "not json", w).is_none());
        assert!(hook(&stub(Some("{}")), r#"{"hook_event_name":"SessionStart"}"#, w).is_none(), "an event it does not handle never reaches the daemon");
    }

    #[test]
    fn a_daemon_that_never_answers_is_not_waited_for_forever() {
        let dir = std::env::temp_dir().join(format!("alero-cli-silent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        std::fs::write(dir.join(pb_core::ipc::IPC_FILE), json!({"port": l.local_addr().unwrap().port(), "token": "tok"}).to_string()).unwrap();
        let held = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            std::thread::sleep(Duration::from_secs(2));
            drop(s);
        });
        let t = std::time::Instant::now();
        assert!(hook(&dir, HOOK, Duration::from_millis(300)).is_none());
        assert!(t.elapsed() < Duration::from_secs(2));
        held.join().unwrap();
    }
}

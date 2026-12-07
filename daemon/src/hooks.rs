//! User hooks: scripts in `<data>/hooks/` the daemon runs on events. Nothing runs unless the user created the file.
//! Text from other devices (sender name, file names) only travels as arguments, never inside a command line string.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(60);

/// Extensions tried in order. On Linux the bare name (an executable file) comes last.
#[cfg(windows)]
const EXTS: &[&str] = &["ps1", "cmd", "bat", "exe"];
#[cfg(not(windows))]
const EXTS: &[&str] = &["sh", ""];

/// `<dir>/<name>.<ext>` for the first extension that exists as a file.
pub fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    EXTS.iter().map(|e| if e.is_empty() { dir.join(name) } else { dir.join(format!("{name}.{e}")) }).find(|p| p.is_file())
}

/// The command that runs `script` with `args` (no shell string: each argument stays one argument).
pub fn command(script: &Path, args: &[String]) -> Command {
    let ext = script.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let mut c = match ext.as_str() {
        "ps1" => {
            let mut c = Command::new(if cfg!(windows) { crate::sys::system_program(crate::sys::POWERSHELL) } else { "powershell.exe".into() });
            c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(script);
            c
        }
        "sh" => {
            let mut c = Command::new("sh");
            c.arg(script);
            c
        }
        _ => Command::new(script),
    };
    if ext == "ps1" {
        // After -File, PowerShell binds "-Name:value" as a parameter: a peer's name must not start like one.
        let dash = |ch: char| ch.is_whitespace() || matches!(ch, '-' | '\u{2013}' | '\u{2014}' | '\u{2015}');
        c.args(args.iter().map(|a| a.trim_start_matches(dash)));
    } else {
        c.args(args);
    }
    c
}

/// Runs the hook `name` if the user made one: detached from the caller, killed after a minute, failures logged
/// to `<data>/hooks.log`.
pub fn run(data: &Path, name: &'static str, args: Vec<String>) {
    let dir = data.join("hooks");
    let Some(script) = find(&dir, name) else { return };
    let data = data.to_path_buf();
    let _ = std::thread::Builder::new().name("hook".into()).spawn(move || {
        let mut c = command(&script, &args);
        c.current_dir(&dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // CREATE_NO_WINDOW
        let result = c.spawn().map_err(|e| format!("could not start: {e}")).and_then(|mut child| {
            let t0 = Instant::now();
            loop {
                match child.try_wait() {
                    Ok(Some(s)) if s.success() => return Ok(()),
                    Ok(Some(s)) => return Err(format!("exited with {s}")),
                    Ok(None) if t0.elapsed() > TIMEOUT => {
                        let _ = child.kill();
                        return Err("killed after 60 s".into());
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(200)),
                    Err(e) => return Err(e.to_string()),
                }
            }
        });
        if let Err(e) = result {
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data.join("hooks.log")) {
                let _ = writeln!(f, "{name} ({}): {e}", script.display());
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_existing_scripts() {
        let d = std::env::temp_dir().join(format!("alero-hooks-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(find(&d, "on-file-received"), None);
        let ext = EXTS[0];
        let f = d.join(format!("on-file-received.{ext}"));
        std::fs::write(&f, "").unwrap();
        assert_eq!(find(&d, "on-file-received"), Some(f));
        assert_eq!(find(&d, "on-other"), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn arguments_stay_separate() {
        let evil = "a b\"; rm -rf ~ #".to_string();
        let args = vec!["C:\\x y\\f.txt".to_string(), evil.clone()];
        let c = command(Path::new("h/on-file-received.ps1"), &args);
        assert!(Path::new(c.get_program()).ends_with("powershell.exe"));
        assert!(!cfg!(windows) || Path::new(c.get_program()).is_absolute());
        let got: Vec<_> = c.get_args().map(|a| a.to_string_lossy().to_string()).collect();
        assert_eq!(&got[got.len() - 2..], &args[..]);
        assert!(got.contains(&"-File".to_string()));
        let c = command(Path::new("h/on-file-received.sh"), &args);
        assert_eq!(c.get_program(), "sh");
        let c = command(Path::new("h/on-file-received"), &args);
        assert_eq!(c.get_program(), "h/on-file-received");
        assert_eq!(c.get_args().last().unwrap(), evil.as_str());
    }

    #[test]
    fn a_name_cannot_pose_as_a_powershell_parameter() {
        for name in [r"-Path:C:\x", r"- -Path:C:\x", "\u{2013}Path:C:\\x", " \u{2014}\u{2015}Path:C:\\x"] {
            let c = command(Path::new("h/x.ps1"), &[name.to_string()]);
            assert_eq!(c.get_args().last().unwrap(), r"Path:C:\x", "{name}");
            let c = command(Path::new("h/x.sh"), &[name.to_string()]);
            assert_eq!(c.get_args().last().unwrap(), name);
        }
    }
}

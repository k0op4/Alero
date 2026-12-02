//! The short cues of a transfer that ended (tools/make-sounds.py). Played here, not by the window, so they are heard
//! whether one is open or not. `sounds` in `settings.json` (Ajustes › Sonidos) turns them off.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cue {
    Sent,
    Received,
    Failed,
}

impl Cue {
    fn wav(self) -> &'static [u8] {
        match self {
            Cue::Sent => include_bytes!("../../app/android/app/src/main/res/raw/cue_sent.wav"),
            Cue::Received => include_bytes!("../../app/android/app/src/main/res/raw/cue_received.wav"),
            Cue::Failed => include_bytes!("../../app/android/app/src/main/res/raw/cue_failed.wav"),
        }
    }
}

/// Files a phone took from this computer by itself (explorer, screenshot): nobody here is waiting for them.
// shortcut: never forgotten, about 100 bytes each; bound it if phones start taking files by the thousand.
static TAKEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub fn taken(id: String) {
    TAKEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(id);
}

pub fn is_taken(id: &str) -> bool {
    TAKEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|t| t.contains(id))
}

/// On unless the settings say otherwise (no file, or an unreadable one, says nothing).
fn enabled(data: &Path) -> bool {
    std::fs::read_to_string(data.join("settings.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .is_none_or(|v| v["sounds"] != false)
}

pub fn play(cue: Cue, data: &Path) {
    if enabled(data) {
        out(cue);
    }
}

#[cfg(windows)]
fn out(cue: Cue) {
    use windows::core::PCWSTR;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_SYSTEM};
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
    // SAFETY: with SND_MEMORY the pointer is the WAV itself, which is static and outlives the asynchronous play.
    unsafe {
        // Not over a game, a film or a presentation.
        if SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE) {
            return;
        }
        // SND_SYSTEM: it follows "System sounds" in the volume mixer.
        let _ = PlaySoundW(PCWSTR(cue.wav().as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT | SND_SYSTEM);
    }
}

#[cfg(target_os = "linux")]
fn out(cue: Cue) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    // ALSA's player reads the WAV from stdin, also under PipeWire and PulseAudio; theirs do not all do.
    let Some(player) = ["aplay", "paplay"].into_iter().find_map(crate::platform::which) else { return };
    let _ = std::thread::Builder::new().name("cue".into()).spawn(move || {
        let Ok(mut c) = Command::new(player).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return };
        if let Some(mut i) = c.stdin.take() {
            let _ = i.write_all(cue.wav());
        }
        let _ = c.wait();
    });
}

#[cfg(not(any(windows, target_os = "linux")))]
fn out(_: Cue) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cues_are_waves_and_only_an_explicit_no_silences_them() {
        for c in [Cue::Sent, Cue::Received, Cue::Failed] {
            assert_eq!((&c.wav()[..4], &c.wav()[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
        }
        let dir = std::env::temp_dir().join(format!("alero-cue-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        assert!(enabled(&dir));
        for (text, on) in [("{}", true), ("{oops", true), (r#"{"sounds":true}"#, true), (r#"{"sounds":false}"#, false)] {
            std::fs::write(&file, text).unwrap();
            assert_eq!(enabled(&dir), on, "{text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

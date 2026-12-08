//! Alero Island settings. The Flutter window writes `island.json` in the data dir; the daemon re-reads it when the
//! file changes, so a switch in Ajustes takes effect at once without restarting anything.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

pub const FILE: &str = "island.json";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Modules {
    pub player: bool,
    pub send: bool,
    pub incoming: bool,
    pub notifications: bool,
    pub call: bool,
    pub clipboard: bool,
    pub controls: bool,
    pub status: bool,
    /// A paired device connecting or disconnecting.
    pub link: bool,
    /// This computer's own activity: downloads in its Downloads folder, and its controls.
    pub pc: bool,
    /// Claude Code and Codex at work, in the closed island.
    pub agents: bool,
    /// Claude Code's permission requests and questions answered from the island (see `alero-cli claude install`).
    pub claude: bool,
}

impl Default for Modules {
    fn default() -> Self {
        Self { player: true, send: true, incoming: true, notifications: true, call: true, clipboard: true, controls: true, status: true, link: true, pc: true, agents: true, claude: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct IslandConfig {
    pub enabled: bool,
    /// -1: the monitor under the pointer, 0: the primary one, n: the n-th monitor of the system's list.
    /// Stored as `screen`: the old `monitor` key defaulted to -1, so renaming moves every install to the primary.
    #[serde(rename = "screen")]
    pub monitor: i32,
    pub hide_fullscreen: bool,
    /// "notch" (hangs from the edge), "peek" (a thin line: what lives in it shows only under the pointer) or "dock"
    /// (a pill floating just below the edge).
    pub form: String,
    /// "always", "smart" (steps aside while a window is under it) or "auto" (only when something happens or the
    /// pointer calls it).
    pub behavior: String,
    /// Windows' own notifications in the island, and Win+A (quick settings) opening it (Windows).
    pub win_notifs: bool,
    pub win_a: bool,
    /// This computer's controls shown, in order, comma separated (`PC_CONTROLS` in ui.rs).
    #[serde(rename = "pc_tiles")]
    pub pc_controls: String,
    /// Width of the trigger zone on the top edge, in px (100..400).
    pub zone_width: u32,
    pub open_delay_ms: u32,
    pub close_delay_ms: u32,
    /// Horizontal shift from the centre of the monitor, in px (-300..300).
    pub offset_x: i32,
    /// "ctrl+alt+i": opens the island without the mouse (Windows). Empty: none.
    pub hotkey: String,
    /// Size of everything, in percent (75..150).
    pub scale: u32,
    /// "normal" (iPhone-like spring with a little bounce), "soft" (less bounce) or "off".
    pub animation: String,
    pub respect_reduce_motion: bool,
    /// Background, "#RRGGBB". Pure black (OLED) by default.
    pub color: String,
    /// Progress bars, active toggles and badges, "#RRGGBB". White by default, Alero's monochrome accent.
    pub accent: String,
    pub modules: Modules,
    /// Phone controls shown, in order, comma separated: dnd, torch, find, ringer, wifi, bt, rotate, lock
    /// (the last four need adb).
    pub controls: String,
    pub auto_expand: bool,
    pub event_secs: u32,
    pub sound: bool,
    /// Seconds a Claude Code request waits for an answer before the terminal asks instead (10..300).
    pub claude_secs: u32,
    /// A sound when Claude Code asks.
    pub claude_sound: bool,
}

impl Default for IslandConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            monitor: 0,
            hide_fullscreen: true,
            form: "notch".into(),
            behavior: "always".into(),
            win_notifs: true,
            win_a: false,
            pc_controls: super::ui::PC_DEFAULT.into(),
            zone_width: 220,
            open_delay_ms: 120,
            close_delay_ms: 450,
            offset_x: 0,
            hotkey: String::new(),
            scale: 100,
            animation: "normal".into(),
            respect_reduce_motion: true,
            color: "#000000".into(),
            accent: "#FFFFFF".into(),
            modules: Modules::default(),
            controls: "dnd,torch,find,ringer,wifi,bt,rotate,lock".into(),
            auto_expand: true,
            event_secs: 6,
            sound: false,
            claude_secs: 45,
            claude_sound: false,
        }
    }
}

impl IslandConfig {
    /// Brings every field inside the range the UI offers, so a hand-edited file cannot break the layout.
    pub fn clamped(mut self) -> Self {
        self.zone_width = self.zone_width.clamp(100, 400);
        self.open_delay_ms = self.open_delay_ms.min(500);
        self.close_delay_ms = self.close_delay_ms.min(1000);
        self.offset_x = self.offset_x.clamp(-300, 300);
        self.scale = self.scale.clamp(75, 150);
        self.event_secs = self.event_secs.clamp(3, 15);
        self.claude_secs = self.claude_secs.clamp(10, 300);
        if !matches!(self.animation.as_str(), "normal" | "soft" | "off") {
            self.animation = "normal".into();
        }
        if !matches!(self.form.as_str(), "notch" | "peek" | "dock") {
            self.form = "notch".into();
        }
        if !matches!(self.behavior.as_str(), "always" | "smart" | "auto") {
            self.behavior = "always".into();
        }
        if parse_hex(&self.color).is_none() {
            self.color = "#000000".into();
        }
        if parse_hex(&self.accent).is_none() {
            self.accent = "#FFFFFF".into();
        }
        self
    }

    pub fn background(&self) -> [u8; 3] {
        parse_hex(&self.color).unwrap_or([0, 0, 0])
    }

    pub fn accent_rgb(&self) -> [u8; 3] {
        parse_hex(&self.accent).unwrap_or([255, 255, 255])
    }
}

/// "#RRGGBB" (the "#" is optional).
pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Relative luminance in 0..1 (sRGB, no gamma: enough to pick light or dark text).
pub fn luma(c: [u8; 3]) -> f32 {
    (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0
}

/// The settings file, re-read only when it changed.
pub struct Watcher {
    path: PathBuf,
    seen: Option<SystemTime>,
    pub current: IslandConfig,
}

impl Watcher {
    pub fn new(data: &Path) -> Self {
        let mut w = Self { path: data.join(FILE), seen: None, current: IslandConfig::default() };
        w.poll();
        w
    }

    /// True when the settings changed.
    pub fn poll(&mut self) -> bool {
        let mtime = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        if mtime == self.seen {
            return false;
        }
        self.seen = mtime;
        let next = match mtime {
            // The file was deleted: back to the defaults.
            None => IslandConfig::default(),
            Some(_) => match std::fs::read_to_string(&self.path).ok().and_then(|t| serde_json::from_str::<IslandConfig>(&t).ok()) {
                Some(c) => c.clamped(),
                // Half-written or invalid: keep what we had and look again at the next change.
                None => return false,
            },
        };
        let changed = next != self.current;
        self.current = next;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_file_gives_the_defaults() {
        let c: IslandConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(c, IslandConfig::default());
        assert_eq!(c.background(), [0, 0, 0]);
    }

    #[test]
    fn the_old_pointer_default_moves_to_the_primary_screen() {
        let old: IslandConfig = serde_json::from_str(r#"{"monitor":-1}"#).unwrap();
        assert_eq!(old.monitor, 0);
        let chosen: IslandConfig = serde_json::from_str(r#"{"screen":-1}"#).unwrap();
        assert_eq!(chosen.monitor, -1);
    }

    #[test]
    fn partial_files_keep_the_other_defaults() {
        let c: IslandConfig = serde_json::from_str(r##"{"scale":120,"modules":{"clipboard":false},"color":"#101820"}"##).unwrap();
        assert_eq!(c.scale, 120);
        assert!(!c.modules.clipboard && c.modules.player);
        assert_eq!(c.background(), [0x10, 0x18, 0x20]);
    }

    #[test]
    fn out_of_range_values_are_pulled_back() {
        let c: IslandConfig = serde_json::from_str(r##"{"scale":900,"zone_width":1,"form":"blob","behavior":"?","animation":"wild","color":"nope","event_secs":0}"##).unwrap();
        let c = c.clamped();
        assert_eq!((c.scale, c.zone_width, c.event_secs), (150, 100, 3));
        assert_eq!(c.animation, "normal");
        assert_eq!((c.form.as_str(), c.behavior.as_str()), ("notch", "always"));
        assert_eq!(c.color, "#000000");
    }

    #[test]
    fn claude_settings_default_on_with_a_wait_and_old_files_still_load() {
        let old: IslandConfig = serde_json::from_str(r#"{"modules":{"agents":false}}"#).unwrap();
        assert!(old.modules.claude && !old.modules.agents);
        assert_eq!((old.claude_secs, old.claude_sound), (45, false));
        let c: IslandConfig = serde_json::from_str(r#"{"claude_secs":5000}"#).unwrap();
        assert_eq!(c.clamped().claude_secs, 300);
        let c: IslandConfig = serde_json::from_str(r#"{"claude_secs":1}"#).unwrap();
        assert_eq!(c.clamped().claude_secs, 10);
    }

    #[test]
    fn hex_parsing() {
        assert_eq!(parse_hex("#FF8000"), Some([255, 128, 0]));
        assert_eq!(parse_hex("ff8000"), Some([255, 128, 0]));
        assert_eq!(parse_hex("#fff"), None);
        assert_eq!(parse_hex("#ggggggg"), None);
    }

    #[test]
    fn watcher_reloads_only_on_change() {
        let dir = std::env::temp_dir().join(format!("alero-island-cfg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _ = std::fs::remove_file(dir.join(FILE));
        let mut w = Watcher::new(&dir);
        assert!(w.current.enabled);
        assert!(!w.poll());
        std::fs::write(dir.join(FILE), r#"{"enabled":false}"#).unwrap();
        assert!(w.poll());
        assert!(!w.current.enabled);
        assert!(!w.poll());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

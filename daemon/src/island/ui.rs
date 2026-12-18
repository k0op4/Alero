//! The island itself: what it shows, how it opens and closes, and how it moves.
//!
//! Nothing here touches the operating system. A host (Windows or X11) feeds it the pointer, the engine's events and
//! the passing of time, asks for a frame, and executes the commands it returns. That keeps the whole behaviour
//! testable and the platform code small.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use serde_json::{json, Value};
use tiny_skia::Pixmap;

use super::config::{luma, IslandConfig};
use super::airdrop::{self, AirDrop};
use super::link::{Alert, LinkAlerts};
use super::gfx::{color, icon, icon_filled, mix, Canvas, Fonts, Icon, Image, Rgb, Weight, R};
use super::model::{Model, Notice, Notif, XState, WIN};
use crate::batch::Batch;
use super::motion::{Motion, Spring, Style};
use super::mosaic::{self, Mosaic};
use super::pc::{Agent, Work};
use super::stats::Stats;
use super::tools::{self, Focus};
use super::winctl::{PcState, WinNotif};
use crate::lang::t;

mod ask;

/// Logical size of the drawing surface (the window is this big times the scale). The largest screen plus the
/// room the spring overshoots into.
/// Wide enough for the player with lyrics (660) and its spring; the window is cut to the island while it is drawn,
/// so the width costs nothing when the island is smaller.
pub const CANVAS_W: f32 = 720.0;
pub const CANVAS_H: f32 = 446.0;
const PAD: f32 = 18.0;
/// The notch at rest: a slim tab on the top edge that says where the island is.
const PEEK: (f32, f32) = (132.0, 6.0);
const DOCK: (f32, f32) = (112.0, 28.0);
const MAX_RADIUS: f32 = 32.0;
/// How far below the edge the island floats as a dock.
const DOCK_GAP: f32 = 8.0;
/// The notch with the focus timer in it.
const FOCUS: (f32, f32) = (124.0, 34.0);
/// Notifications on screen at once; the wheel shows the rest.
const NOTIF_ROWS: usize = 4;
/// How long a device alert stays open, in seconds.
const LINK_SECS: f32 = 2.8;
/// `note_age` once the entrance of a device alert has finished.
const NOTE_AGE_DONE: f32 = 1.5;
/// The notch while something lives in it (music, charging): the iPhone's compact island.
const LIVE: (f32, f32) = (320.0, 40.0);
/// The notch when an agent has been at work a while: just its creature and dots, out of the way.
const MINI: (f32, f32) = (84.0, 34.0);
/// How long the agent's full line shows when it starts, and after the pointer leaves it, in seconds.
const AGENT_FULL: f64 = 6.0;
const AGENT_PEEK: f64 = 2.0;
/// Logical size of the window while the island is closed: the widest closed notch (LIVE swollen under the pointer),
/// its ears and room for the spring's overshoot. See `rest_box`.
const REST_BOX: (f32, f32) = (620.0, 84.0);

/// What the closed island shows, like the iPhone's Dynamic Island.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Live {
    /// The phone was just plugged in (for a few seconds): its battery level.
    Charging(i32),
    /// Something started playing, or the song changed (for a few seconds).
    Media,
    /// Lyrics are on: the line being sung, for as long as it plays.
    Lyric,
    /// A call on the phone: who, and how long it has lasted (the card folds into this once answered).
    Call,
    /// The call just ended (for a moment): how long it lasted in seconds, -1 if it was never answered.
    CallEnded(i64),
    /// Several files are on their way to or from a phone: the progress of all of them.
    Xfer,
    /// Claude Code or Codex is working on this computer.
    Agent(Agent),
    /// It just stopped (for a moment).
    AgentDone(Agent),
    /// The focus timer: just started, or about to end.
    Focus,
    /// It ended (for a moment): the work (true) or its break.
    FocusEnd(bool),
}

/// How long after its last file ended a group still shows in the closed island (its tick).
const LINGER: f64 = 2.2;
const DANGER: Rgb = [255, 69, 58];
const SUCCESS: Rgb = [48, 209, 88];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Player,
    Files,
    Notifs,
    Clipboard,
    Controls,
    /// This computer's other tabs: how it is doing, and the calendar with the focus timer (see `TABS`).
    Status,
    Calendar,
}

#[derive(Clone, PartialEq, Debug)]
pub enum View {
    Page(Page),
    Call,
    Offer,
    Transfer(String),
    Note,
    Drop,
    /// Claude Code asks for a permission or an answer (see `ask`).
    Ask,
}

impl View {
    fn rank(&self) -> u8 {
        match self {
            View::Call => 5,
            View::Offer | View::Ask => 4,
            View::Drop => 3,
            View::Transfer(_) | View::Note => 2,
            View::Page(_) => 1,
        }
    }
}

/// Where a click lands. Some carry the value to apply.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Go(Page),
    OpenApp,
    PcMedia(&'static str),
    PhoneMedia(&'static str),
    Source,
    Accept(String),
    Decline(String),
    Cancel(String),
    Call(&'static str),
    Toggle(&'static str),
    Ringer,
    Volume,
    CopyClip(usize),
    SendClip,
    Dismiss(String),
    Device,
    /// A control that needs adb: "wifi", "bt", "rotate", "lock" or "hotspot".
    Adb(&'static str),
    /// Ringer silent, or back to normal.
    Mute,
    /// A phone control only the app can run (camera, screen, screenshot): it does it as its own button does.
    App(&'static str),
    /// The player's progress bar: drag to move through the song.
    Seek,
    /// The player's volume: the speaker button stretches into a slider.
    VolButton,
    PlayerVolume,
    /// Lyrics on or off (music apps only).
    Lyrics,
    /// A notification row: tap marks it read, a drag to the right dismisses it.
    NotifRow(String),
    NotifRead(String),
    NotifReply(String),
    QuickReply(String, usize),
    SendReply(String),
    /// A received photo (transfer id): open, show in its folder, discard.
    OpenFile(String),
    ShowFile(String),
    Discard(String),
    /// A control of this computer: "mic" or "mute" (toggles), "lock", "sleep", "shot".
    Pc(&'static str),
    /// The computer's volume slider on the controls page.
    PcVol,
    /// The controls page's "This computer | Phone" switch.
    ControlsSource,
    /// One of this computer's tabs.
    Tab(Page),
    /// This computer's "wifi", "bt" or "night" (toggles), "settings" or "sync".
    PcTool(&'static str),
    /// The screen's brightness slider.
    PcBright,
    /// Windows' notification centre's "clear all", for both devices.
    NotifClear,
    /// Windows' own centre, where Alero may not read it.
    NotifCenter,
    /// The calendar, so many months further (0: back to today).
    Month(i32),
    /// The focus timer: start or pause, start over, next stretch, minutes.
    FocusToggle,
    FocusReset,
    FocusSkip,
    FocusSet(u32),
    /// Claude Code's card: allow, allow and remember, deny, answer in the terminal, pick an option, send the picks.
    AskAllow,
    AskAlways,
    AskDeny,
    AskTerminal,
    AskPick(usize),
    AskSend,
}

/// What the host has to carry out (the island has no engine of its own).
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    OpenApp,
    PcMedia(&'static str),
    PhoneMedia(&'static str),
    Respond { id: String, accept: bool },
    Cancel(String),
    CallAction(&'static str),
    Phone { what: &'static str, body: Value },
    CopyText(String),
    SendClipboard,
    SendFiles(Vec<PathBuf>),
    Beep,
    Adb { what: &'static str, on: bool },
    /// Asks the phone what it is playing (its answer is a `pb.x.media.state`).
    AskMedia,
    /// Runs one of the app's phone controls ("camBack", "camFront", "screen", "shot") on the target phone.
    App(&'static str),
    PcSeek(i64),
    PhoneSeek(i64),
    PcVolume(f32),
    /// Reads the computer's volume (answered with [`Island::set_pc_volume`]).
    AskPcVolume,
    /// Synced lyrics for a song (answered with [`Island::set_lyrics`]).
    Lyrics { key: String, title: String, artist: String, duration_ms: i64 },
    /// Remembers lyrics on or off.
    SaveLyrics(bool),
    /// `peer` is the phone the notification came from, never just the selected one (None: it is gone).
    NotifRead { key: String, peer: Option<String> },
    NotifReply { key: String, peer: Option<String>, text: String },
    /// The window takes the keyboard (a reply is being written) or gives it back.
    Keyboard(bool),
    /// Decode a received photo's preview (answered with [`Island::set_thumb`]).
    Thumb { id: String, path: PathBuf },
    /// A preview for a tile of a group: the file received (its saved path), or None for one being sent (the engine knows it).
    BatchThumb { id: String, path: Option<PathBuf> },
    /// A received file: open it with its app, show it in its folder, or delete the computer's copy.
    OpenFile(PathBuf),
    ShowFile(PathBuf),
    Discard(PathBuf),
    /// Mutes or unmutes this computer's microphone (`mic`) or output.
    PcMute { mic: bool, on: bool },
    /// "lock" or "sleep" this computer.
    PcPower(&'static str),
    /// A full-screen capture of this computer into Downloads/Alero.
    PcShot,
    /// The end of a focus stretch is heard.
    Chime,
    /// Reads this computer's radios, night light and brightness (answered with [`Island::set_pc_state`]).
    AskPc,
    /// Switches "wifi", "bt" or "night".
    PcSet(&'static str, bool),
    PcBrightness(f32),
    /// Opens a page of Windows' Settings ("" is its front page).
    PcSettings(&'static str),
    /// Looks for the paired devices again.
    Sync,
    /// A Windows notification: dismiss it, all of them, or open its app.
    WinDismiss(u32),
    WinClear,
    WinOpen(String),
    /// Windows' own notification centre.
    WinCenter,
}

/// Quick answers offered under a chat notification.
const QUICK: [(&str, &str); 3] = [("Ok", "Ok"), ("Ahora no puedo", "Can't talk now"), ("Te escribo luego", "I'll text you later")];

/// Keys the reply field understands (characters come as text).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Back,
    Enter,
    Escape,
}

/// A control tile switching on or off: its colour grows from (or shrinks to) the point that was touched.
#[derive(Clone, Copy)]
struct TileFx {
    v: Spring,
    o: (f32, f32),
    /// Seconds since the switch (the icon's small jump).
    age: f32,
}

/// Animation and interaction state the drawing reads. Kept apart from the model: none of it is data.
struct Ui {
    lyrics_on: bool,
    /// Song key and its lines (None: none found). Absent while asking.
    lyrics: Option<(String, Option<crate::lyrics::Lines>)>,
    lyrics_asked: String,
    /// The line shown, the one before it, and how far the change has gone (0..1).
    lyric_idx: Option<usize>,
    lyric_prev: String,
    lyric_t: f32,
    /// The lyrics list scrolls to the current line, in lines.
    lyric_scroll: Spring,
    /// How much of the cover's colours the island wears (0: the settings' colours).
    theme_t: f32,
    theme: Option<(String, [Rgb; 3])>,
    vol: Spring,
    vol_until: f64,
    pc_volume: Option<f32>,
    /// The controls page shows this computer's controls (when a phone is connected too; without one it always does).
    controls_pc: bool,
    /// Whether this computer's output / microphone is muted (None: not known yet).
    pc_out_muted: Option<bool>,
    pc_mic_muted: Option<bool>,
    /// The computer's audio state was asked for this visit to its controls.
    pc_asked: bool,
    /// This computer's radios, night light and brightness (None: not read yet).
    pc: Option<PcState>,
    stats: Stats,
    /// The tab that opens with this computer's controls: the last one used.
    tab: Page,
    /// Clock time until which the wheel changes no other tab: a touchpad sends many notches.
    tab_until: f64,
    /// Windows does not let Alero read its notifications.
    win_denied: bool,
    /// Windows notifications dismissed here: a list read just before must not bring them back.
    win_gone: HashSet<u32>,
    /// The first notification on screen (the wheel moves it), with what is left of a notch.
    notif_top: usize,
    notif_acc: f32,
    /// Months from today's that the calendar shows.
    month: i32,
    seek: Option<f32>,
    tiles: HashMap<&'static str, TileFx>,
    read: HashSet<String>,
    /// Notifications on their way out (0..1), and where each row is (they glide when one leaves).
    gone: HashMap<String, f32>,
    rows: HashMap<String, Spring>,
    replying: Option<String>,
    /// The sender when the field opened: another phone can take the row over with the same key.
    reply_peer: Option<String>,
    reply_text: String,
    replied: HashMap<String, String>,
    /// A row being dragged: its key, where the drag started and how far it went.
    swipe: Option<(String, f32, f32)>,
    swipe_back: HashMap<String, Spring>,
    /// A file carried towards the island (0..1, from the distance), and the landing after a drop.
    near: Spring,
    land: Option<f32>,
    /// Seconds the landing has held its last frame, waiting for the card.
    land_held: f32,
    after_land: Option<(View, Option<f32>)>,
    squash: Spring,
    air: AirDrop,
    air_thumb: Option<Image>,
    /// File names waiting for TransferStarted, and the progress of each transfer in this drop.
    air_pending: Vec<String>,
    air_files: HashMap<String, f32>,
    /// Several files were dropped: once they fly in, the card turns into the group's mosaic (0..1, the fade).
    air_many: bool,
    air_xf: f32,
    /// The mosaic card drawn on its own while it fades in over the airdrop card (made when needed, freed after).
    scratch: Option<Canvas>,
    /// The tiles of the group on screen (or in the closed island), with their previews.
    mosaic: Mosaic,
    /// Seconds since a device alert was shown (the stagger of its icon, badge and text); NOTE_AGE_DONE: finished.
    note_age: f32,
    /// How much of the compact island's content shows (0..1), and the last thing it showed: it fades out with it.
    live_a: f32,
    live_last: Option<Live>,
    /// The second thing going on, in its own bubble beside the notch (Dynamic Island style): how much shows, and what.
    second_a: f32,
    second_last: Option<Live>,
    /// 0 = the agent's full line, 1 = the minimal notch (eased).
    agent_min: f32,
}

impl Ui {
    fn new() -> Self {
        Self {
            lyrics_on: false,
            lyrics: None,
            lyrics_asked: String::new(),
            lyric_idx: None,
            lyric_prev: String::new(),
            lyric_t: 1.0,
            lyric_scroll: Spring::new(0.0, 0.55, 1.0),
            theme_t: 0.0,
            theme: None,
            vol: Spring::new(0.0, 0.5, 0.72),
            vol_until: 0.0,
            pc_volume: None,
            controls_pc: false,
            pc_out_muted: None,
            pc_mic_muted: None,
            pc_asked: false,
            pc: None,
            stats: Stats::default(),
            tab: Page::Controls,
            tab_until: 0.0,
            win_denied: false,
            win_gone: HashSet::new(),
            notif_top: 0,
            notif_acc: 0.0,
            month: 0,
            seek: None,
            tiles: HashMap::new(),
            read: HashSet::new(),
            gone: HashMap::new(),
            rows: HashMap::new(),
            replying: None,
            reply_peer: None,
            reply_text: String::new(),
            replied: HashMap::new(),
            swipe: None,
            swipe_back: HashMap::new(),
            near: Spring::new(0.0, 0.35, 1.0),
            land: None,
            land_held: 0.0,
            after_land: None,
            squash: Spring::new(1.0, 0.40, 0.42),
            air: AirDrop::new(),
            air_thumb: None,
            air_pending: Vec::new(),
            air_files: HashMap::new(),
            air_many: false,
            air_xf: 0.0,
            scratch: None,
            mosaic: Mosaic::default(),
            note_age: NOTE_AGE_DONE,
            live_a: 0.0,
            live_last: None,
            second_a: 0.0,
            second_last: None,
            agent_min: 0.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Closed,
    Open,
    Closing,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Reason {
    Hover,
    /// Opened by an event: closes after this many seconds unless the pointer is on it. None: stays until resolved.
    Event(Option<f32>),
    Drag,
    Key,
}

/// A line of text with an icon, shown by [`View::Note`].
#[derive(Clone, Debug, Default)]
pub struct Note {
    pub icon: Option<Icon>,
    pub title: String,
    pub text: String,
    pub good: bool,
    /// Width that fits the text (set when shown); 0: the default.
    pub w: f32,
    /// The app's own icon (a notification), drawn instead of [`Note::icon`].
    pub img: Option<Image>,
    /// A device alert: Some(true) connected, Some(false) disconnected. Draws the status badge and the staggered entrance.
    pub badge: Option<bool>,
    /// The sender's picture (a chat): drawn round, with `img` (the app) on its corner.
    pub avatar: Option<Image>,
    /// A phone notification: going to it opens the island on the notifications at once.
    pub notif: bool,
}

pub struct Hit {
    r: R,
    act: Act,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drag {
    Enter,
    Over,
    Leave,
}

pub struct Status {
    pub visible: bool,
    pub animating: bool,
}

pub struct Island {
    pub cfg: IslandConfig,
    pub model: Model,
    motion: Motion,
    fonts: Fonts,
    phase: Phase,
    reason: Reason,
    shown: View,
    want: View,
    swap: bool,
    note: Note,
    /// The notification the note shows, when it shows one.
    note_key: Option<String>,
    w: Spring,
    h: Spring,
    content: Spring,
    content_wait: f32,
    pointer: Option<(f32, f32)>,
    pressed: Option<usize>,
    hits: Vec<Hit>,
    hot: bool,
    /// The pointer came to the second bubble, not to the notch: hovering opens what the bubble shows.
    aim_second: bool,
    hot_for: f32,
    away_for: f32,
    armed_for: f32,
    drag_active: bool,
    drag_over: bool,
    life: f32,
    last_slider: f64,
    /// Last volume value held back by the slider throttle: it is sent when the button is released.
    slide_unsent: Option<i32>,
    wheel_acc: f32,
    copied: Option<(usize, f32)>,
    player_pc: Option<bool>,
    seen_notifs: Instant,
    cmds: Vec<Cmd>,
    dirty: bool,
    layer: Option<Canvas>,
    #[cfg(test)]
    profile: [f64; 4],
    clock: f64,
    reduce_motion: bool,
    /// The resting notch is drawn (not over a full-screen game or video).
    rest: bool,
    /// Turning Wi-Fi off cuts a wireless connection: the tile asks for a second tap until this clock time.
    wifi_confirm: f64,
    /// Clock time until which the closed island shows the phone charging.
    charge_until: f64,
    /// Clock time until which the closed island shows what is playing, and what it last saw playing.
    media_until: f64,
    media_seen: Option<String>,
    /// Clock time the player stopped playing (None while it plays).
    media_off: Option<f64>,
    /// Until when the closed island says the call ended, and how long it lasted (see `Live::CallEnded`).
    call_end: (f64, i64),
    /// What each coding agent on this computer is doing (indexed by `Agent`), and which one just finished until when.
    agents: [Work; 2],
    agent_done: Option<(Agent, f64)>,
    /// Clock time the current work began (the creature's entrance) and until when its full line shows.
    agent_t0: f64,
    agent_full_until: f64,
    /// An answered call's card folds into the compact island at this clock time.
    collapse_at: Option<f64>,
    /// The phone already asked for its media (an island started after the phone connected missed its first state).
    asked_media: Option<String>,
    ui: Ui,
    /// Connect / disconnect alerts waiting to be shown (debounced, see `link`).
    links: LinkAlerts,
    /// The rectangle of the last button activated and where in it the pointer was.
    last_hit: Option<(R, (f32, f32))>,
    focus: Focus,
    /// Until when the closed island shows the timer, and which stretch ended, until when.
    focus_end: Option<(bool, f64)>,
    /// A window is under the notch (behaviour "smart").
    covering: bool,
    /// Claude Code's requests.
    ask: ask::Queue,
}

fn fmt_size(b: u64) -> String {
    let f = b as f64;
    if f >= 1073741824.0 {
        format!("{:.1} GB", f / 1073741824.0)
    } else if f >= 1048576.0 {
        format!("{:.1} MB", f / 1048576.0)
    } else {
        format!("{:.0} KB", (f / 1024.0).max(1.0))
    }
}

fn fmt_time(ms: i64) -> String {
    let s = (ms.max(0) / 1000) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl Island {
    pub fn new(cfg: IslandConfig) -> Self {
        let motion = Motion::new(Style::parse(&cfg.animation));
        let mut me = Self {
            cfg,
            model: Model::default(),
            motion,
            fonts: Fonts::new(),
            phase: Phase::Closed,
            reason: Reason::Hover,
            shown: View::Page(Page::Home),
            want: View::Page(Page::Home),
            swap: false,
            note: Note::default(),
            note_key: None,
            w: Spring::new(PEEK.0, motion.expand.0, motion.expand.1),
            h: Spring::new(PEEK.1, motion.expand.0, motion.expand.1),
            content: Spring::new(0.0, motion.content.0, motion.content.1),
            content_wait: 0.0,
            pointer: None,
            pressed: None,
            hits: Vec::new(),
            hot: false,
            aim_second: false,
            hot_for: 0.0,
            away_for: 0.0,
            armed_for: 0.0,
            drag_active: false,
            drag_over: false,
            life: 0.0,
            last_slider: 0.0,
            rest: true,
            wifi_confirm: 0.0,
            charge_until: 0.0,
            media_until: 0.0,
            media_seen: None,
            media_off: None,
            call_end: (0.0, -1),
            collapse_at: None,
            asked_media: None,
            slide_unsent: None,
            wheel_acc: 0.0,
            copied: None,
            player_pc: None,
            seen_notifs: Instant::now(),
            cmds: Vec::new(),
            dirty: true,
            layer: None,
            #[cfg(test)]
            profile: [0.0; 4],
            clock: 0.0,
            reduce_motion: false,
            agents: [Work::Gone; 2],
            agent_done: None,
            agent_t0: 0.0,
            agent_full_until: 0.0,
            ui: Ui::new(),
            links: LinkAlerts::default(),
            last_hit: None,
            focus: Focus::default(),
            focus_end: None,
            covering: false,
            ask: ask::Queue::default(),
        };
        me.retune_motion();
        me
    }

    pub fn set_config(&mut self, cfg: IslandConfig) {
        self.cfg = cfg;
        self.retune_motion();
        if !self.cfg.enabled {
            self.snap_closed();
        }
        if !self.link_on() {
            self.links.drop_pending();
        }
        // Claude Code's requests go back to its terminal when this is switched off.
        if !self.cfg.enabled || !self.cfg.modules.claude {
            self.ask_clear();
        }
        self.dirty = true;
    }

    fn link_on(&self) -> bool {
        self.cfg.enabled && self.cfg.modules.link
    }

    /// The devices connected when the island starts: their state is not news.
    pub fn seed_links(&mut self) {
        for p in self.model.peers.iter().filter(|p| p.trusted) {
            self.links.seed(&p.id, p.state == pb_core::engine::PeerState::Connected);
        }
    }

    /// A made-up connection or disconnection (`ALERO_ISLAND_SIM`), through the same debounce as a real one.
    pub fn simulate_link(&mut self, a: Alert) {
        self.links.push_now(self.clock, a);
    }

    /// The system asks for less motion (Windows: animations off): the springs become instantaneous.
    pub fn set_reduce_motion(&mut self, on: bool) {
        if self.reduce_motion != on {
            self.reduce_motion = on;
            self.retune_motion();
        }
    }

    fn retune_motion(&mut self) {
        let style = if self.reduce_motion && self.cfg.respect_reduce_motion { Style::Off } else { Style::parse(&self.cfg.animation) };
        self.motion = Motion::new(style);
        self.content.tune(self.motion.content.0, self.motion.content.1);
    }

    pub fn set_rest(&mut self, on: bool) {
        if self.rest != on {
            self.rest = on;
            self.dirty = true;
        }
    }

    pub fn is_open(&self) -> bool {
        self.phase != Phase::Closed
    }

    pub fn take_cmds(&mut self) -> Vec<Cmd> {
        std::mem::take(&mut self.cmds)
    }

    /// Wants the media polled (the player screens are on or about to be).
    /// The pointer is on the open island, or a file is being carried to it: the window must take the mouse.
    pub fn wants_input(&self) -> bool {
        self.phase == Phase::Open && (self.want == View::Drop || self.pointer.is_some_and(|(x, y)| self.pill().contains(x, y)))
    }

    /// Wants the phone polled over adb (the controls are on screen).
    pub fn wants_adb(&self) -> bool {
        self.phase == Phase::Open && self.shown == View::Page(Page::Controls) && !self.controls_pc()
    }

    /// The controls page is this computer's: always without a phone, else the one the switch picked. Needs `modules.pc`.
    fn controls_pc(&self) -> bool {
        self.cfg.modules.pc && (self.model.phone_target().is_none() || self.ui.controls_pc)
    }

    /// Also while closed: the compact island shows what is playing.
    pub fn wants_media(&self) -> bool {
        self.cfg.enabled && self.cfg.modules.player
    }

    fn dock(&self) -> bool {
        self.cfg.form == "dock"
    }

    /// Where the island's top is: on the edge, or floating below it.
    fn top(&self) -> f32 {
        if self.dock() { DOCK_GAP } else { 0.0 }
    }

    /// The floating pill at rest, with the edge above it: the pointer there opens it. None for the other forms.
    pub fn dock_box(&self) -> Option<R> {
        let p = self.pill();
        (self.dock() && self.phase == Phase::Closed && p.h > 2.0).then(|| R::new(p.x, 0.0, p.w, p.bottom() + 2.0))
    }

    /// A window came under the notch, or left.
    pub fn set_covering(&mut self, on: bool) {
        if self.covering != on {
            self.covering = on;
            self.dirty = true;
        }
    }

    /// It keeps out of the way: what lives in it waits for the pointer, except what cannot wait.
    fn quiet(&self) -> bool {
        (self.cfg.form == "peek" || self.cfg.behavior == "smart" && self.covering) && !self.hot
    }

    /// At rest there is nothing at all on screen.
    fn tucked(&self) -> bool {
        let hides = match self.cfg.behavior.as_str() {
            "auto" => true,
            "smart" => self.covering,
            _ => false,
        };
        hides && !self.hot && self.ui.near.value < 0.01 && !self.ui.air.active() && self.live().is_none() && self.ui.live_a <= 0.0
    }

    fn live(&self) -> Option<Live> {
        let l = self.lives();
        if self.quiet() { l.filter(|l| matches!(l, Live::Call | Live::CallEnded(_) | Live::FocusEnd(_))) } else { l }
    }

    fn lives(&self) -> Option<Live> {
        self.all_lives().into_iter().next()
    }

    /// Everything going on now, most important first (the notch shows the first).
    fn all_lives(&self) -> Vec<Live> {
        let mut v = Vec::new();
        if let Some((worked, _)) = self.focus_end.filter(|(_, until)| self.clock < *until) {
            v.push(Live::FocusEnd(worked));
        }
        if self.cfg.modules.call {
            if self.model.call().is_some() {
                v.push(Live::Call);
            } else if self.clock < self.call_end.0 {
                v.push(Live::CallEnded(self.call_end.1));
            }
        }
        let m = &self.cfg.modules;
        if self.model.batches.shown(self.clock, LINGER).is_some_and(|b| if b.incoming { m.incoming } else { m.send }) {
            v.push(Live::Xfer);
        }
        if self.lyric_live() {
            v.push(Live::Lyric);
        }
        if self.clock < self.charge_until {
            if let Some(i) = self.model.phone_target().and_then(|p| self.model.info.get(&p.id)) {
                v.push(Live::Charging(i.battery));
            }
        }
        if self.cfg.modules.player && self.clock < self.media_until && self.media_line().is_some_and(|(m, _)| m.playing) {
            v.push(Live::Media);
        }
        // A running timer stays in the notch with its countdown: a bare line read as a stuck notch.
        if self.focus.running() {
            v.push(Live::Focus);
        }
        // The computer's own agents come last: a call, the lyrics or a song that just changed are about the user now.
        if self.cfg.modules.agents {
            if let Some((a, _)) = self.agent_done.filter(|(_, until)| self.clock < *until) {
                v.push(Live::AgentDone(a));
            } else if let Some(a) = [Agent::Claude, Agent::Codex].into_iter().find(|a| self.agents[*a as usize] == Work::Working) {
                v.push(Live::Agent(a));
            }
        }
        v
    }

    /// What runs beside the one the notch shows, Dynamic Island style. Music that plays counts here even after its
    /// moment in the notch has passed: it is still going on.
    fn second(&self) -> Option<Live> {
        let first = self.live()?;
        if self.quiet() || matches!(first, Live::Agent(_) | Live::AgentDone(_)) && self.agent_mini() {
            return None;
        }
        let music = |l: &Live| matches!(l, Live::Media | Live::Lyric);
        let mut all = self.all_lives();
        if self.cfg.modules.player && self.media_line().is_some_and(|(m, _)| m.playing) && !all.iter().any(music) {
            all.push(Live::Media);
        }
        all.into_iter().find(|l| std::mem::discriminant(l) != std::mem::discriminant(&first) && !(music(l) && music(&first)))
    }

    /// The second bubble on screen, with the edge above it: the pointer there opens what it shows. None without one.
    pub fn second_box(&self) -> Option<R> {
        (self.phase == Phase::Closed && self.ui.second_a > 0.5 && self.second().is_some()).then(|| {
            let b = self.bubble();
            R::new(b.x - 4.0, 0.0, b.w + 8.0, b.bottom() + 4.0)
        })
    }

    /// Where the second bubble sits: just right of the notch, as tall as it, round.
    fn bubble(&self) -> R {
        let p = self.pill();
        let d = p.h.clamp(24.0, FOCUS.1);
        let s = smooth(self.ui.second_a);
        let size = d * (0.4 + 0.6 * s);
        R::new(p.right() + 8.0 * s, self.top(), size, size)
    }

    /// The pointer is on the second bubble (see `second_box`).
    pub fn set_aim_second(&mut self, on: bool) {
        self.aim_second = on;
    }


    /// Claude Code or Codex changed state (see `pc`). When one that was working stops, the closed island says so.
    pub fn set_agent(&mut self, a: Agent, w: Work) {
        let was = std::mem::replace(&mut self.agents[a as usize], w);
        // Closed mid-turn (Gone) is not "finished".
        if was == Work::Working && w == Work::Idle {
            self.agent_done = Some((a, self.clock + 4.0));
        }
        if was != Work::Working && w == Work::Working {
            self.agent_t0 = self.clock;
            self.agent_full_until = self.clock + AGENT_FULL;
        }
        self.dirty = true;
    }

    /// The agent has been at work a while and nobody is looking: only its creature shows.
    fn agent_mini(&self) -> bool {
        matches!(self.live(), Some(Live::Agent(_))) && self.clock >= self.agent_full_until
    }

    /// What `draw_live` needs for the agent: seconds since its creature appeared (or since it finished), how far
    /// the line has folded into the minimal notch, and how far the creature has gone back into the notch (0..1).
    fn agent_look(&self) -> (f32, f32, f32) {
        let t0 = match self.agent_done.filter(|(_, until)| self.clock < *until) {
            Some((_, until)) => until - 4.0,
            None => self.agent_t0,
        };
        let out = if self.live().is_none() { 1.0 - self.ui.live_a } else { 0.0 };
        ((self.clock - t0) as f32, self.ui.agent_min, out)
    }

    /// Playing started or the song changed: the closed island shows it for a moment, then steps back.
    fn watch_media(&mut self) {
        let now = self.media_line().filter(|(m, _)| m.playing).map(|(m, _)| format!("{} | {}", m.title, m.artist));
        let Some(k) = now else {
            self.media_off.get_or_insert(self.clock);
            return;
        };
        // A player that blinks off and on with the same song (Spotify re-announces itself) is not news, or the
        // compact island would be re-armed forever: a new song is, and so is playing again after a real pause.
        let back = self.media_off.take().is_some_and(|t| self.clock - t > 3.0);
        if self.media_seen.as_ref() != Some(&k) || back {
            self.media_until = self.clock + 4.0;
            self.dirty = true;
        }
        self.media_seen = Some(k);
    }

    // ------------------------------------------------------------------------------------------------ player

    /// Key of the song on screen ("title|artist").
    fn song_key(&self) -> Option<String> {
        self.media_line().filter(|(m, _)| !m.is_empty()).map(|(m, _)| format!("{}|{}", m.title, m.artist))
    }

    /// Something plays: lyrics can be offered, whatever the app or website (the island only shows listenable players).
    fn lyrics_app(&self) -> bool {
        self.media_line().is_some_and(|(m, _)| !m.is_empty())
    }

    /// Lyrics are on and the player has them to offer.
    fn lyrics_now(&self) -> bool {
        self.ui.lyrics_on && self.lyrics_app()
    }

    /// The current song's lines, once found.
    fn lines(&self) -> Option<&crate::lyrics::Lines> {
        let key = self.song_key()?;
        self.ui.lyrics.as_ref().filter(|(k, _)| *k == key).and_then(|(_, l)| l.as_ref())
    }

    /// The closed island shows the sung line (lyrics on, playing, and lines found).
    fn lyric_live(&self) -> bool {
        self.cfg.modules.player && self.lyrics_now() && self.media_line().is_some_and(|(m, _)| m.playing) && self.lines().is_some_and(|l| !l.is_empty())
    }

    /// The line being sung now (empty before the first one).
    fn lyric_text(&self) -> String {
        match (self.lines(), self.ui.lyric_idx) {
            (Some(l), Some(i)) => l.get(i).map(|x| if x.1.is_empty() { "♪".to_string() } else { x.1.clone() }).unwrap_or_default(),
            _ => self.media_line().map(|(m, _)| m.title.clone()).unwrap_or_default(),
        }
    }

    pub fn set_lyrics_pref(&mut self, on: bool) {
        self.ui.lyrics_on = on;
        self.dirty = true;
    }

    /// The answer to [`Cmd::Lyrics`]: None when the song has none.
    pub fn set_lyrics(&mut self, key: String, lines: Option<crate::lyrics::Lines>) {
        self.ui.lyrics = Some((key, lines));
        self.ui.lyric_idx = None;
        self.dirty = true;
    }

    /// The answer to [`Cmd::Thumb`]. The card of that photo stays long enough to decide what to do with it.
    pub fn set_thumb(&mut self, id: &str, img: Option<Image>) {
        let Some(x) = self.model.xfers.iter_mut().find(|x| x.id == id) else { return };
        x.thumb = img;
        if x.thumb.is_some() && self.phase == Phase::Open && self.want == View::Transfer(id.to_string()) {
            self.life = self.life.max(self.cfg.event_secs as f32);
            self.reason = Reason::Event(Some(self.life));
        }
        self.dirty = true;
    }

    /// The answer to [`Cmd::BatchThumb`].
    pub fn set_batch_thumb(&mut self, id: &str, img: Option<Image>) {
        self.ui.mosaic.put_thumb(id, img);
        self.dirty = true;
    }

    /// The group of the files dropped on the island, once it has several files.
    fn air_batch<'a>(ui: &Ui, m: &'a Model) -> Option<&'a Batch> {
        ui.air_files.keys().find_map(|id| m.batches.find(id)).filter(|b| b.n() > 1)
    }

    /// The answer to [`Cmd::AskPcVolume`].
    pub fn set_pc_volume(&mut self, v: Option<f32>) {
        self.ui.pc_volume = v;
        self.dirty = true;
    }

    pub fn set_pc_state(&mut self, s: PcState) {
        self.ui.pc = Some(s);
        self.dirty = true;
    }

    pub fn set_stats(&mut self, s: Stats) {
        self.ui.stats = s;
        self.dirty = true;
    }

    /// Wants this computer measured (its state is on screen).
    pub fn wants_stats(&self) -> bool {
        self.phase == Phase::Open && self.want == View::Page(Page::Status)
    }

    /// The tab on screen, when it is one of this computer's.
    fn tab(&self) -> Option<Page> {
        match self.shown {
            View::Page(Page::Controls) if !self.controls_pc() => None,
            View::Page(p) if TABS.iter().any(|(t, ..)| *t == p) => Some(p),
            _ => None,
        }
    }

    fn go_tab(&mut self, p: Page) {
        self.ui.tab = p;
        if p == Page::Controls && self.model.phone_target().is_some() {
            self.ui.controls_pc = true;
        }
        self.go(View::Page(p));
    }

    /// The screen's brightness: at most ~15 changes a second while dragging, the last one on release.
    fn set_bright(&mut self, v: f32, first: bool) {
        let v = v.clamp(0.0, 1.0);
        if let Some(s) = &mut self.ui.pc {
            s.brightness = Some(v);
        }
        if first || self.clock - self.last_slider >= 0.066 {
            self.last_slider = self.clock;
            self.cmds.push(Cmd::PcBrightness(v));
        }
        self.dirty = true;
    }

    /// Wants Windows' notifications read (they are on screen, or their badge is).
    pub fn wants_win_notifs(&self) -> bool {
        cfg!(windows) && self.cfg.enabled && self.cfg.win_notifs && !self.ui.win_denied && self.cfg.modules.notifications && self.phase == Phase::Open && matches!(self.want, View::Page(Page::Home | Page::Notifs))
    }

    pub fn set_win_notifs(&mut self, list: Option<Vec<WinNotif>>) {
        self.ui.win_denied = list.is_none();
        let list = list.unwrap_or_default();
        self.ui.win_gone.retain(|id| list.iter().any(|n| n.id == *id));
        let (now, unix) = (Instant::now(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64));
        let list = list
            .into_iter()
            .filter(|n| !self.ui.win_gone.contains(&n.id))
            .map(|n| Notif {
                key: format!("{WIN}{}", n.id),
                peer: String::new(),
                app: n.app,
                pkg: n.aumid,
                title: n.title,
                text: n.text,
                // Its age, on the clock the phone's are measured with.
                at: now.checked_sub(std::time::Duration::from_millis((unix - n.time_ms).max(0) as u64)).unwrap_or(now),
                replyable: false,
                markable: false,
                avatar: None,
            })
            .collect();
        if self.model.set_win_notifs(list) {
            self.dirty = true;
        }
    }

    /// Win+A: straight to this computer's controls, or away.
    pub fn open_quick(&mut self) {
        if self.phase == Phase::Open && self.tab().is_some() {
            self.close();
        } else if self.cfg.enabled {
            self.ui.controls_pc = true;
            // What it stands in for are the quick settings, whatever tab was used last.
            self.open(View::Page(Page::Controls), Reason::Key);
        }
    }

    /// A notification leaves the list; Windows' own leave its centre too.
    fn drop_notif(&mut self, key: &str) {
        // A phone can name a key "win:5": only an entry that is Windows' own reaches its centre.
        let win = self.model.notifs.iter().any(|n| n.key == key && n.is_win());
        self.model.dismiss_notif(key);
        if let Some(id) = key.strip_prefix(WIN).filter(|_| win).and_then(|s| s.parse().ok()) {
            self.ui.win_gone.insert(id);
            self.cmds.push(Cmd::WinDismiss(id));
        }
    }

    /// The answer to [`Cmd::AskPcVolume`], second part: output and microphone mute.
    pub fn set_pc_mutes(&mut self, out: Option<bool>, mic: Option<bool>) {
        (self.ui.pc_out_muted, self.ui.pc_mic_muted) = (out, mic);
        self.dirty = true;
    }

    /// The controls page's volume slider: at most ~15 changes a second while dragging, the last one on release.
    fn set_pc_vol(&mut self, v: f32, first: bool) {
        let v = v.clamp(0.0, 1.0);
        self.ui.pc_volume = Some(v);
        if first || self.clock - self.last_slider >= 0.066 {
            self.last_slider = self.clock;
            self.cmds.push(Cmd::PcVolume(v));
        }
        self.dirty = true;
    }

    /// The player's volume, 0..1 (the computer's output, or the phone's media volume).
    fn player_volume(&self) -> Option<f32> {
        if self.media_line().is_some_and(|(_, pc)| pc) {
            self.ui.pc_volume
        } else {
            self.model.phone_target_id().and_then(|id| self.model.phone.get(&id)).map(|p| p.media as f32 / p.media_max.max(1) as f32)
        }
    }

    fn set_player_volume(&mut self, v: f32, first: bool) {
        let v = v.clamp(0.0, 1.0);
        self.ui.vol_until = self.clock + 2.5;
        if self.media_line().is_some_and(|(_, pc)| pc) {
            self.ui.pc_volume = Some(v);
            // At most ~15 changes a second while dragging, the last one on release.
            if first || self.clock - self.last_slider >= 0.066 {
                self.last_slider = self.clock;
                self.cmds.push(Cmd::PcVolume(v));
            }
        } else {
            let max = self.model.phone_target_id().and_then(|id| self.model.phone.get(&id)).map_or(15, |p| p.media_max);
            let value = (v * max as f32).round() as i32;
            if first || self.clock - self.last_slider >= 0.066 {
                self.last_slider = self.clock;
                self.set_volume(value);
            } else {
                self.slide_unsent = Some(value);
            }
        }
        self.dirty = true;
    }

    fn open_volume(&mut self) {
        self.ui.vol_until = self.clock + 2.5;
        self.ui.vol.tune(0.5, 0.72);
        self.ui.vol.to(1.0);
        if self.media_line().is_some_and(|(_, pc)| pc) {
            self.cmds.push(Cmd::AskPcVolume);
        }
    }

    /// Animation state that runs whatever the island shows.
    fn update_ui(&mut self, dt: f32) {
        let mut busy = false;
        // This computer's volume and mutes: asked once per visit to its controls.
        let on_pc = self.phase == Phase::Open && self.shown == View::Page(Page::Controls) && self.controls_pc();
        if on_pc && !self.ui.pc_asked {
            self.ui.pc_asked = true;
            self.cmds.push(Cmd::AskPcVolume);
            self.cmds.push(Cmd::AskPc);
        } else if !on_pc {
            self.ui.pc_asked = false;
        }
        // Lyrics: asked once per song while they are on.
        if self.lyrics_now() {
            if let (Some(key), Some((m, _))) = (self.song_key(), self.media_line()) {
                if key != self.ui.lyrics_asked {
                    self.cmds.push(Cmd::Lyrics { key: key.clone(), title: m.title.clone(), artist: m.artist.clone(), duration_ms: m.duration_ms });
                    self.ui.lyrics_asked = key;
                }
            }
        }
        // The sung line (a little ahead: the eye is slower than the ear).
        let idx = match (self.lines(), self.media_line()) {
            (Some(l), Some((m, _))) => {
                let pos = m.position_now() + 150;
                l.iter().rposition(|x| x.0 <= pos)
            }
            _ => None,
        };
        if idx != self.ui.lyric_idx {
            self.ui.lyric_prev = self.lyric_text();
            self.ui.lyric_idx = idx;
            self.ui.lyric_t = 0.0;
            self.ui.lyric_scroll.to(idx.unwrap_or(0) as f32);
        }
        if self.ui.lyric_t < 1.0 {
            self.ui.lyric_t = (self.ui.lyric_t + dt / 0.45).min(1.0);
            busy = true;
        }
        self.ui.lyric_scroll.step(dt);
        busy |= !self.ui.lyric_scroll.settled(0.002) && self.shown == View::Page(Page::Player);
        // The cover's colours, worked out once per song.
        if let Some((key, Some(art))) = self.media_line().map(|(m, _)| (format!("{}|{}", m.title, m.artist), m.art.as_ref())) {
            if self.ui.theme.as_ref().is_none_or(|(k, _)| *k != key) {
                self.ui.theme = Some((key, cover_palette(art)));
            }
        }
        let themed = self.lyrics_now() && self.ui.theme.is_some() && self.want != View::Drop && self.ui.land.is_none();
        let goal = if themed { 1.0 } else { 0.0 };
        if (goal - self.ui.theme_t).abs() > 0.002 {
            // About 0.7 s from one palette to the other.
            self.ui.theme_t += (goal - self.ui.theme_t) * (dt * 5.0).min(1.0);
            busy = true;
        } else {
            self.ui.theme_t = goal;
        }
        // The volume slider folds back into its button after 2.5 s untouched (not while the pointer is on it).
        let on_volume = self.pointer.is_some_and(|(x, y)| self.hits.iter().any(|h| matches!(h.act, Act::PlayerVolume | Act::VolButton) && h.r.inflate(6.0).contains(x, y)));
        if on_volume || self.pressed.is_some_and(|i| self.hits.get(i).is_some_and(|h| h.act == Act::PlayerVolume)) {
            self.ui.vol_until = self.ui.vol_until.max(self.clock + 0.8);
        }
        if self.ui.vol.target > 0.5 && self.clock > self.ui.vol_until {
            self.ui.vol.tune(0.3, 1.0);
            self.ui.vol.to(0.0);
        }
        self.ui.vol.step(dt);
        busy |= !self.ui.vol.settled(0.002);
        if self.ui.note_age < NOTE_AGE_DONE {
            self.ui.note_age += dt;
            busy = true;
        }
        // Control tiles switching.
        for f in self.ui.tiles.values_mut() {
            f.v.step(dt);
            f.age += dt;
        }
        self.ui.tiles.retain(|_, f| f.age < 0.6 || !f.v.settled(0.002));
        busy |= !self.ui.tiles.is_empty();
        // Notifications leaving, and the rows gliding into the gap.
        if !self.ui.gone.is_empty() {
            let mut done = Vec::new();
            for (k, p) in self.ui.gone.iter_mut() {
                *p += dt / 0.32;
                if *p >= 1.0 {
                    done.push(k.clone());
                }
            }
            for k in done {
                self.ui.gone.remove(&k);
                self.ui.rows.remove(&k);
                self.ui.swipe_back.remove(&k);
                self.drop_notif(&k);
            }
            busy = true;
        }
        self.ui.notif_top = self.ui.notif_top.min(self.model.notifs.len().saturating_sub(NOTIF_ROWS));
        let mut y = 52.0;
        for n in self.model.notifs.iter().skip(self.ui.notif_top).take(NOTIF_ROWS) {
            let s = self.ui.rows.entry(n.key.clone()).or_insert_with(|| Spring::new(y, 0.45, 1.0));
            s.to(y);
            s.step(dt);
            busy |= !s.settled(0.05);
            y += if self.ui.replying.as_deref() == Some(n.key.as_str()) { 132.0 } else { 50.0 } + 4.0;
        }
        for s in self.ui.swipe_back.values_mut() {
            s.step(dt);
            busy |= !s.settled(0.1);
        }
        self.ui.swipe_back.retain(|_, s| !s.settled(0.1));
        // A file carried towards the island, and the landing.
        self.ui.near.step(dt);
        self.ui.squash.step(dt);
        busy |= !self.ui.near.settled(0.002) || !self.ui.squash.settled(0.0005);
        let land_speed = if self.motion.style == Style::Off { 1.8 } else { 1.0 };
        if let Some(t) = self.ui.land.as_mut() {
            // A hitch must not skip the pop. At the end it holds ("Got it, sending…") until the card takes over.
            *t = (*t + dt.min(0.05) * land_speed).min(1.0);
            let t = *t;
            if t >= 0.65 {
                if let Some((v, secs)) = self.ui.after_land.take() {
                    self.open_event(v, secs);
                }
            }
            if t >= 1.0 {
                self.ui.land_held += dt;
                // The send never started (it failed, or the phone left): the idle text comes back.
                if !(self.phase == Phase::Open && self.want == View::Drop) || self.ui.land_held > 2.5 {
                    self.ui.land = None;
                    self.ui.land_held = 0.0;
                }
            }
            busy |= t < 1.0;
        }
        self.ui.air.set_reduced(self.motion.style == Style::Off);
        if self.ui.air.active() {
            for (id, progress) in &mut self.ui.air_files {
                if let Some(x) = self.model.xfers.iter().find(|x| &x.id == id) {
                    // All bytes sent still needs the receiver's integrity check and acknowledgement.
                    *progress = if x.state == XState::Done { 1.0 } else { x.fraction().min(0.999) };
                    if let XState::Failed(msg) = &x.state {
                        self.ui.air.set_failure(&mut self.fonts, msg);
                        self.ui.air.finish(false);
                    }
                }
            }
            let count = self.ui.air_pending.len() + self.ui.air_files.len();
            if count > 0 {
                self.ui.air.progress(self.ui.air_files.values().sum::<f32>() / count as f32);
                if self.ui.air_pending.is_empty() && self.ui.air_files.values().all(|f| *f >= 1.0) {
                    self.ui.air.finish(true);
                }
            }
        }
        busy |= self.ui.air.update(dt);
        // Several files dropped: once they have flown in and the group exists, the card fades into its mosaic.
        let flown = matches!(self.ui.air.stage, airdrop::Stage::Send | airdrop::Stage::Done | airdrop::Stage::Failed);
        let group = self.ui.air_many && Self::air_batch(&self.ui, &self.model).is_some();
        if group && flown && self.ui.air_xf < 1.0 {
            self.ui.air_xf = if self.motion.style == Style::Off { 1.0 } else { (self.ui.air_xf + dt / 0.22).min(1.0) };
            busy = true;
        }
        if self.ui.air_xf >= 1.0 {
            self.ui.scratch = None;
        }
        if let Some(age) = self.ui.air.done_for() {
            // The mosaic's end (its wave and tick) needs longer than the phone's check, and the card does not leave
            // while a file of the group is still going.
            let mosaic_on = self.ui.air_xf > 0.5;
            let going = mosaic_on && Self::air_batch(&self.ui, &self.model).is_some_and(|b| !b.closed);
            let hold = if self.ui.air.stage == airdrop::Stage::Failed { 4.0 } else if mosaic_on { 2.8 } else { 1.2 };
            if age > hold && self.phase == Phase::Open && self.shown == View::Drop && !going {
                self.close();
            }
            if age > hold + 0.6 && !going {
                self.ui.air.reset();
                self.ui.air_thumb = None;
                self.ui.air_files.clear();
                self.ui.air_pending.clear();
                self.ui.air_many = false;
                self.ui.air_xf = 0.0;
                self.ui.scratch = None;
            }
        }
        // The mosaic follows the group on screen (the one the open card shows, else the closed island's).
        self.ui.mosaic.set_reduced(self.motion.style == Style::Off);
        let batch = match &self.want {
            View::Drop if self.ui.air_xf > 0.0 => Self::air_batch(&self.ui, &self.model),
            View::Transfer(id) => self.model.batches.find(id).filter(|b| b.n() > 1),
            _ => None,
        }
        .or_else(|| self.model.batches.shown(self.clock, LINGER));
        match batch {
            Some(b) => {
                self.ui.mosaic.sync(b);
                if let Some((id, path)) = self.ui.mosaic.want_thumb(b) {
                    self.cmds.push(Cmd::BatchThumb { id, path });
                }
                let card = self.phase == Phase::Open && self.content.value > 0.4 && match &self.shown {
                    View::Transfer(id) => self.model.batches.find(id).is_some_and(|x| x.key() == self.ui.mosaic.key()),
                    View::Drop => self.ui.air_xf > 0.0,
                    _ => false,
                };
                busy |= self.ui.mosaic.update(dt, card);
            }
            // The group was forgotten: so are its previews.
            None if !self.ui.mosaic.key().is_empty() && self.model.batches.find(self.ui.mosaic.key()).is_none() => self.ui.mosaic.reset(""),
            None => {}
        }
        if self.ui.replying.is_some() {
            // The caret blinks.
            if (self.clock * 2.0).floor() != ((self.clock - dt as f64) * 2.0).floor() {
                busy = true;
            }
        }
        if busy {
            self.dirty = true;
        }
    }

    // ------------------------------------------------------------------------------------------------ input

    pub fn set_drop_thumb(&mut self, name: &str, img: Option<Image>) {
        if self.ui.air_pending.first().is_some_and(|f| f == name)
            || self.ui.air_files.keys().any(|id| self.model.xfers.iter().any(|x| &x.id == id && x.name == name)) {
            self.ui.air_thumb = img;
            self.dirty = true;
        }
    }

    /// Pointer in canvas logical units, or None when it is somewhere else.
    pub fn set_pointer(&mut self, p: Option<(f32, f32)>) {
        if self.pointer != p {
            self.pointer = p;
            self.dirty = true;
        }
    }

    /// `hot`: the pointer is in the trigger zone. `button`: the left button is held (a file may be on its way).
    pub fn set_zone(&mut self, hot: bool, button: bool, dt: f32) {
        self.hot = hot && self.cfg.enabled;
        if self.hot && !button && self.phase != Phase::Open {
            self.hot_for += dt;
            if self.hot_for * 1000.0 >= self.cfg.open_delay_ms as f32 {
                self.hot_for = 0.0;
                self.open(self.home_view(), Reason::Hover);
            }
        } else if !self.hot {
            self.hot_for = 0.0;
        }
        // A button held in the zone may be a file being carried: show the drop target after a moment.
        if self.hot && button && self.phase != Phase::Open && self.cfg.modules.send {
            self.armed_for += dt;
            if self.armed_for >= 0.22 {
                self.armed_for = 0.0;
                self.open(View::Drop, Reason::Drag);
                self.life = 1.6;
            }
        } else if !(self.hot && button) {
            self.armed_for = 0.0;
        }
    }

    pub fn drag(&mut self, d: Drag) {
        if !self.cfg.enabled || !self.cfg.modules.send {
            return;
        }
        match d {
            Drag::Enter | Drag::Over => {
                // A send under way keeps its labels and landing; this drag only joins it if dropped.
                let sending = self.ui.air.active();
                if !self.drag_over && !sending {
                    let phone = self.model.target().map(|p| p.name.clone());
                    self.ui.air.set_labels(&mut self.fonts, phone.as_deref(), "");
                }
                self.ui.air.hover(true);
                if !sending {
                    self.ui.land = None;
                }
                self.drag_active = true;
                self.drag_over = true;
                self.life = 1.6;
                if self.phase != Phase::Open || self.shown != View::Drop {
                    self.open(View::Drop, Reason::Drag);
                }
            }
            Drag::Leave => {
                self.ui.air.hover(false);
                self.drag_over = false;
                self.life = 0.7;
            }
        }
        self.dirty = true;
    }

    pub fn dropped(&mut self, files: Vec<PathBuf>) {
        self.drag_active = false;
        self.drag_over = false;
        if files.is_empty() {
            return;
        }
        if self.model.target().is_none() {
            self.show_note(Note { icon: Some(Icon::Phone), title: t("Sin teléfono conectado", "No phone connected").into(), text: t("Conecta un teléfono para enviar archivos.", "Connect a phone to send files.").into(), good: false, w: 0.0, img: None, badge: None, avatar: None, notif: false });
            return;
        }
        let names: Vec<String> = files.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect();
        // Dropped during a send: it joins that send (the card waits for these too) instead of forgetting the first.
        if self.ui.air.active() && !matches!(self.ui.air.stage, airdrop::Stage::Done | airdrop::Stage::Failed) {
            self.ui.air_pending.extend(names);
            self.ui.air_many = true;
            self.cmds.push(Cmd::SendFiles(files));
            self.life = self.life.max(2.0);
            return;
        }
        self.ui.air_pending = names;
        self.ui.air_many = files.len() > 1;
        self.ui.air_xf = 0.0;
        self.ui.air_files.clear();
        self.ui.air_thumb = None;
        let name = self.ui.air_pending[0].clone();
        let label = if files.len() > 1 { format!("{} (+{})", name, files.len() - 1) } else { name };
        let phone = self.model.target().map(|p| p.name.clone());
        self.ui.air.set_labels(&mut self.fonts, phone.as_deref(), &label);
        self.ui.air.set_reduced(self.motion.style == Style::Off);
        self.ui.air.dropped();
        self.cmds.push(Cmd::SendFiles(files));
        self.life = 2.0;
        // The landing: the island takes the hit (flattens, then rebounds twice), the circle pops, rings spread.
        // It is the confirmation that the drop worked, so it plays under reduced motion too (quicker, no squash).
        self.ui.land = Some(0.0);
        self.ui.land_held = 0.0;
        if !matches!(self.motion.style, Style::Off) {
            self.ui.squash.snap(1.0);
            self.ui.squash.vel = 0.0;
            self.ui.squash.value = 1.07;
            self.h.vel -= 320.0;
        }
        self.dirty = true;
    }

    pub fn hotkey(&mut self) {
        if self.phase == Phase::Open {
            self.close();
        } else if self.cfg.enabled {
            self.open(self.home_view(), Reason::Key);
        }
    }

    pub fn press(&mut self) {
        let Some((x, y)) = self.pointer else { return };
        self.pressed = self.hits.iter().position(|h| h.r.contains(x, y));
        if let Some(i) = self.pressed {
            let (r, act) = (self.hits[i].r, self.hits[i].act.clone());
            match act {
                Act::Volume => self.slide(i, x, true),
                Act::Seek => self.ui.seek = Some(((x - r.x) / r.w).clamp(0.0, 1.0)),
                Act::PlayerVolume => self.set_player_volume((x - r.x) / r.w, true),
                Act::PcVol => self.set_pc_vol((x - r.x) / r.w, true),
                Act::PcBright => self.set_bright((x - r.x) / r.w, true),
                Act::NotifRow(key) => self.ui.swipe = Some((key, x, 0.0)),
                _ => {},
            }
        } else {
            self.ask_blank_click();
        }
        self.dirty = true;
    }

    pub fn moved(&mut self) {
        if let (Some(i), Some((x, _))) = (self.pressed, self.pointer) {
            let Some((r, act)) = self.hits.get(i).map(|h| (h.r, h.act.clone())) else { return };
            match act {
                Act::Volume => self.slide(i, x, false),
                Act::Seek => {
                    self.ui.seek = Some(((x - r.x) / r.w).clamp(0.0, 1.0));
                    self.dirty = true;
                }
                Act::PlayerVolume => self.set_player_volume((x - r.x) / r.w, false),
                Act::PcVol => self.set_pc_vol((x - r.x) / r.w, false),
                Act::PcBright => self.set_bright((x - r.x) / r.w, false),
                _ => {}
            }
        }
        if let (Some((_, start, off)), Some((x, _))) = (self.ui.swipe.as_mut(), self.pointer) {
            *off = (x - *start).max(0.0);
            self.dirty = true;
        }
    }

    fn slide(&mut self, i: usize, x: f32, first: bool) {
        let r = self.hits[i].r;
        let v = ((x - r.x) / r.w).clamp(0.0, 1.0);
        let max = self.model.phone_target_id().and_then(|id| self.model.phone.get(&id)).map_or(15, |p| p.media_max);
        let value = (v * max as f32).round() as i32;
        // The phone is asked at most ~15 times a second while dragging.
        if !first && self.clock - self.last_slider < 0.066 {
            self.slide_unsent = Some(value);
            return;
        }
        self.slide_unsent = None;
        self.last_slider = self.clock;
        self.set_volume(value);
    }

    fn set_volume(&mut self, value: i32) {
        self.cmds.push(Cmd::Phone { what: "volume", body: json!({"stream": "media", "value": value}) });
        if let Some(p) = self.model.phone_target_id().and_then(|id| self.model.phone.get_mut(&id)) {
            p.media = value;
        }
        self.dirty = true;
    }

    pub fn release(&mut self) {
        let down = self.pressed.take();
        if let Some(v) = self.slide_unsent.take() {
            if self.model.phone_target_id().and_then(|id| self.model.phone.get(&id)).map(|p| p.media) != Some(v) {
                self.set_volume(v);
            }
        }
        // The progress bar: the song moves to where the button was let go.
        if let Some(f) = self.ui.seek.take() {
            if let Some((m, pc)) = self.media_line().map(|(m, pc)| (m.duration_ms, pc)).filter(|(d, _)| *d > 0) {
                let ms = (f as f64 * m as f64) as i64;
                self.cmds.push(if pc { Cmd::PcSeek(ms) } else { Cmd::PhoneSeek(ms) });
                let media = if pc { self.model.pc_media.as_mut() } else { self.model.phone_media.as_mut() };
                if let Some(md) = media {
                    md.position_ms = ms;
                    md.at = Some(Instant::now());
                }
                self.ui.lyric_scroll.snap(self.lines().and_then(|l| l.iter().rposition(|x| x.0 <= ms + 150)).unwrap_or(0) as f32);
            }
            self.dirty = true;
            return;
        }
        // The pc volume's last value while dragging.
        if down.is_some_and(|i| self.hits.get(i).is_some_and(|h| h.act == Act::PlayerVolume)) {
            if let Some(v) = self.ui.pc_volume.filter(|_| self.media_line().is_some_and(|(_, pc)| pc)) {
                self.cmds.push(Cmd::PcVolume(v));
            }
            self.dirty = true;
            return;
        }
        if down.is_some_and(|i| self.hits.get(i).is_some_and(|h| h.act == Act::PcVol)) {
            if let Some(v) = self.ui.pc_volume {
                self.cmds.push(Cmd::PcVolume(v));
            }
            self.dirty = true;
            return;
        }
        if down.is_some_and(|i| self.hits.get(i).is_some_and(|h| h.act == Act::PcBright)) {
            if let Some(v) = self.ui.pc.as_ref().and_then(|s| s.brightness) {
                self.cmds.push(Cmd::PcBrightness(v));
            }
            self.dirty = true;
            return;
        }
        // A notification row: dragged far enough to the right it goes; a tap marks it read; else it slides back.
        if let Some((key, _, off)) = self.ui.swipe.take() {
            if off > 90.0 {
                self.ui.gone.insert(key.clone(), 0.0);
                self.ui.swipe_back.insert(key, Spring::new(off, 0.3, 1.0));
            } else if off < 4.0 {
                // Windows' own: its app opens, as in Windows' centre.
                if let Some(app) = self.model.notifs.iter().find(|n| n.key == key && n.is_win()).map(|n| n.pkg.clone()) {
                    self.cmds.push(Cmd::WinOpen(app));
                    self.drop_notif(&key);
                    self.close();
                }
                self.ui.read.insert(key);
            } else {
                let mut s = Spring::new(off, 0.38, 0.86);
                s.to(0.0);
                self.ui.swipe_back.insert(key, s);
            }
            self.dirty = true;
            return;
        }
        let Some((x, y)) = self.pointer else { return };
        let Some(i) = down else { return };
        if self.hits.get(i).is_some_and(|h| h.r.contains(x, y)) {
            let (r, act) = (self.hits[i].r, self.hits[i].act.clone());
            self.last_hit = Some((r, (x - r.x, y - r.y)));
            self.act(act);
        }
        self.dirty = true;
    }

    /// Text typed into the reply field.
    pub fn text(&mut self, s: &str) {
        if self.ask_text(s) {
            return;
        }
        if self.ui.replying.is_none() {
            return;
        }
        for ch in s.chars().filter(|c| !c.is_control()) {
            if self.ui.reply_text.chars().count() < 1000 {
                self.ui.reply_text.push(ch);
            }
        }
        self.dirty = true;
    }

    pub fn key(&mut self, k: Key) {
        if self.ask_key(k) {
            self.dirty = true;
            return;
        }
        let Some(key) = self.ui.replying.clone() else { return };
        match k {
            Key::Back => {
                self.ui.reply_text.pop();
            }
            Key::Enter => self.act(Act::SendReply(key)),
            Key::Escape => self.stop_reply(),
        }
        self.dirty = true;
    }

    fn stop_reply(&mut self) {
        if self.ui.replying.take().is_some() {
            self.ui.reply_text.clear();
            self.cmds.push(Cmd::Keyboard(false));
            self.dirty = true;
        }
    }

    fn send_reply(&mut self, key: String, text: String) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let peer = self.ui.reply_peer.clone().filter(|_| self.ui.replying.as_deref() == Some(key.as_str()));
        let sendable = peer.is_some();
        self.cmds.push(Cmd::NotifReply { key: key.clone(), peer, text: text.clone() });
        // Without a sender the command only reports the failure: nothing was answered.
        if sendable {
            self.ui.replied.insert(key.clone(), text);
            self.ui.read.insert(key);
        }
        self.stop_reply();
    }

    /// The phone a listed notification came from.
    fn notif_peer(&self, key: &str) -> Option<String> {
        self.model.notifs.iter().find(|n| n.key == key && !n.is_win()).map(|n| n.peer.clone())
    }

    /// How close a file being carried is to the island, 0 (far, or nothing carried) to 1 (on it).
    pub fn set_carry(&mut self, near: f32) {
        let near = if self.cfg.enabled && self.cfg.modules.send && self.phase == Phase::Closed { near.clamp(0.0, 1.0) } else { 0.0 };
        if (near - self.ui.near.target).abs() > 0.001 {
            self.ui.near.to(near);
            self.dirty = true;
        }
    }

    /// A control tile was switched: its colour grows from where it was touched (or shrinks back to it).
    fn flip_tile(&mut self, key: &'static str, on: bool) {
        let (r, o) = self.last_hit.unwrap_or((R::new(0.0, 0.0, 80.0, 62.0), (40.0, 31.0)));
        let _ = r;
        let mut v = Spring::new(if on { 0.0 } else { 1.0 }, if on { 0.42 } else { 0.30 }, 1.0);
        v.to(if on { 1.0 } else { 0.0 });
        self.ui.tiles.insert(key, TileFx { v, o, age: 0.0 });
    }

    pub fn wheel(&mut self, notches: f32) {
        // On the player the wheel moves its volume (and shows the slider).
        if self.phase == Phase::Open && self.shown == View::Page(Page::Player) && self.pointer.is_some_and(|(x, y)| self.pill().contains(x, y)) {
            if self.ui.vol.target < 0.5 {
                self.open_volume();
            }
            if let Some(v) = self.player_volume() {
                self.set_player_volume(v + notches * 0.04, true);
            }
            return;
        }
        let Some((x, y)) = self.pointer else { return };
        if self.phase == Phase::Open && self.shown == View::Page(Page::Notifs) {
            self.ui.notif_acc -= notches;
            let step = self.ui.notif_acc.trunc();
            self.ui.notif_acc -= step;
            let last = self.model.notifs.len().saturating_sub(NOTIF_ROWS);
            self.ui.notif_top = (self.ui.notif_top as f32 + step).clamp(0.0, last as f32) as usize;
            self.dirty = true;
            return;
        }
        // This computer's sliders.
        let over = |a: Act| self.hits.iter().any(|h| h.act == a && h.r.contains(x, y));
        if over(Act::PcVol) {
            self.set_pc_vol(self.ui.pc_volume.unwrap_or(0.0) + notches * 0.04, true);
            return;
        }
        if over(Act::PcBright) {
            let now = self.ui.pc.as_ref().and_then(|s| s.brightness).unwrap_or(0.5);
            self.set_bright(now + notches * 0.05, true);
            return;
        }
        // Anywhere else on this computer's pages it goes to the next tab, or the one before.
        if let Some(p) = self.tab().filter(|_| self.phase == Phase::Open && self.pill().contains(x, y)) {
            self.ui.notif_acc -= notches;
            if self.ui.notif_acc.abs() >= 1.0 && self.clock >= self.ui.tab_until && !self.swap {
                let at = TABS.iter().position(|(t, ..)| *t == p).unwrap_or(0) as i32;
                let next = at + self.ui.notif_acc.signum() as i32;
                self.ui.notif_acc = 0.0;
                self.ui.tab_until = self.clock + 0.35;
                if let Some((t, ..)) = usize::try_from(next).ok().and_then(|n| TABS.get(n)) {
                    self.go_tab(t.clone());
                }
            }
            return;
        }
        // Over the volume slider the wheel changes the phone's media volume.
        if !self.hits.iter().any(|h| h.act == Act::Volume && h.r.inflate(8.0).contains(x, y)) {
            self.wheel_acc = 0.0;
            return;
        }
        // Touchpads and high-resolution wheels send fractions: a step goes out once they add up to a whole notch.
        self.wheel_acc += notches;
        let step = self.wheel_acc.trunc();
        if step == 0.0 {
            return;
        }
        self.wheel_acc -= step;
        if let Some(id) = self.model.phone_target_id() {
            let (cur, max) = self.model.phone.get(&id).map_or((0, 15), |p| (p.media, p.media_max));
            self.set_volume((cur + step as i32).clamp(0, max));
        }
    }

    /// A file ended on its own: its preview is made and its card waits for a choice (or goes).
    fn xfer_ended(&mut self, id: &str, ok: bool) {
        let local = self.model.xfers.iter().find(|x| x.id == id).is_some_and(|x| x.local());
        // A saved file gets a preview: made off this thread, the card shows it when ready.
        if let Some(p) = self.model.xfers.iter().find(|x| x.id == id).and_then(|x| x.saved()) {
            self.cmds.push(Cmd::Thumb { id: id.to_string(), path: p.to_path_buf() });
        }
        let on_card = self.phase == Phase::Open && self.shown == View::Transfer(id.to_string());
        if local && ok && self.cfg.modules.pc && self.phase != Phase::Open {
            let secs = self.xfer_life(id);
            self.open_event(View::Transfer(id.to_string()), Some(secs));
        } else if on_card {
            self.life = self.xfer_life(id);
            self.reason = Reason::Event(Some(self.life));
        }
    }

    /// How long a finished transfer's card stays: a received file waits for a choice, a failure for a read.
    fn xfer_life(&self, id: &str) -> f32 {
        if let Some(b) = self.model.batches.find(id).filter(|b| b.n() > 1) {
            // A received group waits for the folder button like a received file waits for its choice.
            return if b.failed() > 0 { 4.0 } else if b.incoming && b.ok() > 0 { self.cfg.event_secs as f32 } else { 2.4 };
        }
        match self.model.xfers.iter().find(|x| x.id == id) {
            Some(x) if x.saved().is_some() => self.cfg.event_secs as f32,
            Some(x) if matches!(x.state, XState::Failed(_)) => 4.0,
            _ => 2.4,
        }
    }

    /// A choice on a received file: the command with its saved path, then the card goes.
    fn file_cmd(&mut self, id: &str, make: fn(PathBuf) -> Cmd) {
        // A group's folder button names its first file; the list of transfers may have forgotten it.
        let saved = self.model.xfers.iter().find(|x| x.id == id).and_then(|x| x.path.clone());
        if let Some(p) = saved.or_else(|| self.model.batches.find(id).and_then(|b| b.items.iter().find_map(|i| i.path.clone()))) {
            self.cmds.push(make(p));
        }
        self.close();
    }

    /// What hovering the top edge (or the hotkey) opens: the call card while there is a call, else Inicio.
    fn home_view(&self) -> View {
        if self.cfg.modules.call && self.model.call().is_some() {
            return View::Call;
        }
        // What the notch shows opens its own page; the second bubble opens its own.
        let live = if self.aim_second { self.second() } else { self.live() };
        match live {
            Some(Live::Media | Live::Lyric) => View::Page(Page::Player),
            Some(Live::Xfer) => View::Page(Page::Files),
            Some(Live::Focus | Live::FocusEnd(_)) => View::Page(Page::Calendar),
            _ => View::Page(Page::Home),
        }
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Go(p) => {
                if p == Page::Notifs {
                    self.seen_notifs = Instant::now();
                }
                if p == Page::Controls && self.controls_pc() {
                    self.go_tab(self.ui.tab);
                } else {
                    self.go(View::Page(p));
                }
            }
            Act::Tab(p) => self.go_tab(p),
            Act::OpenApp => {
                self.cmds.push(Cmd::OpenApp);
                self.close();
            }
            Act::PcMedia(k) => self.cmds.push(Cmd::PcMedia(k)),
            Act::PhoneMedia(k) => self.cmds.push(Cmd::PhoneMedia(k)),
            Act::Source => self.player_pc = Some(!self.use_pc()),
            Act::Accept(id) => self.cmds.push(Cmd::Respond { id, accept: true }),
            Act::Decline(id) => {
                self.cmds.push(Cmd::Respond { id, accept: false });
                self.close();
            }
            Act::Cancel(id) => {
                // On a group's card it cancels every file still moving.
                match self.model.batches.find(&id).filter(|b| b.n() > 1) {
                    Some(b) => self.cmds.extend(b.items.iter().filter(|i| i.fin == crate::batch::Fin::Running).map(|i| Cmd::Cancel(i.id.clone()))),
                    None => self.cmds.push(Cmd::Cancel(id)),
                }
                self.close();
            }
            Act::Call(k) => {
                // Mute shows its new state at once; the phone's next call state confirms it.
                if let (Some(c), "mute" | "unmute") = (self.model.calls.values_mut().next(), k) {
                    c.muted = k == "mute";
                }
                self.cmds.push(Cmd::CallAction(k));
            }
            Act::Toggle(what) => {
                let id = self.model.phone_target_id().unwrap_or_default();
                let cur = self.model.phone.get(&id).map(|p| match what {
                    "dnd" => p.dnd,
                    "torch" => p.torch,
                    _ => p.finding,
                });
                let on = !cur.unwrap_or(false);
                self.flip_tile(what, on);
                self.cmds.push(Cmd::Phone { what, body: json!({"on": on}) });
                if let Some(p) = self.model.phone.get_mut(&id) {
                    match what {
                        "dnd" => p.dnd = on,
                        "torch" => p.torch = on,
                        _ => p.finding = on,
                    }
                }
            }
            Act::Ringer => {
                let id = self.model.phone_target_id().unwrap_or_default();
                let cur = self.model.phone.get(&id).map_or("normal".to_string(), |p| p.ringer.clone());
                let next = match cur.as_str() {
                    "normal" => "vibrate",
                    "vibrate" => "silent",
                    _ => "normal",
                };
                self.flip_tile("ringer", next != "normal");
                self.cmds.push(Cmd::Phone { what: "ringer", body: json!({"mode": next}) });
                if let Some(p) = self.model.phone.get_mut(&id) {
                    p.ringer = next.into();
                }
            }
            Act::Mute => {
                let id = self.model.phone_target_id().unwrap_or_default();
                let silent = self.model.phone.get(&id).is_some_and(|p| p.ringer == "silent");
                let next = if silent { "normal" } else { "silent" };
                self.flip_tile("mute", !silent);
                self.cmds.push(Cmd::Phone { what: "ringer", body: json!({"mode": next}) });
                if let Some(p) = self.model.phone.get_mut(&id) {
                    p.ringer = next.into();
                }
            }
            Act::App(what) => self.cmds.push(Cmd::App(what)),
            Act::Volume => {}
            Act::CopyClip(i) => {
                if let Some(c) = self.model.clips.get(i) {
                    self.cmds.push(Cmd::CopyText(c.text.clone()));
                    self.model.echo = Some(c.text.clone());
                    self.copied = Some((i, 1.3));
                }
            }
            Act::SendClip => {
                self.cmds.push(Cmd::SendClipboard);
                self.copied = Some((usize::MAX, 1.3));
            }
            Act::Dismiss(key) => {
                self.ui.gone.insert(key.clone(), 0.0);
                if self.ui.replying.as_deref() == Some(key.as_str()) {
                    self.stop_reply();
                }
            }
            Act::Pc(what) => match what {
                "mic" | "mute" => {
                    let mic = what == "mic";
                    let on = !(if mic { self.ui.pc_mic_muted } else { self.ui.pc_out_muted }).unwrap_or(false);
                    if mic {
                        self.ui.pc_mic_muted = Some(on);
                        self.flip_tile("pcmic", on);
                    } else {
                        self.ui.pc_out_muted = Some(on);
                    }
                    self.cmds.push(Cmd::PcMute { mic, on });
                }
                "lock" | "sleep" => self.cmds.push(Cmd::PcPower(what)),
                _ => {
                    self.cmds.push(Cmd::PcShot);
                    self.close();
                }
            },
            Act::ControlsSource => self.ui.controls_pc = !self.controls_pc(),
            Act::PcTool("settings") => {
                self.cmds.push(Cmd::PcSettings(""));
                self.close();
            }
            Act::PcTool("sync") => self.cmds.push(Cmd::Sync),
            Act::PcTool(what) => {
                let (page, tile, cur) = match (what, self.ui.pc.as_mut()) {
                    ("wifi", s) => ("network-wifi", "pcwifi", s.map(|s| &mut s.wifi)),
                    ("bt", s) => ("bluetooth", "pcbt", s.map(|s| &mut s.bt)),
                    (_, s) => ("nightlight", "pcnight", s.map(|s| &mut s.night)),
                };
                match cur {
                    // Shown at once; what Windows answers corrects it.
                    Some(Some(on)) => {
                        *on = !*on;
                        let on = *on;
                        self.flip_tile(tile, on);
                        self.cmds.push(Cmd::PcSet(what, on));
                    }
                    // This computer does not say: Windows' own page does.
                    _ => {
                        self.cmds.push(Cmd::PcSettings(page));
                        self.close();
                    }
                }
            }
            Act::NotifClear => {
                let keys: Vec<String> = self.model.notifs.iter().map(|n| n.key.clone()).collect();
                let win = keys.iter().any(|k| k.starts_with(WIN));
                for k in keys {
                    if let Some(id) = k.strip_prefix(WIN).and_then(|s| s.parse().ok()) {
                        self.ui.win_gone.insert(id);
                    }
                    self.model.dismiss_notif(&k);
                }
                if win {
                    self.cmds.push(Cmd::WinClear);
                }
                self.ui.notif_top = 0;
            }
            Act::NotifCenter => {
                self.cmds.push(Cmd::WinCenter);
                self.close();
            }
            Act::Month(0) => self.ui.month = 0,
            Act::Month(by) => self.ui.month = (self.ui.month + by).clamp(-1200, 1200),
            Act::FocusToggle => {
                self.focus.toggle(Instant::now());
                self.focus_end = None;
            }
            Act::FocusReset => self.focus.reset(),
            Act::FocusSkip => self.focus.skip(Instant::now()),
            Act::FocusSet(m) => self.focus.set(m),
            Act::Seek | Act::PlayerVolume | Act::PcVol | Act::PcBright => {}
            Act::VolButton => {
                if self.ui.vol.target > 0.5 {
                    self.ui.vol_until = 0.0;
                } else {
                    self.open_volume();
                }
            }
            Act::Lyrics => {
                self.ui.lyrics_on = !self.ui.lyrics_on;
                self.cmds.push(Cmd::SaveLyrics(self.ui.lyrics_on));
            }
            Act::NotifRow(key) => {
                self.ui.read.insert(key);
            }
            Act::NotifRead(key) => {
                if self.model.notifs.iter().any(|n| n.key == key && n.markable) {
                    self.cmds.push(Cmd::NotifRead { key: key.clone(), peer: self.notif_peer(&key) });
                }
                self.ui.read.insert(key);
            }
            Act::NotifReply(key) => {
                if self.ui.replying.as_deref() == Some(key.as_str()) {
                    self.stop_reply();
                } else {
                    self.ui.reply_peer = self.notif_peer(&key);
                    self.ui.replying = Some(key);
                    self.ui.reply_text.clear();
                    self.cmds.push(Cmd::Keyboard(true));
                }
            }
            Act::QuickReply(key, i) => {
                let text = QUICK.get(i).map(|q| t(q.0, q.1).to_string()).unwrap_or_default();
                self.send_reply(key, text);
            }
            Act::SendReply(key) => {
                let text = self.ui.reply_text.clone();
                self.send_reply(key, text);
            }
            Act::Adb(what) => {
                let id = self.model.phone_target_id().unwrap_or_default();
                let Some(r) = self.model.adb.get_mut(&id) else { return };
                let cur = match what {
                    "wifi" => r.wifi,
                    "bt" => r.bt,
                    "rotate" => r.rotate,
                    _ => false,
                };
                if what == "wifi" && cur && self.clock >= self.wifi_confirm {
                    self.wifi_confirm = self.clock + 3.0;
                    self.dirty = true;
                    return;
                }
                self.wifi_confirm = 0.0;
                match what {
                    "wifi" => r.wifi = !cur,
                    "bt" => r.bt = !cur,
                    "rotate" => r.rotate = !cur,
                    _ => {}
                }
                // "lock" and "hotspot" are one-shot actions: they only ripple.
                if matches!(what, "wifi" | "bt" | "rotate") {
                    self.flip_tile(what, !cur);
                }
                self.cmds.push(Cmd::Adb { what, on: !cur });
            }
            Act::AskAllow | Act::AskAlways | Act::AskDeny | Act::AskTerminal | Act::AskPick(_) | Act::AskSend => self.ask_act(a),
            Act::Device => self.model.cycle_target(),
            Act::OpenFile(id) => self.file_cmd(&id, Cmd::OpenFile),
            Act::ShowFile(id) => self.file_cmd(&id, Cmd::ShowFile),
            Act::Discard(id) => {
                // A browser download is the user's own file: never deleted from here, whatever drew the button.
                if self.model.xfers.iter().any(|x| x.id == id && x.local()) {
                    return;
                }
                self.file_cmd(&id, Cmd::Discard);
                self.model.xfers.retain(|x| x.id != id);
            }
        }
        self.dirty = true;
    }

    // ------------------------------------------------------------------------------------------------ events

    /// Something was copied on this computer: it joins the history quietly, without opening the island.
    pub fn copied_on_pc(&mut self, text: String) {
        if self.model.copied_here(text) {
            // The rows moved down: a "copied" mark would sit on the wrong one.
            self.copied = self.copied.filter(|c| c.0 == usize::MAX);
            self.dirty = true;
        }
    }

    /// What the engine reported: opens the island for what matters, when the user wants that.
    pub fn notices(&mut self, list: Vec<Notice>) {
        for n in list {
            let m = &self.cfg.modules;
            let target = self.model.phone_target_id();
            if target.is_some() && self.asked_media != target && self.model.phone_media.is_none() {
                self.asked_media = target;
                self.cmds.push(Cmd::AskMedia);
            }
            if std::mem::take(&mut self.model.charging_started) && m.status {
                self.charge_until = self.clock + 4.0;
                self.dirty = true;
            }
            match n {
                // Like the iPhone: a ringing call opens the card; once answered it folds into the compact island
                // (green phone and timer) and hovering opens it again; hanging up shows "ended" there for a moment.
                Notice::Call if m.call => match self.model.call().map(|(_, c)| c.ringing) {
                    Some(true) => {
                        self.open_event(View::Call, None);
                        if self.cfg.sound {
                            self.cmds.push(Cmd::Beep);
                        }
                    }
                    Some(false) => {
                        if self.phase == Phase::Open && self.want == View::Call {
                            self.collapse_at = Some(self.clock + 0.9);
                        }
                    }
                    None => {
                        let secs = self.model.ended.take().and_then(|c| c.since).map_or(-1, |s| s.elapsed().as_secs() as i64);
                        self.call_end = (self.clock + 2.4, secs);
                        self.collapse_at = None;
                        // An offer held back by the call takes its place (see `validate`); else the card folds away.
                        if self.phase == Phase::Open && self.want == View::Call && (self.model.offers.is_empty() || !self.cfg.modules.incoming) {
                            self.close();
                        }
                    }
                },
                Notice::Offer(_) if m.incoming => {
                    self.open_event(View::Offer, None);
                    if self.cfg.sound {
                        self.cmds.push(Cmd::Beep);
                    }
                }
                // A download of this computer can last minutes: its card says so for a moment and goes (the Files
                // page keeps it), then comes back with the result.
                // It never jumps over a page the user is using.
                Notice::XferStarted(id) if m.pc && id.starts_with(super::pc::PC_ID) => {
                    if self.phase != Phase::Open {
                        self.open_event(View::Transfer(id), Some(self.cfg.event_secs as f32));
                    }
                }
                Notice::XferStarted(id) if m.send || m.incoming => self.open_event(View::Transfer(id), None),
                Notice::XferDone(id, ok) => {
                    if let Some(progress) = self.ui.air_files.get_mut(&id) {
                        if ok { *progress = 1.0; } else { self.ui.air.finish(false); }
                    }
                    // A file of a group does not end alone: the group's card ends once, with `BatchDone`. Nor does a
                    // received one: another may be about to join, so its end waits for the batch to close.
                    if self.model.batches.find(&id).is_some_and(|b| b.n() > 1) || self.model.held(&id) {
                        continue;
                    }
                    self.xfer_ended(&id, ok);
                }
                Notice::BatchDone(key) => {
                    // A lone received file shows its end now (see `Model::held`).
                    if self.model.batches.find(&key).is_some_and(|b| b.n() == 1 && b.incoming) && m.incoming {
                        self.xfer_ended(&key, self.model.batches.find(&key).is_some_and(|b| b.ok() == 1));
                        continue;
                    }
                    let Some(b) = self.model.batches.find(&key).filter(|b| b.n() > 1).cloned() else { continue };
                    // Files dropped on the island end on its own card while it is up (once it folded into the closed
                    // island, the group says so like any other); a direction the user switched off stays quiet.
                    let on_drop_card = self.phase != Phase::Closed && self.want == View::Drop && b.items.iter().any(|i| self.ui.air_files.contains_key(&i.id));
                    if on_drop_card || !(if b.incoming { m.incoming } else { m.send }) {
                        continue;
                    }
                    if self.phase == Phase::Open && self.shown == View::Transfer(key.clone()) {
                        self.life = self.xfer_life(&key);
                        self.reason = Reason::Event(Some(self.life));
                    } else if self.phase == Phase::Closed {
                        // Folded: it opens on the whole mosaic for a moment (its tiles arrive and the wave runs).
                        let life = self.xfer_life(&key).max(3.4);
                        self.open_event(View::Transfer(key.clone()), Some(life));
                    } else {
                        let (n, bad) = (b.n(), b.failed());
                        let text = if bad == 0 { b.sent() } else { b.partial() };
                        self.show_note(Note { icon: Some(if bad == 0 { Icon::Check } else { Icon::Close }), title: text, text: b.peer_name.clone(), good: bad == 0 && n > 0, w: 0.0, img: None, badge: None, avatar: None, notif: false });
                    }
                }
                Notice::NotifGone(key) => {
                    for map in [&mut self.ui.rows, &mut self.ui.swipe_back] {
                        map.remove(&key);
                    }
                    self.ui.gone.remove(&key);
                    self.ui.replied.remove(&key);
                    self.ui.read.remove(&key);
                    if self.ui.replying.as_deref() == Some(key.as_str()) {
                        self.stop_reply();
                    }
                    // The note that was showing it goes with it.
                    if self.note_key.as_deref() == Some(key.as_str()) {
                        self.note_key = None;
                        if self.phase == Phase::Open && self.want == View::Note {
                            self.close();
                        }
                    }
                }
                Notice::Notif(key) if m.notifications => {
                    if let Some(n) = self.model.notifs.iter().find(|n| n.key == key) {
                        let note = Note { icon: Some(Icon::Bell), title: [n.app.as_str(), n.title.as_str()].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(" · "), text: n.text.clone(), good: false, w: 0.0, img: self.model.icon(&n.pkg).cloned(), badge: None, avatar: n.avatar.clone(), notif: true };
                        self.show_note_for(note, self.cfg.event_secs as f32);
                        self.note_key = self.cfg.auto_expand.then_some(key);
                    }
                }
                Notice::Link(id, name, up) => self.links.push(self.clock, Alert { id, name, up }),
                Notice::Replied(false) => self.flash(false, t("No se pudo enviar la respuesta", "Could not send the reply").into(), t("Responde desde el teléfono.", "Reply from the phone.").into()),
                Notice::Clip if m.clipboard => {
                    let from = self.model.clips.front().map(|c| c.from.clone()).unwrap_or_default();
                    self.show_note(Note { icon: Some(Icon::Clipboard), title: t("Portapapeles recibido", "Clipboard received").into(), text: from, good: true, w: 0.0, img: None, badge: None, avatar: None, notif: false });
                }
                _ => {}
            }
        }
        if !self.link_on() {
            self.links.drop_pending();
        }
        self.dirty = true;
    }

    /// Announces a device connecting or disconnecting. Decision: it is shown only when the island is closed and
    /// nothing is about to open it (pointer in the zone, a file being carried). An island the user opened, or one
    /// busy with a call, an offer, a transfer or a notification, is never cut or replaced: the alert waits (its turn
    /// comes when the island closes, and it is dropped after `link::TTL` seconds, because Inicio already shows the
    /// state). So there is nothing to restore afterwards. Obeys "open by itself" (`auto_expand`).
    fn show_links(&mut self) {
        let free = self.link_on() && self.cfg.auto_expand && self.rest && self.phase == Phase::Closed && !self.hot && self.ui.near.value < 0.05 && self.ui.land.is_none();
        let Some(a) = self.links.poll(self.clock, free) else { return };
        if a.up && self.cfg.modules.status && self.model.target().is_some_and(|p| p.id == a.id) && self.model.call().is_none() {
            self.open_event(View::Page(Page::Home), Some(LINK_SECS));
            return;
        }
        let title = if a.name.is_empty() { t("Dispositivo", "Device").to_string() } else { a.name };
        let text = if a.up { t("Conectado", "Connected") } else { t("Desconectado", "Disconnected") };
        let note = Note { icon: Some(Icon::Phone), title, text: text.into(), good: a.up, w: 0.0, img: None, badge: Some(a.up), avatar: None, notif: false };
        self.show_note_for(note, LINK_SECS);
        self.ui.note_age = if self.motion.style == Style::Off { NOTE_AGE_DONE } else { 0.0 };
    }

    fn show_note(&mut self, note: Note) {
        self.show_note_for(note, 3.0)
    }

    fn show_note_for(&mut self, mut note: Note, secs: f32) {
        if !self.cfg.auto_expand {
            return;
        }
        // The card hugs its text, so a short note is not a long box with everything on the left.
        let text = self.fonts.measure(&note.title, 14.0, Weight::Bold).max(self.fonts.measure(&note.text, 12.5, Weight::Regular));
        note.w = (PAD + 52.0 + text + PAD + 8.0).clamp(280.0, 440.0);
        self.note = note;
        self.note_key = None;
        // A note never replaces something that asks for an answer.
        if self.phase == Phase::Open && self.shown.rank() > View::Note.rank() && self.want.rank() > View::Note.rank() {
            return;
        }
        self.open_event(View::Note, Some(secs));
    }

    fn open_event(&mut self, v: View, secs: Option<f32>) {
        if let View::Transfer(id) = &v {
            if let Some(x) = self.model.xfers.iter().find(|x| &x.id == id && !x.incoming && !x.local()) {
                if let Some(n) = self.ui.air_pending.iter().position(|f| f == &x.name) {
                    self.ui.air_pending.remove(n);
                    self.ui.air_files.insert(id.clone(), x.fraction());
                    return;
                }
            }
            // The rest of a group rides on the card its first file opened (which the user may have left).
            if self.model.batch_key(id) != *id {
                return;
            }
        }
        if self.ui.land.is_some_and(|t| t < 0.65) && matches!(v, View::Transfer(_)) {
            self.ui.after_land = Some((v, secs));
            return;
        }
        // The files just dropped on the island: their progress takes the drop target's place, whatever the settings.
        let dropped = self.phase != Phase::Closed && self.want == View::Drop && matches!(v, View::Transfer(_));
        if !self.cfg.enabled || (!self.cfg.auto_expand && !dropped) {
            return;
        }
        if self.phase == Phase::Open && self.want.rank() > v.rank() && !dropped {
            return;
        }
        if self.phase == Phase::Open {
            self.go(v.clone());
            self.reason = Reason::Event(secs);
        } else {
            self.open(v.clone(), Reason::Event(secs));
        }
        self.life = secs.unwrap_or(0.0);
    }

    // ------------------------------------------------------------------------------------------------ state

    /// The closed notch's size: what lives in it, swollen a little under the pointer (the place that opens it
    /// answers), reaching out to a file on its way.
    fn rest_size(&mut self) -> (f32, f32) {
        let swell = |hot: bool, w: f32| (w + if hot { 14.0 } else { 0.0 }, LIVE.1 + if hot { 2.0 } else { 0.0 });
        let live = if self.ui.air.active() && !matches!(self.live(), Some(Live::Call | Live::CallEnded(_))) { Some(Live::Media) } else { self.live() };
        let (mut tw, mut th) = match (live, self.hot) {
            // The sung line: the notch hugs it.
            (Some(Live::Lyric), hot) => {
                let line = self.lyric_text();
                swell(hot, (self.fonts.measure(&line, 15.0, Weight::Medium) + 74.0).clamp(200.0, 560.0))
            }
            (Some(Live::Agent(_)), _) if self.agent_mini() => MINI,
            (Some(Live::Focus), hot) => (FOCUS.0 + if hot { 10.0 } else { 0.0 }, FOCUS.1),
            (None, false) if self.tucked() => (PEEK.0, 0.0),
            (None, false) if self.cfg.form == "peek" => (PEEK.0, 3.0),
            // The agent's creature is on its way back into the notch: the notch waits for it, then closes.
            (None, _) if matches!(self.ui.live_last, Some(Live::Agent(_) | Live::AgentDone(_))) && self.ui.live_a > 0.0 => MINI,
            (Some(_), hot) => swell(hot, LIVE.0),
            (None, true) if self.dock() => (DOCK.0 + 20.0, DOCK.1 + 4.0),
            (None, false) if self.dock() => DOCK,
            (None, true) if self.cfg.behavior == "smart" && self.covering => (PEEK.0 + 20.0, 22.0),
            (None, true) => (PEEK.0 + 20.0, PEEK.1 + 4.0),
            (None, false) => PEEK,
        };
        let n = self.ui.near.value.clamp(0.0, 1.0);
        if n > 0.001 {
            tw = tw.max(tw + (340.0 - tw) * n);
            th = th.max(th + (44.0 - th) * n);
        }
        (tw, th)
    }

    fn snap_closed(&mut self) {
        self.phase = Phase::Closed;
        // Where closing took it (the compact island, or the bare notch): no jump.
        let (w, h) = self.rest_size();
        self.w.snap(w);
        self.h.snap(h);
        self.content.snap(0.0);
        self.swap = false;
        self.pressed = None;
    }

    fn open(&mut self, v: View, why: Reason) {
        if !self.cfg.enabled {
            return;
        }
        if self.phase == Phase::Open {
            self.go(v);
            self.reason = why;
            return;
        }
        if self.phase == Phase::Closed {
            // It grows from the resting notch, wherever its swell left it; the compact content fades under it.
            self.content.snap(0.0);
        }
        self.phase = Phase::Open;
        self.reason = why;
        self.content.tune(self.motion.content.0, self.motion.content.1);
        self.shown = v.clone();
        self.want = v;
        self.swap = false;
        self.away_for = 0.0;
        self.content_wait = self.motion.content_delay;
        let (tw, th) = self.size_of(&self.shown);
        self.w.tune(self.motion.expand.0, self.motion.expand.1);
        self.h.tune(self.motion.expand.0, self.motion.expand.1);
        self.w.to(tw);
        self.h.to(th);
        self.seen_notifs = if self.shown == View::Page(Page::Notifs) { Instant::now() } else { self.seen_notifs };
        self.dirty = true;
    }

    /// Replaces what is shown: the old content fades, the island morphs, the new content appears.
    fn go(&mut self, v: View) {
        if self.want == v && !self.swap {
            return;
        }
        let (tw, th) = self.size_of(&v);
        let grows = tw * th > self.w.target * self.h.target;
        let (r, d) = if grows { self.motion.page } else { (self.motion.page.0 * 0.92, self.motion.page.1 + 0.04) };
        self.w.tune(r, d);
        self.h.tune(r, d);
        self.w.to(tw);
        self.h.to(th);
        self.want = v;
        self.swap = self.want != self.shown;
        if self.swap {
            // A page change is quicker than the first opening: the old page leaves while the size is already moving.
            self.content.tune(self.motion.content.0 * 0.62, 1.0);
            self.content.to(0.0);
        }
        self.dirty = true;
    }

    pub fn close(&mut self) {
        if self.phase != Phase::Open {
            return;
        }
        self.stop_reply();
        self.ui.vol.snap(0.0);
        self.phase = Phase::Closing;
        self.w.tune(self.motion.collapse.0, self.motion.collapse.1);
        self.h.tune(self.motion.collapse.0, self.motion.collapse.1);
        // Straight into the compact island when something lives in it (a call that was answered), like the iPhone.
        let (tw, th) = self.rest_size();
        self.w.to(tw);
        self.h.to(th);
        // Nothing to come back to: the compact content that was there when it opened must not flash on the way down.
        if self.live().is_none() {
            self.ui.live_a = 0.0;
        }
        self.content.to(0.0);
        self.swap = false;
        self.pressed = None;
        self.drag_active = false;
        self.dirty = true;
    }

    /// Size the given view wants, in logical units.
    pub fn size_of(&self, v: &View) -> (f32, f32) {
        let m = &self.model;
        match v {
            View::Page(Page::Home) => {
                // Top 16, [status 48 + 14], [player 44 + 14], navigation 44, bottom 18.
                let mut h = 16.0 + 44.0 + 18.0;
                if self.cfg.modules.status {
                    h += 62.0;
                }
                if self.cfg.modules.player && self.media_line().is_some() {
                    h += 58.0;
                }
                (400.0, h)
            }
            // With lyrics, a second column holds them.
            View::Page(Page::Player) => if self.lyrics_now() { (660.0, 200.0) } else { (480.0, 200.0) },
            View::Page(Page::Files) => (404.0, 140.0 + 40.0 * m.xfers.len().min(3) as f32),
            View::Page(Page::Notifs) => (
                424.0,
                if m.notifs.is_empty() {
                    150.0
                } else {
                    // Rows of 50 (132 while answering one) and 4 between them.
                    58.0 + m.notifs.iter().skip(self.ui.notif_top).take(NOTIF_ROWS).map(|n| if self.ui.replying.as_deref() == Some(n.key.as_str()) { 136.0 } else { 54.0 }).sum::<f32>()
                },
            ),
            View::Page(Page::Clipboard) => (404.0, if m.clips.is_empty() { 140.0 } else { 116.0 + 38.0 * m.clips.len() as f32 }),
            View::Page(Page::Controls) if self.controls_pc() => {
                let bright = if self.ui.pc.as_ref().is_some_and(|s| s.brightness.is_some()) { BRIGHT_ROW } else { 0.0 };
                (404.0, TAB_H + controls_top(pc_control_keys(&self.cfg.pc_controls).len()) - 48.0 + 54.0 + bright)
            }
            View::Page(Page::Calendar) => {
                let (year, month) = calendar_month(self.ui.month);
                let cells = tools::weekday(tools::Date { year, month, day: 1 }) + tools::days_in(year, month);
                (CAL_W + 226.0, (TAB_H + 76.0 + 32.0 * cells.div_ceil(7) as f32).max(TAB_H + 206.0))
            }
            View::Page(Page::Status) => (404.0, TAB_H + 124.0),
            View::Page(Page::Controls) => {
                let n = control_keys(&self.cfg.controls, m.phone_target_id().is_some_and(|id| m.adb.contains_key(&id))).len();
                (404.0, controls_top(n) + 66.0)
            }
            View::Call => (384.0, 92.0),
            View::Offer => (384.0, 136.0),
            View::Ask => self.ask.size(),
            View::Transfer(id) => match m.xfers.iter().find(|x| &x.id == id) {
                // A group has the airdrop card's size, so one turns into the other without a resize.
                _ if m.batches.find(id).is_some_and(|b| b.n() > 1) => airdrop::SIZE,
                _ if m.held(id) => (384.0, 92.0),
                Some(x) if x.saved().is_some() => (440.0, 156.0),
                _ => (384.0, 92.0),
            },
            View::Note => (if self.note.w > 0.0 { self.note.w } else { 372.0 }, 76.0),
            // A file over it: the target swells to meet it.
            View::Drop => airdrop::SIZE,
        }
    }

    /// Is the pointer on the island (or in the trigger zone, which is where it came from)?
    fn pointer_near(&self) -> bool {
        if self.hot {
            return true;
        }
        let Some((x, y)) = self.pointer else { return false };
        let r = self.pill().inflate(10.0);
        r.contains(x, y) || R::new(r.x, 0.0, r.w, r.y + 1.0).contains(x, y)
    }

    fn pill(&self) -> R {
        // A landing file squashes it: wider and shorter, then back with two soft rebounds.
        let sq = self.ui.squash.value;
        // At rest it may be thinner, or nothing at all (see `tucked`).
        let least = if self.cfg.form == "notch" && self.cfg.behavior == "always" { 8.0 } else { 0.0 };
        let (w, h) = ((self.w.value * sq).max(8.0), (self.h.value * (2.0 - sq)).max(least));
        R::new((CANVAS_W - w) / 2.0, self.top(), w, h)
    }

    fn use_pc(&self) -> bool {
        pick_pc(&self.model, self.player_pc)
    }

    /// The media shown by the player screen and by the home screen's mini player.
    fn media_line(&self) -> Option<(&super::model::Media, bool)> {
        pick_media(&self.model, self.player_pc)
    }

    // ------------------------------------------------------------------------------------------------ time

    pub fn update(&mut self, dt: f32) -> Status {
        self.clock += dt as f64;
        let dt = dt.min(0.1);
        // A group of transfers is over once nothing runs and no other file joined in time.
        self.model.now = self.clock;
        let over: Vec<Notice> = self.model.batches.poll(self.clock).into_iter().map(Notice::BatchDone).collect();
        if !over.is_empty() {
            self.notices(over);
        }
        if let Some((i, left)) = self.copied {
            if left - dt <= 0.0 {
                self.copied = None;
            } else {
                self.copied = Some((i, left - dt));
            }
            self.dirty = true;
        }
        self.watch_media();
        self.show_links();
        self.ask_tick();
        if let Some(worked) = self.focus.poll(Instant::now()) {
            self.focus_end = Some((worked, self.clock + 6.0));
            self.cmds.push(Cmd::Chime);
            self.dirty = true;
        }
        // The timer, wherever it shows, moves once a second.
        if self.focus.running() && self.clock.floor() != (self.clock - dt as f64).floor() && (self.phase == Phase::Closed || self.shown == View::Page(Page::Calendar)) {
            self.dirty = true;
        }
        self.update_ui(dt);
        if self.phase == Phase::Closed {
            if !self.cfg.enabled || !self.rest {
                return Status { visible: false, animating: false };
            }
            let live = self.live();
            // Looking at the minimal notch brings the line back for a moment.
            if matches!(live, Some(Live::Agent(_))) && self.pointer_near() {
                self.agent_full_until = self.agent_full_until.max(self.clock + AGENT_PEEK);
            }
            let goal = if self.agent_mini() { 1.0 } else { 0.0 };
            if self.ui.agent_min != goal {
                let step = if self.motion.style == Style::Off { 1.0 } else { dt / 0.3 };
                self.ui.agent_min = if goal > self.ui.agent_min { (self.ui.agent_min + step).min(1.0) } else { (self.ui.agent_min - step).max(0.0) };
                self.dirty = true;
            }
            let (tw, th) = self.rest_size();
            self.w.to(tw);
            self.h.to(th);
            self.w.step(dt);
            self.h.step(dt);
            let moving = !self.w.settled(0.05) || !self.h.settled(0.05);
            if !moving && self.tucked() && th == 0.0 {
                self.h.snap(0.0);
                return Status { visible: false, animating: false };
            }
            // The compact content fades in, and out with the last thing it showed while the notch shrinks.
            if live.is_some() {
                self.ui.live_last = live;
            }
            let goal = if live.is_some() { 1.0 } else { 0.0 };
            if self.ui.live_a != goal {
                // The agent's creature takes a little longer to leave: it hops back into the notch.
                let span = if goal == 0.0 && matches!(self.ui.live_last, Some(Live::Agent(_) | Live::AgentDone(_))) { 0.5 } else { 0.28 };
                let step = if self.motion.style == Style::Off { 1.0 } else { dt / span };
                self.ui.live_a = if goal > self.ui.live_a { (self.ui.live_a + step).min(1.0) } else { (self.ui.live_a - step).max(0.0) };
                self.dirty = true;
            }
            let second = self.second();
            if second.is_some() {
                self.ui.second_last = second;
            }
            let goal = if second.is_some() { 1.0 } else { 0.0 };
            if self.ui.second_a != goal {
                let step = if self.motion.style == Style::Off { 1.0 } else { dt / 0.32 };
                self.ui.second_a = if goal > self.ui.second_a { (self.ui.second_a + step).min(1.0) } else { (self.ui.second_a - step).max(0.0) };
                self.dirty = true;
            }
            // The equalizer and a call's pulse run every frame: skipping frames lets the loop sleep 100 ms between
            // them (measured: ~9 fps). About 2 % of a core while they show.
            if matches!(live, Some(Live::Media | Live::Call)) {
                self.dirty = true;
            }
            if matches!(second, Some(Live::Media | Live::Lyric)) || second.is_some() && self.clock.floor() != (self.clock - dt as f64).floor() {
                self.dirty = true;
            }
            // The group's progress ring moves as bytes arrive: ten frames a second are plenty.
            if matches!(live, Some(Live::Xfer)) && (self.clock * 10.0).floor() != ((self.clock - dt as f64) * 10.0).floor() {
                self.dirty = true;
            }
            // The agent's pixel creature moves about 12 times a second: frames only at those ticks.
            if matches!(live, Some(Live::Agent(_) | Live::AgentDone(_))) && (self.clock * 12.0).floor() != ((self.clock - dt as f64) * 12.0).floor() {
                self.dirty = true;
            }
            return Status { visible: true, animating: moving || self.dirty };
        }
        if !self.cfg.enabled {
            self.snap_closed();
            return Status { visible: false, animating: false };
        }
        self.model.tidy(Instant::now());
        // The screen that was showing something that no longer exists gives way.
        self.validate();
        // Answered: the card folds into the compact island, even under the pointer (hovering brings it back).
        // Not while a button is held.
        if self.collapse_at.is_some_and(|t| self.clock >= t) {
            self.collapse_at = None;
            if self.phase == Phase::Open && self.want == View::Call && self.pressed.is_none() {
                self.close();
            }
        }
        // Closing rules. Writing a reply keeps it open wherever the pointer goes.
        if self.phase == Phase::Open {
            let near = self.pointer_near() || self.ui.replying.is_some() || self.ui.seek.is_some();
            match self.reason {
                Reason::Hover | Reason::Key => {
                    if near {
                        self.away_for = 0.0;
                    } else {
                        self.away_for += dt;
                        let limit = if self.reason == Reason::Key { 5.0 } else { self.cfg.close_delay_ms as f32 / 1000.0 };
                        if self.away_for >= limit {
                            self.close();
                        }
                    }
                }
                Reason::Event(secs) => {
                    if near {
                        // Looking at it: it stays, and from now on it behaves like a hover. A notification opens the
                        // island on the notifications straight away (its reply and the rest are there), not after it.
                        self.away_for = 0.0;
                        if matches!(self.shown, View::Page(_) | View::Note) {
                            self.reason = Reason::Hover;
                        }
                        if self.want == View::Note && self.note.notif && self.cfg.modules.notifications {
                            self.go(View::Page(Page::Notifs));
                        }
                    } else if secs.is_some() {
                        self.life -= dt;
                        if self.life <= 0.0 {
                            self.close();
                        }
                    }
                }
                Reason::Drag => {
                    if self.pressed.is_none() && !self.drag_over && !self.hot {
                        self.life -= dt;
                        if self.life <= 0.0 && self.shown == View::Drop && self.want == View::Drop {
                            self.close();
                        }
                    }
                    if self.drag_over || near {
                        self.life = self.life.max(0.6);
                    }
                }
            }
        }
        // Content swap.
        if self.swap && self.content.value < 0.12 {
            self.shown = self.want.clone();
            self.swap = false;
            self.content_wait = self.motion.content_delay * 0.4;
            if self.shown == View::Page(Page::Notifs) {
                self.seen_notifs = Instant::now();
            }
        }
        if self.phase == Phase::Open && !self.swap {
            if self.content_wait > 0.0 {
                self.content_wait -= dt;
            } else {
                self.content.to(1.0);
            }
        }
        // The size follows what is shown (lists grow and shrink while the island is open).
        if self.phase == Phase::Open && !self.swap {
            let (tw, th) = self.size_of(&self.shown);
            if (tw - self.w.target).abs() > 0.5 || (th - self.h.target).abs() > 0.5 {
                self.w.to(tw);
                self.h.to(th);
            }
        }
        self.w.step(dt);
        self.h.step(dt);
        self.content.step(dt);
        let moving = !self.w.settled(0.05) || !self.h.settled(0.05) || !self.content.settled(0.002);
        if moving {
            self.dirty = true;
        }
        if self.phase == Phase::Closing && !moving {
            self.snap_closed();
            // The resting notch stays: this frame draws it (hiding here left the window empty until the next event).
            self.dirty = true;
            return Status { visible: self.rest, animating: true };
        }
        // The clock of the player and the progress bars.
        if self.phase == Phase::Open && matches!(self.shown, View::Page(Page::Player) | View::Page(Page::Home) | View::Transfer(_)) && self.clock.fract() < dt as f64 {
            self.dirty = true;
        }
        // The sung line's words light up as they come: a few frames a second while the lyrics play.
        if self.phase == Phase::Open && self.shown == View::Page(Page::Player) && self.lyric_live() && (self.clock * 6.0).fract() < dt as f64 * 6.0 {
            self.dirty = true;
        }
        // A download of unknown size draws a gliding bar: every frame while its card is up.
        if self.phase == Phase::Open && matches!(&self.shown, View::Transfer(id) if self.model.xfers.iter().any(|x| &x.id == id && x.no_total())) {
            self.dirty = true;
        }
        Status { visible: true, animating: moving || self.dirty }
    }

    fn validate(&mut self) {
        // The call that held back a file offer is over: show the offer now.
        if self.phase == Phase::Open && self.want == View::Call && self.model.call().is_none() && !self.model.offers.is_empty() && self.cfg.modules.incoming {
            self.go(View::Offer);
            self.reason = Reason::Event(None);
            self.life = 0.0;
        }
        // A transfer that ended while another view was on screen leaves the card without an end: let it go.
        if let (Phase::Open, View::Transfer(id), Reason::Event(None)) = (self.phase, &self.shown, self.reason) {
            let moving = match self.model.batches.find(id).filter(|b| b.n() > 1) {
                Some(b) => !b.closed,
                None if self.model.held(id) => true,
                None => self.model.xfers.iter().any(|x| &x.id == id && x.state == XState::Running),
            };
            if !moving {
                self.life = self.xfer_life(id);
                self.reason = Reason::Event(Some(self.life));
            }
        }
        let gone = match self.shown {
            View::Call => self.want == View::Call && self.model.call().is_none() && self.life <= 0.0 && self.reason == Reason::Event(None),
            View::Offer => self.model.offers.is_empty() && self.phase == Phase::Open && self.reason == Reason::Event(None),
            _ => false,
        };
        if gone && self.phase == Phase::Open {
            self.close();
        }
        // An offer that was answered elsewhere, or a call that ended, must not leave a dead card.
        if self.phase == Phase::Open && self.shown == View::Offer && self.model.offers.is_empty() && !self.swap {
            self.close();
        }
        if self.phase == Phase::Open && self.shown == View::Call && self.want == View::Call && self.model.call().is_none() && !matches!(self.reason, Reason::Event(Some(_))) {
            self.reason = Reason::Event(Some(0.8));
            self.life = 0.8;
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Gives back the memory of the drawing layer (the island has been closed for a while).
    /// While closed, the only part of the canvas that can hold pixels (the notch and its ears, with room
    /// for the spring's overshoot): the window shrinks to it, so the compositor carries ~85 % fewer pixels over
    /// whatever is below. One fixed size for every closed state, so the window is not remade while the notch swells.
    /// None while open, or if the notch ever outgrows it (then the whole canvas is shown, as before).
    pub fn rest_box(&self) -> Option<R> {
        if self.phase != Phase::Closed {
            return None;
        }
        let b = R::new((CANVAS_W - REST_BOX.0) / 2.0, 0.0, REST_BOX.0, REST_BOX.1);
        let need = self.pill().inflate(28.0);
        (need.x >= b.x && need.right() <= b.right() && need.bottom() <= b.bottom()).then_some(b)
    }

    /// The part of the canvas the window carries: closed, the fixed notch box; open, the island with its ears and
    /// the margin a carried file is caught in. Everything else is transparent, so it never goes to the compositor.
    pub fn crop_box(&self) -> Option<R> {
        if self.phase == Phase::Closed {
            return self.rest_box();
        }
        let p = self.pill();
        let x0 = (p.x - 46.0).max(0.0);
        let x1 = (p.right() + 46.0).min(CANVAS_W);
        Some(R::new(x0, 0.0, x1 - x0, (p.bottom() + 40.0).min(CANVAS_H)))
    }

    pub fn release_buffers(&mut self) {
        self.layer = None;
        self.ui.scratch = None;
    }

    /// A short message from the executor (a file that could not be sent, say).
    pub fn flash(&mut self, good: bool, title: String, text: String) {
        if !good && self.ui.air.active() {
            self.ui.air.set_failure(&mut self.fonts, &text);
            self.ui.air.finish(false);
            self.ui.air_pending.clear();
        }
        let note = Note { icon: Some(if good { Icon::Check } else { Icon::Close }), title, text, good, w: 0.0, img: None, badge: None, avatar: None, notif: false };
        // Even with automatic opening off, the answer to something the user just did is shown.
        let keep = self.cfg.auto_expand;
        self.cfg.auto_expand = true;
        self.show_note_for(note, if good { 2.5 } else { 4.5 });
        self.cfg.auto_expand = keep;
    }

    /// True once after something changed, so the host draws only when needed.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    // ------------------------------------------------------------------------------------------------ drawing

    fn palette(&self) -> Pal {
        let mut bg = self.cfg.background();
        let mut bg2 = bg;
        let mut accent = self.cfg.accent_rgb();
        // With lyrics on, the island wears the cover's colours (eased in and out over ~0.7 s).
        let e = smooth(self.ui.theme_t);
        if e > 0.001 {
            if let Some((_, [tb, tb2, ta])) = &self.ui.theme {
                bg = mix(bg, *tb, e);
                bg2 = mix(bg2, *tb2, e);
                accent = mix(accent, *ta, e);
            }
        }
        let light = luma(bg) > 0.55;
        let fg: Rgb = if light { [24, 24, 28] } else { [255, 255, 255] };
        // Text on the accent colour: dark on light accents, white on dark ones.
        let on_accent: Rgb = if luma(accent) > 0.6 { [10, 10, 12] } else { [255, 255, 255] };
        Pal { bg, bg2, fg, accent, on_accent, chip: mix(bg, fg, 0.11), chip_hi: mix(bg, fg, 0.20) }
    }

    #[cfg(test)]
    pub fn new_canvas(&self, k: f32) -> Canvas {
        Canvas::new(CANVAS_W, CANVAS_H, k)
    }

    /// Draws the current frame into `cv` (cleared first).
    pub fn render(&mut self, cv: &mut Canvas) {
        #[cfg(test)]
        let mut profile_at = Instant::now();
        #[cfg(test)]
        { self.profile = [0.0; 4]; }
        cv.clear();
        let pressed = self.pressed.and_then(|i| self.hits.get(i)).map(|h| h.r);
        self.hits.clear();
        if self.phase == Phase::Closed && (!self.rest || self.pill().h < 0.6) {
            return;
        }
        let pal = self.palette();
        let pill = self.pill();
        // Bottom corners grow with the island (14 on a slim bar, 32 on a full card); the ears follow them.
        let shape = body_shape(pill, self.dock());
        #[cfg(test)]
        { self.profile[0] = profile_at.elapsed().as_secs_f64() * 1000.0; profile_at = Instant::now(); }
        // While a file is being carried, the pixels above and around the island are made (all but) invisible but
        // solid for hit testing, so the system's drag-and-drop reaches the window even at the very edge of the screen.
        if matches!(self.want, View::Drop) {
            cv.squircle(R::new(pill.x - 40.0, 0.0, pill.w + 80.0, pill.bottom() + 18.0), 20.0, color([0, 0, 0], 0.012), None);
        }
        // Body, hanging from the top edge, and a hairline rim so the black does not melt into a dark window.
        if let Some(p) = &shape {
            paint_body(cv, p, &pal, pill);
            cv.stroke_path(p, color(pal.fg, 0.10), 0.9, None);
        }
        #[cfg(test)]
        { self.profile[1] = profile_at.elapsed().as_secs_f64() * 1000.0; profile_at = Instant::now(); }
        let look = self.agent_look();
        if self.phase == Phase::Closed {
            // The compact island's content appears as the notch reaches its width.
            let n = self.ui.near.value.clamp(0.0, 1.0);
            if n > 0.25 {
                // A file on its way: only the send card's phone, small, so a button held for something else says nothing more.
                AirDrop::draw_hint(cv, pill, pal.fg, pal.accent, ((n - 0.25) / 0.5).clamp(0.0, 1.0));
            } else if self.ui.air.active() && !matches!(self.live(), Some(Live::Call | Live::CallEnded(_))) && !(self.ui.air_many && Self::air_batch(&self.ui, &self.model).is_some()) {
                let a = ((pill.w - PEEK.0) / (LIVE.0 - PEEK.0)).clamp(0.0, 1.0).powi(2);
                self.ui.air.draw_pill(cv, pill, self.ui.air_thumb.as_ref(), pal.fg, pal.accent, a);
            } else if let Some(l) = self.live().or(self.ui.live_last).filter(|_| self.ui.live_a > 0.0) {
                let full = if l == Live::Lyric { 200.0 } else { LIVE.0 };
                // The agent's notch can be narrower than the resting one: it appears with its height.
                // Leaving, the creature does its own exit (see `agent_look`) instead of fading with the height.
                let grown = if l == Live::Focus { (pill.h - PEEK.1) / (FOCUS.1 - PEEK.1) } else if matches!(l, Live::Agent(_) | Live::AgentDone(_)) { if look.2 > 0.0 { 1.0 } else { (pill.h - PEEK.1) / (MINI.1 - PEEK.1) } } else { (pill.w - PEEK.0) / (full - PEEK.0) };
                // A leaving creature stays solid: its exit is its shrink, not a fade.
                let fade = if look.2 > 0.0 && matches!(l, Live::Agent(_) | Live::AgentDone(_)) { 1.0 } else { smooth(self.ui.live_a) };
                let a = grown.clamp(0.0, 1.0).powi(2) * (1.0 - n * 4.0).clamp(0.0, 1.0) * fade;
                if a > 0.02 {
                    let lyric = (self.lyric_text(), self.ui.lyric_prev.clone(), smooth(self.ui.lyric_t));
                    let mut d = Draw { cv, fonts: &mut self.fonts, hits: &mut self.hits, pal: &pal, pointer: None, pressed: None };
                    draw_live(&mut d, &self.model, self.player_pc, l, pill, a, self.clock, &lyric, look, &self.ui.mosaic, &self.focus);
                }
            } else if self.focus.running() {
                // Out of the way, the timer is a line along the resting notch.
                let r = R::new(pill.x + 14.0, pill.cy() - 1.0, pill.w - 28.0, 2.0);
                cv.squircle(R::new(r.x, r.y, r.w * self.focus.fraction(Instant::now()), r.h), 1.0, color(if self.focus.on_break { SUCCESS } else { pal.accent }, 0.9), None);
            }
            if let Some(l) = self.second().or(self.ui.second_last).filter(|_| self.ui.second_a > 0.02 && n <= 0.25) {
                let b = self.bubble();
                let a = smooth(self.ui.second_a);
                if let Some(p) = body_shape(b, self.dock()) {
                    paint_body(cv, &p, &pal, b);
                    cv.stroke_path(&p, color(pal.fg, 0.10 * a), 0.9, None);
                }
                let mut d = Draw { cv, fonts: &mut self.fonts, hits: &mut self.hits, pal: &pal, pointer: None, pressed: None };
                draw_second(&mut d, &self.model, self.player_pc, l, b, a, self.clock, &self.focus);
            }
            return;
        }
        // Content, laid out at the final size and revealed by the clip.
        let p = self.content.value.clamp(0.0, 1.0);
        // The compact content does not vanish when a card opens over it (an empty black pill for a few frames): it
        // fades as the card grows, and back in under a closing card when it is still live.
        let under = if self.phase == Phase::Open { self.ui.live_last } else { self.live() };
        if let Some(l) = under.filter(|_| self.ui.live_a > 0.0) {
            let a = smooth(self.ui.live_a) * (1.0 - p * 3.0).clamp(0.0, 1.0);
            if a > 0.02 {
                let lyric = (self.lyric_text(), self.ui.lyric_prev.clone(), smooth(self.ui.lyric_t));
                let mut d = Draw { cv, fonts: &mut self.fonts, hits: &mut self.hits, pal: &pal, pointer: None, pressed: None };
                draw_live(&mut d, &self.model, self.player_pc, l, pill, a, self.clock, &lyric, look, &self.ui.mosaic, &self.focus);
                self.hits.clear();
            }
        }
        let view = self.shown.clone();
        let (vw, vh) = self.size_of(&view);
        if p >= 0.999 && (pill.w - vw).abs() < 0.5 && (pill.h - vh).abs() < 0.5 {
            // At rest (hover, a clock tick) the content is drawn straight in: no layer to clear, mask and copy.
            self.draw_view(cv, &pal, &view, ((CANVAS_W - vw) / 2.0, self.top()), pressed);
            #[cfg(test)]
            { self.profile[2] = profile_at.elapsed().as_secs_f64() * 1000.0; }
        } else if p > 0.004 {
            let mut layer = match self.layer.take() {
                Some(l) if l.width_px() == cv.width_px() && l.height_px() == cv.height_px() => l,
                _ => Canvas { pm: Pixmap::new(cv.width_px(), cv.height_px()).expect("layer"), k: cv.k },
            };
            layer.clear();
            let origin = ((CANVAS_W - vw) / 2.0, self.top());
            self.draw_view(&mut layer, &pal, &view, origin, pressed);
            #[cfg(test)]
            { self.profile[2] = profile_at.elapsed().as_secs_f64() * 1000.0; profile_at = Instant::now(); }
            // The content reaches full opacity before the island finishes growing.
            let alpha = (p * 1.35 - 0.1).clamp(0.0, 1.0);
            let scale = self.motion.content_scale + (1.0 - self.motion.content_scale) * p;
            cv.blit_area_shaped(&layer.pm, R::new(origin.0, origin.1, vw, vh).inflate(2.0), alpha, scale, pill.cx(), origin.1 + vh / 2.0, shape.as_ref());
            self.layer = Some(layer);
            #[cfg(test)]
            { self.profile[3] = profile_at.elapsed().as_secs_f64() * 1000.0; }
        }
    }

    fn draw_view(&mut self, cv: &mut Canvas, pal: &Pal, view: &View, o: (f32, f32), pressed: Option<R>) {
        let (vw, vh) = self.size_of(view);
        let body = R::new(o.0, o.1, vw, vh);
        let media = pick_media(&self.model, self.player_pc);
        let sources = (self.model.pc_media.as_ref().is_some_and(|m| m.island_allowed()), self.model.phone_media.as_ref().is_some_and(|m| m.island_allowed()));
        let key = self.song_key();
        let pv = PlayerView {
            ui: &self.ui,
            lyrics_app: self.lyrics_app(),
            with_lyrics: self.lyrics_now(),
            lines: self.ui.lyrics.as_ref().filter(|(k, _)| Some(k) == key.as_ref()).map(|(_, l)| l.as_ref()),
            volume: self.player_volume(),
        };
        let pc_ctl = (self.controls_pc(), self.cfg.modules.pc && self.model.phone_target().is_some());
        let dock = self.dock();
        let mut d = Draw { cv, fonts: &mut self.fonts, hits: &mut self.hits, pal, pointer: self.pointer, pressed };
        match view {
            View::Page(Page::Home) => draw_home(&mut d, &self.model, &self.cfg, body, media, self.seen_notifs, if self.cfg.modules.agents { self.agents } else { [Work::Gone; 2] }),
            View::Page(Page::Player) => draw_player(&mut d, body, media, sources, &pv),
            View::Page(Page::Files) => draw_files(&mut d, &self.model, body),
            View::Page(Page::Notifs) => draw_notifs(&mut d, &self.model, body, &self.ui, self.clock),
            View::Page(Page::Clipboard) => draw_clipboard(&mut d, &self.model, body, self.copied),
            View::Page(Page::Controls) => draw_controls(&mut d, &self.model, (&self.cfg.controls, &self.cfg.pc_controls), body, self.clock < self.wifi_confirm, &self.ui, pc_ctl),
            View::Page(Page::Status) => draw_status(&mut d, body, &self.ui.stats),
            View::Page(Page::Calendar) => draw_agenda(&mut d, body, self.ui.month, &self.focus),
            View::Call => draw_call(&mut d, &self.model, body),
            View::Offer => draw_offer(&mut d, &self.model, body),
            View::Ask => ask::draw(&mut d, &self.ask, body, self.clock),
            View::Transfer(id) => draw_transfer(&mut d, &self.model, body, id, self.clock, &self.ui.mosaic),
            View::Note => draw_note(&mut d, &self.note, body, self.ui.note_age),
            View::Drop => {
                let look = airdrop::Look { fg: pal.fg, accent: pal.accent, on: pal.on_accent, thumb: self.ui.air_thumb.as_ref() };
                let xf = self.ui.air_xf;
                match Self::air_batch(&self.ui, &self.model).filter(|_| xf > 0.0) {
                    Some(b) if xf >= 1.0 => draw_batch(&mut d, b, body, b.key(), &self.ui.mosaic, self.clock as f32),
                    // Fading: the group's card is drawn apart, on a body of its own, and laid over the airdrop card.
                    Some(b) => {
                        self.ui.air.draw(d.cv, d.fonts, body, &look);
                        let mut sc = match self.ui.scratch.take() {
                            Some(c) if c.width_px() == d.cv.width_px() && c.height_px() == d.cv.height_px() => c,
                            _ => Canvas { pm: Pixmap::new(d.cv.width_px(), d.cv.height_px()).expect("layer"), k: d.cv.k },
                        };
                        sc.clear();
                        if let Some(p) = body_shape(body, dock) {
                            paint_body(&mut sc, &p, d.pal, body);
                            sc.stroke_path(&p, color(d.pal.fg, 0.10), 0.9, None);
                        }
                        let mut d2 = Draw { cv: &mut sc, fonts: &mut *d.fonts, hits: &mut *d.hits, pal: d.pal, pointer: d.pointer, pressed: d.pressed };
                        draw_batch(&mut d2, b, body, b.key(), &self.ui.mosaic, self.clock as f32);
                        d.cv.blit_area(&sc.pm, body.inflate(2.0), xf, 1.0, body.cx(), body.cy(), None);
                        self.ui.scratch = Some(sc);
                    }
                    None => self.ui.air.draw(d.cv, d.fonts, body, &look),
                }
            }
        }

    }
}

/// The island's outline at size `pill`: bottom corners grow with it (14 on a slim bar, 32 on a full card), the ears follow.
fn body_shape(pill: R, dock: bool) -> Option<tiny_skia::Path> {
    if dock {
        let radius = (pill.h / 2.0).min(MAX_RADIUS);
        return super::gfx::squircle(pill, radius, super::gfx::squircle_n(radius, pill.h));
    }
    let radius = (pill.h / 2.0).min(10.0 + pill.h * 0.16).min(MAX_RADIUS);
    super::gfx::notch(pill, radius, radius * 0.68)
}

fn paint_body(cv: &mut Canvas, p: &tiny_skia::Path, pal: &Pal, pill: R) {
    if pal.bg2 != pal.bg {
        // Dark at the top, glowing with the cover's colour towards the bottom.
        cv.fill_path_vgradient(p, color(pal.bg, 1.0), color(pal.bg2, 1.0), pill.y + pill.h * 0.35, pill.y + pill.h * 1.3, None);
    } else {
        cv.fill_path(p, color(pal.bg, 1.0), None);
    }
}

/// Whether the computer's player (rather than the phone's) is the one to show.
fn pick_pc(m: &Model, pref: Option<bool>) -> bool {
    if let Some(v) = pref {
        return v;
    }
    let pc = m.pc_media.as_ref().filter(|x| x.island_allowed());
    let ph = m.phone_media.as_ref().filter(|x| x.island_allowed());
    match (pc, ph) {
        (Some(p), Some(f)) => p.playing || !f.playing,
        (Some(_), None) => true,
        _ => false,
    }
}

fn pick_media(m: &Model, pref: Option<bool>) -> Option<(&super::model::Media, bool)> {
    let pc = m.pc_media.as_ref().filter(|x| x.island_allowed());
    let ph = m.phone_media.as_ref().filter(|x| x.island_allowed());
    if pick_pc(m, pref) {
        pc.map(|x| (x, true)).or(ph.map(|x| (x, false)))
    } else {
        ph.map(|x| (x, false)).or(pc.map(|x| (x, true)))
    }
}

// ---------------------------------------------------------------------------------------------------------
// Drawing helpers

struct Pal {
    bg: Rgb,
    /// The glow at the bottom of the island (the cover's most vivid colour while lyrics are on; else `bg`).
    bg2: Rgb,
    fg: Rgb,
    accent: Rgb,
    on_accent: Rgb,
    chip: Rgb,
    chip_hi: Rgb,
}

struct Draw<'a> {
    cv: &'a mut Canvas,
    fonts: &'a mut Fonts,
    hits: &'a mut Vec<Hit>,
    pal: &'a Pal,
    pointer: Option<(f32, f32)>,
    pressed: Option<R>,
}

impl Draw<'_> {
    fn text(&mut self, s: &str, x: f32, y: f32, size: f32, w: Weight, alpha: f32) -> f32 {
        let fg = self.pal.fg;
        self.cv.text(self.fonts, s, x, y, size, w, fg, alpha)
    }

    fn text_in(&mut self, s: &str, x: f32, y: f32, max: f32, size: f32, w: Weight, alpha: f32) {
        let fit = self.fonts.fit(s, size, w, max);
        self.text(&fit, x, y, size, w, alpha);
    }

    fn hot(&self, r: R) -> bool {
        self.pointer.is_some_and(|(x, y)| r.contains(x, y))
    }

    fn is_down(&self, r: R) -> bool {
        self.pressed == Some(r)
    }

    fn add(&mut self, r: R, act: Act) {
        self.hits.push(Hit { r, act });
    }

    /// A round icon button.
    fn round(&mut self, c: (f32, f32), size: f32, ic: Icon, act: Act, bg: Option<Rgb>, fg: Rgb) {
        let r = R::new(c.0 - size / 2.0, c.1 - size / 2.0, size, size);
        let down = self.is_down(r);
        let base = bg.unwrap_or(self.pal.chip);
        let fill = if down { mix(base, self.pal.fg, 0.30) } else if self.hot(r) { mix(base, self.pal.fg, if bg.is_some() { 0.18 } else { 0.10 }) } else { base };
        if bg.is_some() || self.hot(r) || down {
            self.cv.circle(c.0, c.1, size / 2.0 - if down { 1.0 } else { 0.0 }, color(fill, 1.0), None);
        } else {
            self.cv.circle(c.0, c.1, size / 2.0, color(fill, 1.0), None);
        }
        icon(self.cv, ic, c.0, c.1, size * 0.5, color(fg, 1.0), None);
        self.add(r, act);
    }

    /// A text button (pill).
    fn pill(&mut self, r: R, label: &str, act: Act, bg: Rgb, fg: Rgb) {
        let down = self.is_down(r);
        let fill = if down { mix(bg, self.pal.fg, 0.28) } else if self.hot(r) { mix(bg, self.pal.fg, 0.16) } else { bg };
        self.cv.squircle(r, r.h / 2.0, color(fill, 1.0), None);
        let label = self.fonts.fit(label, 13.0, Weight::Medium, r.w - 14.0);
        let w = self.fonts.measure(&label, 13.0, Weight::Medium);
        self.cv.text(self.fonts, &label, r.cx() - w / 2.0, r.cy() + 4.6, 13.0, Weight::Medium, fg, 1.0);
        self.add(r, act);
    }

    fn bar(&mut self, r: R, f: f32, c: Rgb) {
        self.cv.squircle(r, r.h / 2.0, color(self.pal.fg, 0.16), None);
        let w = (r.w * f.clamp(0.0, 1.0)).max(if f > 0.0 { r.h } else { 0.0 });
        if w > 0.0 {
            self.cv.squircle(R::new(r.x, r.y, w, r.h), r.h / 2.0, color(c, 1.0), None);
        }
    }

    fn avatar(&mut self, c: (f32, f32), size: f32, label: &str) {
        self.cv.circle(c.0, c.1, size / 2.0, color(self.pal.chip_hi, 1.0), None);
        let ch = label.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
        let w = self.fonts.measure(&ch, size * 0.42, Weight::Bold);
        self.text(&ch, c.0 - w / 2.0, c.1 + size * 0.15, size * 0.42, Weight::Bold, 1.0);
    }
}

/// Smoothstep: eases in and out.
pub(super) fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Back-out ease: overshoots a little and settles (a pop).
pub(super) fn back_out(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0) - 1.0;
    1.0 + x * x * (2.7 * x + 1.7)
}

fn hsl(c: Rgb) -> (f32, f32, f32) {
    let [r, g, b] = c.map(|v| v as f32 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    if mx == mn {
        return (0.0, 0.0, l);
    }
    let d = mx - mn;
    let s = if l > 0.5 { d / (2.0 - mx - mn) } else { d / (mx + mn) };
    let h = if mx == r { (g - b) / d + if g < b { 6.0 } else { 0.0 } } else if mx == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (h * 60.0, s, l)
}

fn rgb_of(h: f32, s: f32, l: f32) -> Rgb {
    let a = s * l.min(1.0 - l);
    let f = |n: f32| {
        let k = (n + h / 30.0) % 12.0;
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round().clamp(0.0, 255.0) as u8
    };
    [f(0.0), f(8.0), f(4.0)]
}

/// The island's colours from a cover: a near-black in the cover's own hue (the most common colour), a glow and an
/// accent from its most vivid colour that is common enough. Sampled on a 32×32 grid in 4-bit buckets.
fn cover_palette(img: &Image) -> [Rgb; 3] {
    let mut buckets: HashMap<u16, (u32, [u32; 3])> = HashMap::new();
    let (w, h) = (img.w.max(1), img.h.max(1));
    for gy in 0..32u32 {
        for gx in 0..32u32 {
            let (x, y) = (gx * w / 32, gy * h / 32);
            let i = ((y * w + x) * 4) as usize;
            let Some(p) = img.data.get(i..i + 4) else { continue };
            if p[3] < 128 {
                continue;
            }
            let key = ((p[0] as u16 >> 4) << 8) | ((p[1] as u16 >> 4) << 4) | (p[2] as u16 >> 4);
            let e = buckets.entry(key).or_insert((0, [0; 3]));
            e.0 += 1;
            for k in 0..3 {
                e.1[k] += p[k] as u32;
            }
        }
    }
    let list: Vec<(u32, Rgb)> = buckets.into_values().map(|(n, s)| (n, s.map(|v| (v / n) as u8))).collect();
    let Some(&(_, base)) = list.iter().max_by_key(|x| x.0) else { return [[0, 0, 0], [0, 0, 0], [255, 255, 255]] };
    let score = |(n, c): &(u32, Rgb)| {
        let (_, s, l) = hsl(*c);
        s * (1.0 - (l - 0.55).abs()) * (*n as f32).sqrt()
    };
    let vivid = list.iter().filter(|x| x.0 >= 8).max_by(|a, b| score(a).total_cmp(&score(b))).map_or(base, |x| x.1);
    let ((bh, bs, _), (vh, vs, _)) = (hsl(base), hsl(vivid));
    [rgb_of(bh, bs.min(0.5), 0.10), rgb_of(vh, vs.min(0.6), 0.32), rgb_of(vh, vs.clamp(0.45, 0.85), 0.70)]
}

fn header(d: &mut Draw, body: R, title: &str) {
    d.text(title, body.x + PAD, body.y + 31.0, 15.5, Weight::Bold, 1.0);
}

fn back(d: &mut Draw, body: R) {
    d.round((body.right() - PAD - 15.0, body.y + 27.0), 30.0, Icon::Back, Act::Go(Page::Home), None, d.pal.fg);
}

fn draw_home(d: &mut Draw, m: &Model, cfg: &IslandConfig, body: R, media: Option<(&super::model::Media, bool)>, seen: Instant, agents: [Work; 2]) {
    let mut y = body.y + 16.0;
    if cfg.modules.status {
        // Without a phone the row is this computer (see `modules.pc`), with what it is doing.
        let pc_mode = cfg.modules.pc && m.target().is_none();
        let downloads = m.xfers.iter().filter(|x| x.local() && x.state == XState::Running).count();
        // Row of 48: the phone, its name and state, the battery; everything on the row's centre line.
        let mid = y + 24.0;
        let c = (body.x + PAD + 22.0, mid);
        match m.target().and_then(|p| m.devices.get(&p.id)) {
            // The phone itself, whole (no crop), as tall as the row.
            Some(img) => {
                let w = (48.0 * img.w as f32 / img.h as f32).min(44.0);
                let h = w * img.h as f32 / img.w as f32;
                d.cv.image(img, R::new(c.0 - w / 2.0, c.1 - h / 2.0, w, h), 6.0, 1.0, None);
            }
            None => {
                d.cv.circle(c.0, c.1, 22.0, color(d.pal.chip, 1.0), None);
                let computer = pc_mode || m.target().is_some_and(|p| !m.is_phone(&p.id));
                icon(d.cv, if computer { Icon::Desktop } else { Icon::Phone }, c.0, c.1, 22.0, color(d.pal.fg, 1.0), None);
            }
        }
        // Several devices: a floating switch on the picture's corner (the phones and the other computers).
        let choices: Vec<Option<String>> = m.choices().iter().map(|p| p.map(|p| p.id.clone())).collect();
        let multi = choices.len() > 1;
        if multi {
            d.cv.circle(c.0 + 15.0, c.1 + 14.0, 11.0, color(d.pal.accent, 1.0), None);
            icon(d.cv, Icon::Swap, c.0 + 15.0, c.1 + 14.0, 15.0, color(d.pal.chip, 1.0), None);
        }
        let tx = body.x + PAD + 58.0;
        match m.target() {
            Some(p) => {
                // The time on the right, the short date under it, on the same two lines as the phone's name and state.
                let (date, hour, min) = tools::now();
                let (time, day) = (format!("{hour}:{min:02}"), tools::short_date(date));
                let right = body.right() - PAD - 4.0;
                let col = d.fonts.measure(&time, 20.0, Weight::Bold).max(d.fonts.measure(&day, 12.5, Weight::Regular));
                let tw = d.fonts.measure(&time, 20.0, Weight::Bold);
                d.text(&time, right - tw, mid - 1.0, 20.0, Weight::Bold, 1.0);
                let dw = d.fonts.measure(&day, 12.5, Weight::Regular);
                d.text(&day, right - dw, mid + 15.0, 12.5, Weight::Regular, 0.6);
                if cfg.modules.pc {
                    d.add(R::new(right - col - 8.0, y, col + 12.0, 48.0), Act::Go(Page::Calendar));
                }
                let room = right - col - 16.0 - tx;
                d.add(R::new(body.x + PAD, y, room + 58.0, 48.0), Act::Device);
                d.text_in(&p.name, tx, mid - 3.0, room, 15.5, Weight::Bold, 1.0);
                // Which of the choices this is.
                let sub = if multi {
                    let at = choices.iter().position(|x| x.as_ref() == Some(&p.id)).unwrap_or(0) + 1;
                    format!("{} · {at}/{}", t("Conectado", "Connected"), choices.len())
                } else {
                    t("Conectado", "Connected").to_string()
                };
                let sub = sub.as_str();
                let sw = d.fonts.measure(sub, 12.5, Weight::Regular);
                d.text_in(sub, tx, mid + 15.0, room, 12.5, Weight::Regular, 0.6);
                // The battery follows the state, small: a glyph filled to the level and the number.
                if let Some(i) = m.info.get(&p.id).filter(|i| i.battery >= 0 && sw + 62.0 < room) {
                    let (bx, by, k) = (tx + sw + 16.0, mid + 10.5, 16.0 / 24.0);
                    let level = i.battery.clamp(0, 100) as f32 / 100.0;
                    icon(d.cv, Icon::Battery, bx, by, 16.0, color(d.pal.fg, 0.6), None);
                    let ink = if i.charging { SUCCESS } else if level < 0.2 { DANGER } else { d.pal.fg };
                    d.cv.squircle(R::new(bx - 7.5 * k, by - 3.5 * k, 13.0 * k * level.max(0.04), 7.0 * k), 1.0, color(ink, if i.charging || level < 0.2 { 1.0 } else { 0.6 }), None);
                    d.text(&format!("{}%", i.battery), bx + 11.0, mid + 15.0, 12.5, Weight::Regular, 0.6);
                }
            }
            None if pc_mode => {
                d.add(R::new(body.x + PAD, y, body.w - 2.0 * PAD - 84.0, 48.0), Act::Go(if downloads > 0 { Page::Files } else { Page::Calendar }));
                let mut parts: Vec<String> = Vec::new();
                for a in [Agent::Claude, Agent::Codex] {
                    if agents[a as usize] == Work::Working {
                        parts.push(format!("{} {}", a.name(), t("trabajando", "working")));
                    }
                }
                if downloads > 0 {
                    parts.push(format!("{downloads} {}", if downloads == 1 { t("descarga", "download") } else { t("descargas", "downloads") }));
                }
                let (date, hour, min) = tools::now();
                parts.insert(0, t("Este equipo", "This computer").to_string());
                let sub = parts.join(" · ");
                let time = format!("{hour}:{min:02}");
                let w = d.fonts.measure(&time, 20.0, Weight::Bold);
                d.text(&time, body.right() - PAD - 4.0 - w, mid + 7.0, 20.0, Weight::Bold, 1.0);
                d.text_in(&tools::long_date(date), tx, mid - 3.0, body.w - 2.0 * PAD - 58.0 - w - 16.0, 15.5, Weight::Bold, 1.0);
                d.text_in(&sub, tx, mid + 15.0, body.w - 2.0 * PAD - 58.0 - w - 16.0, 12.5, Weight::Regular, 0.6);
                // Added after the row: the picture switches, the rest of the row opens what it did.
                if multi {
                    d.add(R::new(body.x + PAD, y, 52.0, 48.0), Act::Device);
                }
            }
            None => {
                d.add(R::new(body.x + PAD, y, body.w - 2.0 * PAD - 84.0, 48.0), Act::Device);
                d.text(t("Sin teléfono conectado", "No phone connected"), tx, mid - 3.0, 15.5, Weight::Bold, 1.0);
                d.text(t("Abre Alero para vincular uno", "Open Alero to pair one"), tx, mid + 15.0, 12.5, Weight::Regular, 0.6);
            }
        }
        y += 62.0;
    }
    if let (true, Some((md, pc))) = (cfg.modules.player, media) {
        let r = R::new(body.x + PAD, y, body.w - 2.0 * PAD, 44.0);
        d.cv.squircle(r, 22.0, color(d.pal.chip, 1.0), None);
        d.add(r.inset(0.0, 0.0, 48.0, 0.0), Act::Go(Page::Player));
        match &md.art {
            Some(img) => d.cv.image(img, R::new(r.x + 7.0, r.y + 7.0, 30.0, 30.0), 8.0, 1.0, None),
            None => icon(d.cv, Icon::Music, r.x + 22.0, r.cy(), 18.0, color(d.pal.accent, 1.0), None),
        }
        let by = [md.artist.as_str(), md.site.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
        let label = if by.is_empty() { md.title.clone() } else { format!("{} — {by}", md.title) };
        d.text_in(&label, r.x + 47.0, r.cy() + 4.8, r.w - 47.0 - 54.0, 13.5, Weight::Medium, 1.0);
        let toggle = if pc { Act::PcMedia("toggle") } else { Act::PhoneMedia("toggle") };
        d.round((r.right() - 24.0, r.cy()), 34.0, if md.playing { Icon::Pause } else { Icon::Play }, toggle, None, d.pal.fg);
    }
    // Navigation.
    let mut items: Vec<(Icon, Page, usize)> = Vec::new();
    if cfg.modules.player {
        items.push((Icon::Music, Page::Player, 0));
    }
    if cfg.modules.send || cfg.modules.incoming {
        items.push((Icon::Send, Page::Files, 0));
    }
    if cfg.modules.notifications {
        items.push((Icon::Bell, Page::Notifs, m.unread(seen)));
    }
    if cfg.modules.clipboard {
        items.push((Icon::Clipboard, Page::Clipboard, 0));
    }
    if cfg.modules.controls {
        items.push((Icon::Sliders, Page::Controls, 0));
    }
    let n = items.len() + 1;
    let slot = (body.w - 2.0 * PAD) / n as f32;
    let cy = body.bottom() - 18.0 - 22.0;
    for (i, (ic, page, badge)) in items.into_iter().enumerate() {
        let cx = body.x + PAD + slot * (i as f32 + 0.5);
        d.round((cx, cy), 44.0, ic, Act::Go(page), None, d.pal.fg);
        if badge > 0 {
            d.cv.circle(cx + 14.0, cy - 14.0, 8.0, color(d.pal.accent, 1.0), None);
            let s = badge.min(9).to_string();
            let w = d.fonts.measure(&s, 10.5, Weight::Bold);
            let oa = d.pal.on_accent;
            d.cv.text(d.fonts, &s, cx + 14.0 - w / 2.0, cy - 10.4, 10.5, Weight::Bold, oa, 1.0);
        }
    }
    let cx = body.x + PAD + slot * (n as f32 - 0.5);
    let accent = d.pal.accent;
    let on = d.pal.on_accent;
    d.round((cx, cy), 44.0, Icon::Phone, Act::OpenApp, Some(accent), on);
}

/// What the player screen needs beyond the media itself.
struct PlayerView<'a> {
    ui: &'a Ui,
    lyrics_app: bool,
    /// Lyrics on for this player: the second column is shown.
    with_lyrics: bool,
    /// The song's lines: None while asking, Some(None) when there are none.
    lines: Option<Option<&'a crate::lyrics::Lines>>,
    volume: Option<f32>,
}

fn draw_player(d: &mut Draw, body: R, media: Option<(&super::model::Media, bool)>, (has_pc, has_phone): (bool, bool), pv: &PlayerView) {
    back(d, body);
    let Some((md, is_pc)) = media else {
        d.text(t("Reproductor", "Player"), body.x + PAD, body.y + 31.0, 15.5, Weight::Bold, 1.0);
        icon(d.cv, Icon::Music, body.cx(), body.y + 78.0, 34.0, color(d.pal.fg, 0.35), None);
        d.cv.text_centered(d.fonts, t("Nada se está reproduciendo", "Nothing is playing"), body.cx(), body.y + 122.0, 13.5, Weight::Medium, d.pal.fg, 0.7);
        return;
    };
    let ly = pv.with_lyrics;
    let x0 = body.x + 20.0;
    // The player's column: the whole card, or its left part when the lyrics take the right.
    let col_w = if ly { 272.0 } else { body.w - 40.0 };
    let right = x0 + col_w;
    let art = R::new(x0, body.y + 20.0, 72.0, 72.0);
    match &md.art {
        Some(img) => d.cv.image(img, art, 14.0, 1.0, None),
        None => {
            d.cv.squircle(art, 14.0, color(d.pal.chip_hi, 1.0), None);
            icon(d.cv, Icon::Music, art.cx(), art.cy(), art.w * 0.36, color(d.pal.fg, 0.6), None);
        }
    }
    // Where it plays is a badge on the cover's corner; when the other device has something too, it switches to it.
    let other = if is_pc { has_phone } else { has_pc };
    let (bx, by_) = (art.right() - 3.0, art.bottom() - 3.0);
    let badge = R::new(bx - 13.0, by_ - 13.0, 26.0, 26.0);
    let fill = if other && d.hot(badge) { d.pal.chip_hi } else { d.pal.chip };
    d.cv.circle(bx, by_, 13.0, color(d.pal.bg, 1.0), None);
    d.cv.circle(bx, by_, 11.0, color(fill, 1.0), None);
    icon(d.cv, if is_pc { Icon::Desktop } else { Icon::Phone }, bx, by_, 13.0, color(d.pal.fg, 0.9), None);
    if other {
        d.add(badge, Act::Source);
    }
    let tx = art.right() + 16.0;
    let tw = (if ly { right } else { body.right() - PAD - 40.0 }) - tx;
    d.text_in(&md.title, tx, art.y + 24.0, tw, 16.5, Weight::Bold, 1.0);
    // In a browser, say which site plays it ("Channel · YouTube"): the icon alone would only show the browser.
    let by = [md.artist.as_str(), md.site.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
    if !by.is_empty() {
        d.text_in(&by, tx, art.y + 44.0, tw, 13.0, Weight::Regular, 0.62);
    }
    let place = if is_pc { t("En este equipo", "On this computer") } else { t("En el teléfono", "On the phone") };
    d.text_in(place, tx, art.y + 64.0, tw, 11.5, Weight::Medium, 0.42);
    // Progress across the column, the times under its ends. Drag it to move through the song.
    let py = art.bottom() + 18.0;
    let dur = md.duration_ms;
    let pos = md.position_now();
    let f = pv.ui.seek.unwrap_or(if dur > 0 { pos as f32 / dur as f32 } else { 0.0 }).clamp(0.0, 1.0);
    let shown_pos = if pv.ui.seek.is_some() { (f as f64 * dur as f64) as i64 } else { pos };
    let track = R::new(x0, py - 2.0, col_w, 4.0);
    let grab = track.inflate(9.0);
    let active = d.hot(grab) || pv.ui.seek.is_some();
    let bar = if active { R::new(track.x, track.y - 1.0, track.w, 6.0) } else { track };
    d.cv.squircle(bar, bar.h / 2.0, color(d.pal.fg, 0.18), None);
    if f > 0.0 {
        d.cv.squircle(R::new(bar.x, bar.y, (bar.w * f).max(bar.h), bar.h), bar.h / 2.0, color(d.pal.accent, 1.0), None);
    }
    if active && dur > 0 {
        d.cv.circle(bar.x + bar.w * f, bar.cy(), 6.0, color(d.pal.accent, 1.0), None);
    }
    if dur > 0 {
        d.text(&fmt_time(shown_pos), x0, py + 18.0, 11.5, Weight::Regular, 0.55);
        let left = format!("−{}", fmt_time(dur - shown_pos));
        let w = d.fonts.measure(&left, 11.5, Weight::Regular);
        d.text(&left, right - w, py + 18.0, 11.5, Weight::Regular, 0.55);
        d.add(grab, Act::Seek);
    }
    // The transport sits together in one capsule on the left; lyrics and volume on the right.
    let cy = body.bottom() - 36.0;
    let (prev, toggle, next) = if is_pc { (Act::PcMedia("prev"), Act::PcMedia("toggle"), Act::PcMedia("next")) } else { (Act::PhoneMedia("prev"), Act::PhoneMedia("toggle"), Act::PhoneMedia("next")) };
    let (fg, bg, chip) = (d.pal.fg, d.pal.bg, d.pal.chip);
    d.cv.squircle(R::new(x0, cy - 20.0, 124.0, 40.0), 20.0, color(chip, 1.0), None);
    d.round((x0 + 22.0, cy), 30.0, Icon::Prev, prev, Some(chip), fg);
    d.round((x0 + 62.0, cy), 34.0, if md.playing { Icon::Pause } else { Icon::Play }, toggle, Some(fg), bg);
    d.round((x0 + 102.0, cy), 30.0, Icon::Next, next, Some(chip), fg);
    // The speaker button stretches to the left into a slider; the lyrics button steps aside for it.
    let v = pv.ui.vol.value.clamp(0.0, 1.2);
    let open_w = if ly { 96.0 } else { 140.0 };
    let pw = 32.0 + (open_w - 32.0) * v;
    let pill = R::new(right - pw, cy - 16.0, pw, 32.0);
    if v > 0.01 {
        d.cv.squircle(pill, 16.0, color(d.pal.chip_hi, (v * 1.6).min(1.0)), None);
        let a = ((v - 0.2) / 0.5).clamp(0.0, 1.0);
        let vt = R::new(pill.x + 14.0, cy - 2.0, (pill.w - 14.0 - 36.0).max(0.0), 4.0);
        if vt.w > 2.0 && a > 0.0 {
            let val = pv.volume.unwrap_or(0.0).clamp(0.0, 1.0);
            d.cv.squircle(vt, 2.0, color(d.pal.fg, 0.20 * a), None);
            d.cv.squircle(R::new(vt.x, vt.y, (vt.w * val).max(4.0), 4.0), 2.0, color(d.pal.accent, a), None);
            if v > 0.9 {
                d.cv.circle(vt.x + vt.w * val, vt.cy(), 6.0, color(d.pal.accent, a), None);
            }
            if v > 0.6 {
                d.add(R::new(vt.x - 6.0, cy - 12.0, vt.w + 12.0, 24.0), Act::PlayerVolume);
            }
        }
    }
    let low = pv.volume.is_some_and(|x| x < 0.34);
    let sbg = if v > 0.05 { d.pal.chip_hi } else { d.pal.chip };
    d.round((right - 16.0, cy), 32.0, if low { Icon::SpeakerLow } else { Icon::Volume }, Act::VolButton, Some(sbg), fg);
    if pv.lyrics_app {
        let lbg = if pv.ui.lyrics_on { mix(d.pal.chip_hi, d.pal.accent, 0.35) } else { d.pal.chip };
        d.round((pill.x - 24.0, cy), 32.0, Icon::Lyrics, Act::Lyrics, Some(lbg), fg);
    }
    if ly {
        draw_lyrics(d, R::new(body.x + 334.0, body.y + 14.0, body.w - 334.0 - 56.0, body.h - 28.0), pv, pos);
    }
}

/// Splits `s` into rows no wider than `max`, at most `rows` of them (the last one cut with an ellipsis).
fn wrap(fonts: &mut Fonts, s: &str, size: f32, w: Weight, max: f32, rows: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in s.split_whitespace() {
        let next = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if fonts.measure(&next, size, w) <= max || cur.is_empty() {
            cur = next;
        } else {
            out.push(std::mem::replace(&mut cur, word.to_string()));
        }
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    if out.len() > rows {
        let rest = out[rows - 1..].join(" ");
        out.truncate(rows - 1);
        out.push(fonts.fit(&rest, size, w, max));
    }
    out
}

/// The lyrics column: a third of the way down sits the sung line, larger, its words lighting up as they are sung and an
/// accent mark beside it; lines grow as they near that place and shrink as they leave it, so nothing jumps while it scrolls.
fn draw_lyrics(d: &mut Draw, area: R, pv: &PlayerView, pos: i64) {
    let status = |d: &mut Draw, msg: &str| {
        let fit = d.fonts.fit(msg, 13.5, Weight::Medium, area.w);
        d.text(&fit, area.x, area.cy() + 5.0, 13.5, Weight::Medium, 0.55);
    };
    let lines = match pv.lines {
        None => return status(d, t("Buscando la letra…", "Looking for the lyrics…")),
        Some(None) => return status(d, t("No hay letra para esta canción", "No lyrics for this song")),
        Some(Some(l)) if l.is_empty() => return status(d, t("Instrumental ♪", "Instrumental ♪")),
        Some(Some(l)) => l,
    };
    let cur = pv.ui.lyric_idx;
    let s = pv.ui.lyric_scroll.value.max(0.0);
    let base = s.floor() as usize;
    let mut blocks: Vec<(usize, f32, f32, Vec<String>)> = Vec::new();
    for i in base.saturating_sub(2)..(base + 6).min(lines.len()) {
        let near = (1.0 - (i as f32 - s).abs()).clamp(0.0, 1.0);
        let size = 13.5 + 5.0 * near;
        let text = if lines[i].1.is_empty() { "♪".to_string() } else { lines[i].1.clone() };
        let rows = wrap(d.fonts, &text, size, Weight::Bold, area.w, if near > 0.5 { 2 } else { 1 });
        blocks.push((i, near, size, rows));
    }
    let height = |size: f32, rows: usize| rows as f32 * size * 1.25 + 10.0;
    let mut top = area.y + area.h * 0.36;
    for (i, _, size, rows) in &blocks {
        if *i < base {
            top -= height(*size, rows.len());
        }
    }
    let base_h = blocks.iter().find(|b| b.0 == base).map_or(30.0, |b| height(b.2, b.3.len()));
    let mut y = top - s.fract() * base_h;
    let space = |d: &mut Draw, size: f32| d.fonts.measure(" ", size, Weight::Bold);
    for (i, near, size, rows) in &blocks {
        let (i, size) = (*i, *size);
        let row_h = size * 1.25;
        let now = Some(i) == cur;
        let past = cur.is_some_and(|c| i < c);
        let fade_at = |y: f32| ((y - area.y) / 24.0).clamp(0.0, 1.0) * ((area.bottom() - (y + row_h)) / 28.0).clamp(0.0, 1.0);
        if *near > 0.05 {
            let mark = R::new(area.x - 14.0, y + 2.0, 3.0, rows.len() as f32 * row_h - 2.0);
            d.cv.squircle(mark, 1.5, color(d.pal.accent, near * fade_at(y)), None);
        }
        // How far into the sung line we are; its words light up one by one.
        let sung = if now {
            let start = lines[i].0;
            let end = lines.get(i + 1).map_or(start + 4000, |l| l.0);
            ((pos - start) as f32 / (end - start).max(1) as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let total = rows.iter().map(|r| r.chars().count() + 1).sum::<usize>().max(1) as f32;
        let mut done = 0usize;
        let mut ry = y;
        for row in rows {
            let fade = fade_at(ry);
            let baseline = ry + size * 0.95;
            if fade > 0.01 && now {
                let mut x = area.x;
                for word in row.split(' ') {
                    let lit = (done as f32 / total) < sung;
                    x += d.text(word, x, baseline, size, Weight::Bold, if lit { 1.0 } else { 0.45 } * fade) + space(d, size);
                    done += word.chars().count() + 1;
                }
            } else if fade > 0.01 {
                d.text(row, area.x, baseline, size, Weight::Bold, if past { 0.22 } else { 0.42 } * fade);
            }
            ry += row_h;
        }
        y += height(size, rows.len());
        if y > area.bottom() + 10.0 {
            break;
        }
    }
}

fn draw_files(d: &mut Draw, m: &Model, body: R) {
    back(d, body);
    header(d, body, t("Enviar archivos", "Send files"));
    let zone = R::new(body.x + PAD, body.y + 48.0, body.w - 2.0 * PAD, 70.0);
    dashed(d, zone, d.pal.fg, 0.28);
    icon(d.cv, Icon::Send, zone.x + 34.0, zone.cy(), 26.0, color(d.pal.accent, 1.0), None);
    match m.target() {
        Some(p) => {
            d.text(t("Arrastra archivos hasta aquí", "Drag files here"), zone.x + 62.0, zone.cy() - 2.0, 13.5, Weight::Medium, 1.0);
            let sub = format!("{} {}", t("Se envían a", "Sent to"), p.name);
            d.text_in(&sub, zone.x + 62.0, zone.cy() + 16.0, zone.w - 76.0, 12.5, Weight::Regular, 0.6);
        }
        None => {
            d.text(t("Conecta un teléfono para enviar", "Connect a phone to send"), zone.x + 62.0, zone.cy() + 4.6, 13.5, Weight::Medium, 0.8);
        }
    }
    let mut y = zone.bottom() + 12.0;
    for x in m.xfers.iter().take(3) {
        draw_xfer_row(d, x, R::new(body.x + PAD, y, body.w - 2.0 * PAD, 34.0));
        y += 40.0;
    }
}

fn draw_xfer_row(d: &mut Draw, x: &super::model::Xfer, r: R) {
    let ic = match (&x.state, x.incoming) {
        (XState::Done, _) => Icon::Check,
        (XState::Failed(_), _) => Icon::Close,
        (_, true) => Icon::Download,
        _ => Icon::Send,
    };
    let col = match &x.state {
        XState::Done => SUCCESS,
        XState::Failed(_) => DANGER,
        _ => d.pal.fg,
    };
    icon(d.cv, ic, r.x + 11.0, r.cy(), 18.0, color(col, 1.0), None);
    d.text_in(&x.name, r.x + 30.0, r.y + 13.0, r.w - 30.0 - 74.0, 13.0, Weight::Medium, 1.0);
    let right = match &x.state {
        XState::Running if x.no_total() => fmt_size(x.done),
        XState::Running => format!("{}%", (x.fraction() * 100.0) as u32),
        XState::Done => t("Listo", "Done").to_string(),
        XState::Failed(_) => t("Falló", "Failed").to_string(),
    };
    let w = d.fonts.measure(&right, 12.0, Weight::Medium);
    d.text(&right, r.right() - w, r.y + 13.0, 12.0, Weight::Medium, 0.7);
    let accent = d.pal.accent;
    d.bar(R::new(r.x + 30.0, r.y + 22.0, r.w - 30.0, 4.0), x.fraction(), accent);
}

fn dashed(d: &mut Draw, r: R, c: Rgb, alpha: f32) {
    if let Some(p) = super::gfx::squircle(r, 18.0, 3.6) {
        let mut stroke = tiny_skia::Stroke { width: 1.4, line_cap: tiny_skia::LineCap::Round, ..tiny_skia::Stroke::default() };
        stroke.dash = tiny_skia::StrokeDash::new(vec![5.0, 5.0], 0.0);
        let tf = tiny_skia::Transform::from_scale(d.cv.k, d.cv.k);
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(color(c, alpha));
        paint.anti_alias = true;
        d.cv.pm.stroke_path(&p, &paint, &stroke, tf, None);
    }
}

fn draw_notifs(d: &mut Draw, m: &Model, body: R, ui: &Ui, clock: f64) {
    back(d, body);
    header(d, body, t("Notificaciones", "Notifications"));
    if ui.win_denied {
        let x = if m.notifs.is_empty() { 38.0 } else { 76.0 };
        d.round((body.right() - PAD - 15.0 - x, body.y + 27.0), 30.0, Icon::Desktop, Act::NotifCenter, None, d.pal.fg);
    }
    if !m.notifs.is_empty() {
        d.round((body.right() - PAD - 15.0 - 38.0, body.y + 27.0), 30.0, Icon::Broom, Act::NotifClear, None, d.pal.fg);
        // Where the list is, when there is more than it shows.
        let n = m.notifs.len();
        if n > NOTIF_ROWS {
            let track = R::new(body.right() - 6.5, body.y + 56.0, 3.0, body.h - 72.0);
            let h = track.h * NOTIF_ROWS as f32 / n as f32;
            d.cv.squircle(R::new(track.x, track.y + (track.h - h) * ui.notif_top as f32 / (n - NOTIF_ROWS) as f32, 3.0, h), 1.5, color(d.pal.fg, 0.28), None);
        }
    }
    if m.notifs.is_empty() {
        // Centred in the space under the header (48 .. bottom).
        let mid = body.y + 48.0 + (body.h - 48.0) / 2.0;
        icon(d.cv, Icon::Bell, body.cx(), mid - 14.0, 28.0, color(d.pal.fg, 0.3), None);
        d.cv.text_centered(d.fonts, t("Sin notificaciones", "No notifications"), body.cx(), mid + 22.0, 13.5, Weight::Medium, d.pal.fg, 0.6);
        return;
    }
    for (i, n) in m.notifs.iter().skip(ui.notif_top).take(NOTIF_ROWS).enumerate() {
        let key = n.key.as_str();
        let replying = ui.replying.as_deref() == Some(key);
        let h = if replying { 132.0 } else { 50.0 };
        let y = body.y + ui.rows.get(key).map_or(52.0 + 54.0 * i as f32, |s| s.value);
        // Sideways: a drag, a drag sliding back, or the row leaving.
        let mut off = ui.swipe.as_ref().filter(|(k, _, _)| k == key).map_or(0.0, |(_, _, o)| *o);
        if let Some(s) = ui.swipe_back.get(key) {
            off = s.value;
        }
        let mut a = (1.0 - off / 300.0).clamp(0.25, 1.0);
        let gone = ui.gone.get(key).copied();
        if let Some(p) = gone {
            // Out to the right, accelerating, and fading.
            off += (body.w - off) * p * p;
            a *= 1.0 - p;
        }
        if a < 0.01 {
            continue;
        }
        let r = R::new(body.x + 10.0 + off, y, body.w - 20.0, h);
        let hot = d.hot(r) && ui.swipe.is_none() && gone.is_none();
        if hot || replying {
            d.cv.squircle(r, 16.0, color(d.pal.chip, a), None);
        }
        let read = ui.read.contains(key);
        if !read {
            d.cv.circle(r.x + 7.0, r.y + 25.0, 3.5, color(d.pal.accent, a), None);
        }
        let c = (r.x + 30.0, r.y + 25.0);
        match (&n.avatar, m.icon(&n.pkg)) {
            (Some(av), app) => badged(d, av, 16.0, app, R::new(c.0 - 16.0, c.1 - 16.0, 32.0, 32.0), a),
            (None, Some(img)) => d.cv.image(img, R::new(c.0 - 16.0, c.1 - 16.0, 32.0, 32.0), 9.0, a, None),
            (None, None) => d.avatar(c, 32.0, &n.app),
        }
        // Actions on hover, right to left: dismiss, mark as read, reply.
        let mut right = r.right() - 8.0;
        if hot || replying {
            let (bg, fg) = (d.pal.chip_hi, d.pal.fg);
            d.round((right - 14.0, r.y + 25.0), 28.0, Icon::Close, Act::Dismiss(n.key.clone()), Some(bg), fg);
            right -= 34.0;
            if !read {
                d.round((right - 14.0, r.y + 25.0), 28.0, Icon::MailRead, Act::NotifRead(n.key.clone()), Some(bg), fg);
                right -= 34.0;
            }
            if n.replyable {
                let rbg = if replying { mix(bg, d.pal.accent, 0.35) } else { bg };
                d.round((right - 14.0, r.y + 25.0), 28.0, Icon::Reply, Act::NotifReply(n.key.clone()), Some(rbg), fg);
                right -= 34.0;
            }
        }
        let tx = r.x + 54.0;
        let tw = right - tx - 4.0;
        let ta = if read { 0.62 } else { 1.0 } * a;
        let title = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
        let title = d.fonts.fit(&title, 13.5, Weight::Bold, tw);
        let used = d.text(&title, tx, r.y + 21.0, 13.5, Weight::Bold, ta);
        if !n.title.is_empty() && !n.app.is_empty() && used + 30.0 < tw {
            d.text_in(&format!(" · {}", n.app), tx + used, r.y + 21.0, tw - used, 11.5, Weight::Medium, 0.55 * a);
        }
        match ui.replied.get(key) {
            Some(sent) => {
                icon(d.cv, Icon::Check, tx + 6.0, r.y + 34.0, 13.0, color(SUCCESS, a), None);
                let label = t("Respondiste: ", "You replied: ");
                let lw = d.cv.text(d.fonts, label, tx + 15.0, r.y + 38.0, 12.5, Weight::Bold, SUCCESS, a);
                d.text_in(sent, tx + 15.0 + lw, r.y + 38.0, tw - 15.0 - lw, 12.5, Weight::Regular, 0.65 * a);
            }
            None => d.text_in(&n.text, tx, r.y + 38.0, tw, 12.5, Weight::Regular, 0.65 * a),
        }
        if replying {
            draw_reply(d, r, n, ui, clock);
        }
        if gone.is_none() {
            d.add(R::new(r.x, r.y, r.w, 50.0), Act::NotifRow(n.key.clone()));
        }
    }
}

/// Quick answers and a field to write one, under a chat notification.
fn draw_reply(d: &mut Draw, r: R, n: &super::model::Notif, ui: &Ui, clock: f64) {
    let mut x = r.x + 54.0;
    for (i, q) in QUICK.iter().enumerate() {
        let label = t(q.0, q.1);
        let chip = R::new(x, r.y + 58.0, d.fonts.measure(label, 12.5, Weight::Medium) + 22.0, 26.0);
        if chip.right() > r.right() - 10.0 {
            break;
        }
        let bg = if d.is_down(chip) { mix(d.pal.chip_hi, d.pal.fg, 0.18) } else if d.hot(chip) { mix(d.pal.chip_hi, d.pal.fg, 0.08) } else { d.pal.chip_hi };
        d.cv.squircle(chip, 13.0, color(bg, 1.0), None);
        let fg = d.pal.fg;
        d.cv.text(d.fonts, label, chip.x + 11.0, chip.y + 17.5, 12.5, Weight::Medium, fg, 1.0);
        d.add(chip, Act::QuickReply(n.key.clone(), i));
        x = chip.right() + 6.0;
    }
    let field = R::new(r.x + 54.0, r.y + 92.0, r.w - 54.0 - 10.0, 32.0);
    d.cv.squircle(field, 16.0, color(d.pal.chip_hi, 1.0), None);
    let accent = d.pal.accent;
    if let Some(p) = super::gfx::squircle(field, 16.0, super::gfx::squircle_n(16.0, field.h)) {
        d.cv.stroke_path(&p, color(accent, 0.9), 1.4, None);
    }
    let max = field.w - 12.0 - 40.0;
    if ui.reply_text.is_empty() {
        let hint = format!("{} {}…", t("Responder a", "Reply to"), if n.title.is_empty() { &n.app } else { &n.title });
        d.text_in(&hint, field.x + 12.0, field.cy() + 4.6, max, 13.0, Weight::Regular, 0.5);
    }
    // The end of what is written, so the caret is always in view.
    let mut shown: &str = &ui.reply_text;
    while !shown.is_empty() && d.fonts.measure(shown, 13.0, Weight::Regular) > max {
        let mut it = shown.char_indices();
        it.next();
        shown = it.next().map_or("", |(i, _)| &shown[i..]);
    }
    let w = d.text(shown, field.x + 12.0, field.cy() + 4.6, 13.0, Weight::Regular, 1.0);
    if (clock * 2.0).floor() as i64 % 2 == 0 {
        d.cv.squircle(R::new(field.x + 13.0 + w, field.cy() - 8.0, 1.6, 16.0), 0.8, color(accent, 1.0), None);
    }
    let on = d.pal.on_accent;
    d.round((field.right() - 18.0, field.cy()), 26.0, Icon::Send, Act::SendReply(n.key.clone()), Some(accent), on);
}

fn draw_clipboard(d: &mut Draw, m: &Model, body: R, copied: Option<(usize, f32)>) {
    back(d, body);
    header(d, body, t("Portapapeles", "Clipboard"));
    let r = R::new(body.x + PAD, body.y + 48.0, body.w - 2.0 * PAD, 36.0);
    // Seconds since the last copy or send (the "copied" state lasts 1.3 s).
    let since = copied.map(|(i, left)| (i, 1.3 - left, left));
    let (accent, on) = (d.pal.accent, d.pal.on_accent);
    if let Some(to) = m.target() {
        let phone = m.is_phone(&to.id);
        // "Send" and "Sent" swap places: the old label leaves upwards, the new one rises.
        let e = since.filter(|s| s.0 == usize::MAX).map_or(0.0, |(_, t0, left)| smooth((t0 / 0.38).min(left / 0.38).min(1.0)));
        let down = d.is_down(r);
        let rr = if down { r.inflate(-1.5) } else { r };
        let fill = if down { mix(accent, d.pal.fg, 0.28) } else if d.hot(r) { mix(accent, d.pal.fg, 0.16) } else { accent };
        d.cv.squircle(rr, rr.h / 2.0, color(fill, 1.0), None);
        let send = if phone { t("Enviar mi portapapeles al teléfono", "Send my clipboard to the phone") } else { t("Enviar mi portapapeles al otro equipo", "Send my clipboard to the other computer") };
        let sent = if phone { t("Enviado al teléfono", "Sent to the phone") } else { t("Enviado", "Sent") };
        if e < 0.999 {
            let w = d.fonts.measure(send, 13.0, Weight::Medium);
            d.cv.text(d.fonts, send, r.cx() - w / 2.0, r.cy() + 4.6 - 12.0 * e, 13.0, Weight::Medium, on, 1.0 - e);
        }
        if e > 0.001 {
            let w = d.fonts.measure(sent, 13.0, Weight::Medium) + 20.0;
            let y = r.cy() + 12.0 * (1.0 - e);
            icon(d.cv, Icon::Check, r.cx() - w / 2.0 + 7.0, y, 15.0, color(on, e), None);
            d.cv.text(d.fonts, sent, r.cx() - w / 2.0 + 20.0, y + 4.6, 13.0, Weight::Medium, on, e);
        }
        d.add(r, Act::SendClip);
    } else {
        d.pill(r, t("Sin teléfono conectado", "No phone connected"), Act::OpenApp, d.pal.chip, d.pal.fg);
    }
    for (i, c) in m.clips.iter().enumerate() {
        let row = R::new(body.x + PAD, body.y + 96.0 + i as f32 * 38.0, body.w - 2.0 * PAD, 34.0);
        let hot = d.hot(row);
        let down = d.is_down(row);
        // Copied: the copy icon turns into a check, the row warms green and "Copied" slides in; then back.
        let (k_in, k_out) = since.filter(|s| s.0 == i).map_or((0.0, 0.0), |(_, t0, left)| ((t0 / 0.38).min(1.0), (left / 0.3).min(1.0)));
        let base = if hot { d.pal.chip_hi } else { d.pal.chip };
        let bg = mix(base, SUCCESS, 0.16 * k_in.min(k_out));
        let rr = if down { row.inflate(-1.2) } else { row };
        d.cv.squircle(rr, 17.0, color(bg, 1.0), None);
        let (ix, iy) = (row.x + 20.0, row.cy());
        let out = smooth(k_in) * k_out;
        if out < 0.999 {
            icon(d.cv, Icon::Copy, ix, iy, 16.0 * (1.0 - out), color(d.pal.fg, 1.0), None);
        }
        if out > 0.001 {
            icon(d.cv, Icon::Check, ix, iy, 16.0 * back_out(k_in) * k_out, color(SUCCESS, 1.0), None);
        }
        let tag = t("Copiado", "Copied");
        let tag_w = d.fonts.measure(tag, 12.0, Weight::Bold);
        let shown = smooth(k_in) * k_out;
        // One line whatever was copied; only its start fits.
        let line = c.text.chars().take(200).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
        d.text_in(&line, row.x + 38.0, row.cy() + 4.6, row.w - 52.0 - if shown > 0.0 { tag_w + 10.0 } else { 0.0 }, 13.0, Weight::Regular, 0.95);
        if shown > 0.001 {
            d.cv.text(d.fonts, tag, row.right() - 14.0 - tag_w + 10.0 * (1.0 - shown), row.cy() + 4.4, 12.0, Weight::Bold, SUCCESS, shown);
        }
        d.add(row, Act::CopyClip(i));
    }
    if m.clips.is_empty() {
        d.cv.text_centered(d.fonts, t("Lo que copies aparece aquí", "What you copy shows up here"), body.cx(), (r.bottom() + body.bottom()) / 2.0 + 4.4, 12.5, Weight::Regular, d.pal.fg, 0.5);
    }
}

fn tile(d: &mut Draw, r: R, ic: Icon, label: &str, on: bool, act: Act, fx: Option<&TileFx>, warm: bool) {
    let down = d.is_down(r);
    // Pressed, it sinks a little.
    let rr = if down { r.inflate(-2.0) } else { r };
    let v = fx.map_or(if on { 1.0 } else { 0.0 }, |f| f.v.value.clamp(0.0, 1.0));
    let tint = |c: Rgb, d: &Draw| if down { mix(c, d.pal.fg, 0.25) } else if d.hot(r) { mix(c, d.pal.fg, 0.14) } else { c };
    let base = tint(d.pal.chip, d);
    let accent = tint(d.pal.accent, d);
    let path = super::gfx::squircle(rr, 20.0, super::gfx::squircle_n(20.0, rr.h));
    if v >= 0.999 {
        d.cv.squircle(rr, 20.0, color(accent, 1.0), None);
    } else {
        d.cv.squircle(rr, 20.0, color(base, 1.0), None);
        if v > 0.001 {
            // The colour grows from where the tile was touched (and shrinks back to it).
            let o = fx.map_or((r.w / 2.0, r.h / 2.0), |f| f.o);
            let (cx, cy) = (r.x + o.0.clamp(0.0, r.w), r.y + o.1.clamp(0.0, r.h));
            let far = [(r.x, r.y), (r.right(), r.y), (r.x, r.bottom()), (r.right(), r.bottom())].iter().map(|(x, y)| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt()).fold(0.0f32, f32::max);
            let mask = path.as_ref().and_then(|p| d.cv.mask_path(p));
            d.cv.circle(cx, cy, far * v, color(accent, 1.0), mask.as_ref());
        }
    }
    // The torch lights up: a warm glow round the inside, once.
    if warm {
        if let (Some(f), Some(p)) = (fx, path.as_ref()) {
            if f.v.target > 0.5 && f.age < 0.9 {
                let g = (f.age / 0.3).min(1.0) * (1.0 - f.age / 0.9);
                d.cv.stroke_path(p, color([255, 228, 160], 0.85 * g), 3.0, None);
            }
        }
    }
    let fg = mix(d.pal.fg, d.pal.on_accent, smooth(v));
    // The icon jumps when it switches on, and dips when it switches off.
    let pop = match fx {
        Some(f) if f.v.target > 0.5 && f.age < 0.45 => {
            let k = f.age / 0.45;
            if k < 0.35 { 1.0 + 0.28 * (k / 0.35) } else if k < 0.7 { 1.28 - 0.34 * ((k - 0.35) / 0.35) } else { 0.94 + 0.06 * ((k - 0.7) / 0.3) }
        }
        Some(f) if f.v.target <= 0.5 && f.age < 0.35 => {
            let k = f.age / 0.35;
            if k < 0.4 { 1.0 - 0.18 * (k / 0.4) } else { 0.82 + 0.18 * ((k - 0.4) / 0.6) }
        }
        _ => 1.0,
    };
    let draw = if v > 0.5 { icon_filled } else { icon };
    draw(d.cv, ic, r.cx(), r.y + 22.0, 22.0 * pop, color(fg, 1.0), None);
    let label = d.fonts.fit(label, 12.0, Weight::Medium, r.w - 8.0);
    let w = d.fonts.measure(&label, 12.0, Weight::Medium);
    d.cv.text(d.fonts, &label, r.cx() - w / 2.0, r.y + 49.0, 12.0, Weight::Medium, fg, 1.0);
    d.add(r, act);
}

/// Every control the island can show: the app's phone controls (same keys as `controlNames` in controls.dart)
/// plus "ringer", which cycles sound, vibrate and silent.
pub const CONTROLS: [&str; 15] = ["dnd", "torch", "find", "ringer", "wifi", "bt", "rotate", "lock", "hotspot", "camBack", "camFront", "screen", "shot", "mute", "clip"];

/// Three rows of four: what fits the island's canvas.
pub const MAX_CONTROLS: usize = 12;

/// The controls the user chose (Ajustes), in their order; the adb ones only when adb reaches the phone.
fn control_keys(list: &str, adb: bool) -> Vec<&'static str> {
    list.split(',')
        .filter_map(|k| CONTROLS.into_iter().find(|x| *x == k.trim()))
        .filter(|k| adb || !matches!(*k, "wifi" | "bt" | "rotate" | "lock" | "hotspot" | "camBack" | "camFront" | "shot"))
        .take(MAX_CONTROLS)
        .collect()
}

/// Every control of this computer, in the default order.
pub const PC_CONTROLS: [&str; 10] = ["wifi", "bt", "night", "mic", "notifs", "settings", "sync", "lock", "sleep", "shot"];
/// One row to begin with: the actions are also in the state tab.
pub const PC_DEFAULT: &str = "wifi,bt,night,mic";

/// This computer's tabs, in order; the wheel walks them.
const TABS: [(Page, Icon, (&str, &str)); 3] = [
    (Page::Controls, Icon::Sliders, ("Control", "Control")),
    (Page::Status, Icon::Desktop, ("Estado", "Status")),
    (Page::Calendar, Icon::Calendar, ("Agenda", "Agenda")),
];
/// Where a tab's content begins, under the strip.
const TAB_H: f32 = 60.0;
/// Width of the agenda's calendar; the focus timer has the rest.
const CAL_W: f32 = 320.0;

/// The strip of tabs: the one on screen says its name, as in the phone app's bar.
fn tabs(d: &mut Draw, body: R, on: Page) {
    let mut x = body.x + PAD;
    let y = body.y + 10.0;
    for (p, ic, label) in &TABS {
        let here = *p == on;
        let label = t(label.0, label.1);
        let w = if here { 42.0 + d.fonts.measure(label, 13.0, Weight::Bold) } else { 34.0 };
        let r = R::new(x, y, w, 34.0);
        if here {
            d.cv.squircle(r, 17.0, color(d.pal.accent, 1.0), None);
            icon_filled(d.cv, *ic, r.x + 18.0, r.cy(), 17.0, color(d.pal.on_accent, 1.0), None);
            d.cv.text(d.fonts, label, r.x + 31.0, r.cy() + 4.7, 13.0, Weight::Bold, d.pal.on_accent, 1.0);
        } else {
            d.round((r.cx(), r.cy()), 34.0, *ic, Act::Tab(p.clone()), None, d.pal.fg);
        }
        x = r.right() + 8.0;
    }
    back(d, body);
}

/// Height the brightness slider adds under the volume's.
const BRIGHT_ROW: f32 = 34.0;

/// The ones the user chose, in their order; what only Windows has, only there.
fn pc_control_keys(list: &str) -> Vec<&'static str> {
    list.split(',')
        .filter_map(|k| PC_CONTROLS.into_iter().find(|x| *x == k.trim()))
        .filter(|k| cfg!(windows) || !matches!(*k, "wifi" | "bt" | "night" | "settings"))
        .collect()
}

/// Where the tiles end: rows of four 62-high tiles, 8 apart, under the 48 of the header.
fn controls_top(n: usize) -> f32 {
    let rows = n.div_ceil(4);
    if rows == 0 { 40.0 } else { 48.0 + rows as f32 * 70.0 - 8.0 }
}

/// The "This computer | Phone" switch (like the player's): `pc` is the side shown, `act` flips it.
fn source_switch(d: &mut Draw, x: f32, y: f32, pc: bool, act: Act) {
    let mut x = x;
    for (is_pc, label) in [(true, t("Este equipo", "This computer")), (false, t("Teléfono", "Phone"))] {
        let r = R::new(x, y, d.fonts.measure(label, 12.0, Weight::Medium) + 20.0, 22.0);
        let on = is_pc == pc;
        let (bg, fg) = if on { (d.pal.accent, d.pal.on_accent) } else { (if d.hot(r) { d.pal.chip_hi } else { d.pal.chip }, d.pal.fg) };
        d.cv.squircle(r, 11.0, color(bg, 1.0), None);
        d.cv.text(d.fonts, label, r.x + 10.0, r.y + 15.4, 12.0, Weight::Medium, fg, 1.0);
        if !on {
            d.add(r, act.clone());
        }
        x = r.right() + 6.0;
    }
}

/// This computer's controls: microphone, lock, sleep, screenshot, and the output volume with its mute.
fn draw_pc_controls(d: &mut Draw, m: &Model, list: &str, body: R, ui: &Ui) {
    let top = body.y + TAB_H;
    let mic = ui.pc_mic_muted.unwrap_or(false);
    let s = ui.pc.clone().unwrap_or_default();
    let keys = pc_control_keys(list);
    let tile_w = (body.w - 2.0 * PAD - 3.0 * 8.0) / 4.0;
    for (i, k) in keys.iter().enumerate() {
        let (fx, ic, label, on, act) = match *k {
            "wifi" => ("pcwifi", Icon::Wifi, "Wi-Fi", s.wifi == Some(true), Act::PcTool("wifi")),
            "bt" => ("pcbt", Icon::Bluetooth, "Bluetooth", s.bt == Some(true), Act::PcTool("bt")),
            "night" => ("pcnight", Icon::Night, t("Luz nocturna", "Night light"), s.night == Some(true), Act::PcTool("night")),
            "notifs" => ("pcnotifs", Icon::Bell, t("Avisos", "Notices"), false, if ui.win_denied && m.notifs.is_empty() { Act::NotifCenter } else { Act::Go(Page::Notifs) }),
            "settings" => ("pcset", Icon::Settings, t("Ajustes", "Settings"), false, Act::PcTool("settings")),
            "sync" => ("pcsync", Icon::Sync, t("Sincronizar", "Sync"), false, Act::PcTool("sync")),
            "mic" => ("pcmic", if mic { Icon::MicOff } else { Icon::Mic }, if mic { t("Mic apagado", "Mic off") } else { t("Micrófono", "Microphone") }, mic, Act::Pc("mic")),
            "lock" => ("pclock", Icon::Lock, t("Bloquear", "Lock"), false, Act::Pc("lock")),
            "sleep" => ("pcsleep", Icon::Sleep, t("Suspender", "Sleep"), false, Act::Pc("sleep")),
            _ => ("pcshot", Icon::Screenshot, t("Captura", "Screenshot"), false, Act::Pc("shot")),
        };
        let r = R::new(body.x + PAD + (i % 4) as f32 * (tile_w + 8.0), top + (i / 4) as f32 * 70.0, tile_w, 62.0);
        tile(d, r, ic, label, on, act, ui.tiles.get(fx), false);
        if *k == "notifs" && !m.notifs.is_empty() {
            d.cv.circle(r.cx() + 12.0, r.y + 13.0, 4.0, color(d.pal.accent, 1.0), None);
        }
    }
    let fg = d.pal.fg;
    let mut y = top + controls_top(keys.len()) - 48.0 + 22.0;
    let mut slider = |d: &mut Draw, ic: Icon, f: f32, act: Act, button: Option<Act>| {
        let track = R::new(body.x + PAD + 30.0, y, body.w - 2.0 * PAD - 30.0, 10.0);
        let c = (body.x + PAD + 10.0, track.cy());
        match button {
            Some(b) => d.round(c, 26.0, ic, b, None, fg),
            None => icon(d.cv, ic, c.0, c.1, 18.0, color(fg, 0.85), None),
        }
        let f = f.clamp(0.0, 1.0);
        let accent = d.pal.accent;
        d.bar(track, f, accent);
        d.cv.circle(track.x + (track.w * f).clamp(5.0, track.w - 5.0), track.cy(), 7.0, color(fg, 1.0), None);
        d.add(R::new(track.x, track.y - 10.0, track.w, track.h + 20.0), act);
        y += BRIGHT_ROW;
    };
    slider(d, if ui.pc_out_muted == Some(true) { Icon::Mute } else { Icon::Volume }, ui.pc_volume.unwrap_or(0.0), Act::PcVol, Some(Act::Pc("mute")));
    if let Some(b) = s.brightness {
        slider(d, Icon::Brightness, b, Act::PcBright, None);
    }
}

/// The month `by` months from today's.
fn calendar_month(by: i32) -> (i32, u32) {
    let (today, ..) = tools::now();
    tools::shift(today.year, today.month, by)
}

/// How this computer is doing (its controls are on the Controls page).
fn draw_status(d: &mut Draw, body: R, s: &Stats) {
    tabs(d, body, Page::Status);
    let part = |v: Option<(u64, u64)>| v.filter(|(_, t)| *t > 0).map(|(u, t)| u as f32 / t as f32);
    let gb = |v: Option<(u64, u64)>| v.map_or(String::new(), |(u, t)| format!("{:.0}/{:.0} GB", u as f64 / (1u64 << 30) as f64, t as f64 / (1u64 << 30) as f64));
    let mut rings: Vec<(&str, Option<f32>, String, Rgb)> = Vec::new();
    let load = |f: Option<f32>, accent: Rgb| if f.is_some_and(|f| f > 0.9) { DANGER } else { accent };
    let accent = d.pal.accent;
    if let Some((level, charging)) = s.battery {
        let f = level.min(100) as f32 / 100.0;
        let c = if charging { SUCCESS } else if f < 0.2 { DANGER } else { accent };
        rings.push((t("Batería", "Battery"), Some(f), if charging { t("Cargando", "Charging").into() } else { String::new() }, c));
    }
    rings.push(("CPU", s.cpu, String::new(), load(s.cpu, accent)));
    let (ram, disk) = (part(s.ram), part(s.disk));
    rings.push((t("Memoria", "Memory"), ram, gb(s.ram), load(ram, accent)));
    rings.push((t("Disco", "Disk"), disk, gb(s.disk), load(disk, accent)));
    let w = (body.w - 2.0 * PAD) / rings.len() as f32;
    for (i, (name, f, sub, tint)) in rings.into_iter().enumerate() {
        let c = (body.x + PAD + w * (i as f32 + 0.5), body.y + TAB_H + 34.0);
        d.cv.ring(c.0, c.1, 26.0, color(d.pal.fg, 0.14), 5.0, None);
        if let Some(p) = f.filter(|f| *f > 0.004).and_then(|f| airdrop::arc(c, 26.0, -std::f32::consts::FRAC_PI_2, f.min(0.999) * std::f32::consts::TAU)) {
            d.cv.stroke_path(&p, color(tint, 1.0), 5.0, None);
        }
        let n = f.map_or("–".to_string(), |f| format!("{:.0}%", f * 100.0));
        d.cv.text_centered(d.fonts, &n, c.0, c.1 + 4.8, 13.5, Weight::Bold, d.pal.fg, 1.0);
        d.cv.text_centered(d.fonts, name, c.0, c.1 + 46.0, 12.5, Weight::Medium, d.pal.fg, 0.9);
        if !sub.is_empty() {
            d.cv.text_centered(d.fonts, &sub, c.0, c.1 + 61.0, 11.0, Weight::Regular, d.pal.fg, 0.5);
        }
    }
}

/// The month as square day tiles, Monday first: the week that holds today on a band, today filled, the days gone dimmed.
/// Beside it, the focus timer.
fn draw_agenda(d: &mut Draw, body: R, by: i32, f: &Focus) {
    tabs(d, body, Page::Calendar);
    let (today, ..) = tools::now();
    let (year, month) = calendar_month(by);
    let (fg, top) = (d.pal.fg, body.y + TAB_H);
    let cal = R::new(body.x + PAD, top, CAL_W - PAD, 0.0);
    let col = cal.w / 7.0;
    d.text(&tools::month_title(year, month), cal.x + 4.0, top + 18.0, 14.5, Weight::Bold, 1.0);
    d.round((cal.right() - col * 0.5, top + 13.0), 26.0, Icon::Forward, Act::Month(1), None, fg);
    d.round((cal.right() - col * 0.5 - 32.0, top + 13.0), 26.0, Icon::Back, Act::Month(-1), None, fg);
    if by != 0 {
        d.round((cal.right() - col * 0.5 - 64.0, top + 13.0), 26.0, Icon::Calendar, Act::Month(0), None, fg);
    }
    for (i, l) in tools::day_letters().into_iter().enumerate() {
        d.cv.text_centered(d.fonts, l, cal.x + col * (i as f32 + 0.5), top + 46.0, 10.5, Weight::Bold, fg, 0.38);
    }
    let first = tools::weekday(tools::Date { year, month, day: 1 });
    let row_y = |at: u32| top + 68.0 + 32.0 * (at / 7) as f32;
    if by == 0 {
        let cy = row_y(first + today.day - 1);
        d.cv.squircle(R::new(cal.x + 2.0, cy - 14.0, cal.w - 4.0, 28.0), 10.0, color(fg, 0.07), None);
    }
    for day in 1..=tools::days_in(year, month) {
        let at = first + day - 1;
        let (cx, cy) = (cal.x + col * ((at % 7) as f32 + 0.5), row_y(at));
        let now = by == 0 && day == today.day;
        let gone = by < 0 || (by == 0 && day < today.day);
        if now {
            d.cv.squircle(R::new(cx - 15.0, cy - 13.0, 30.0, 26.0), 9.0, color(d.pal.accent, 1.0), None);
        }
        let c = if now { d.pal.on_accent } else { fg };
        let a = if now { 1.0 } else if gone { 0.3 } else if at % 7 >= 5 { 0.55 } else { 0.92 };
        d.cv.text_centered(d.fonts, &day.to_string(), cx, cy + 4.7, 13.0, if now { Weight::Bold } else { Weight::Medium }, c, a);
    }
    let x = body.x + CAL_W + 14.0;
    d.cv.squircle(R::new(x - 7.0, top, 1.0, body.bottom() - 22.0 - top), 0.5, color(fg, 0.10), None);
    draw_focus(d, R::new(x, top, body.right() - PAD - x, body.bottom() - top), f);
}

/// The focus timer: what is left in big digits over a row of ticks that go out one by one, the length as three
/// round keys, and one wide start/pause button beside reset and skip.
fn draw_focus(d: &mut Draw, r: R, f: &Focus) {
    let now = Instant::now();
    let tint = if f.on_break { SUCCESS } else { d.pal.accent };
    let (fg, on, chip) = (d.pal.fg, d.pal.on_accent, d.pal.chip);
    let sub = if f.on_break { t("Descanso", "Break") } else if !f.running() && f.begun() { t("En pausa", "Paused") } else { t("Enfoque", "Focus") };
    d.cv.circle(r.x + 4.0, r.y + 14.0, 3.5, color(tint, if f.running() { 1.0 } else { 0.45 }), None);
    d.text(sub, r.x + 14.0, r.y + 18.5, 12.0, Weight::Medium, 0.62);
    d.text(&tools::clock_text(f.left(now)), r.x - 1.0, r.y + 62.0, 38.0, Weight::Bold, 1.0);
    let left = 1.0 - f.fraction(now);
    let (n, gap) = (24, 3.0);
    let w = (r.w - gap * (n - 1) as f32) / n as f32;
    for i in 0..n {
        let k = (left * n as f32 - i as f32).clamp(0.0, 1.0);
        let h = 8.0 + 12.0 * k;
        let tick = R::new(r.x + i as f32 * (w + gap), r.y + 94.0 - h, w, h);
        d.cv.squircle(tick, w / 2.0, color(mix(fg, tint, k), 0.16 + 0.84 * k), None);
    }
    for (i, m) in tools::WORK.into_iter().enumerate() {
        let (cx, cy) = (r.x + 17.0 + i as f32 * 44.0, r.y + 126.0);
        let key = R::new(cx - 17.0, cy - 17.0, 34.0, 34.0);
        let sel = m == f.minutes;
        let fill = if d.is_down(key) { mix(chip, fg, 0.28) } else if d.hot(key) { mix(chip, fg, 0.14) } else { chip };
        d.cv.circle(cx, cy, 17.0, color(fill, 1.0), None);
        if sel {
            d.cv.ring(cx, cy, 15.5, color(tint, 1.0), 2.0, None);
        }
        d.cv.text_centered(d.fonts, &m.to_string(), cx, cy + 4.6, 13.0, if sel { Weight::Bold } else { Weight::Medium }, fg, if sel { 1.0 } else { 0.75 });
        d.add(key, Act::FocusSet(m));
    }
    d.text("min", r.x + 3.0 * 44.0 + 2.0, r.y + 130.5, 12.0, Weight::Medium, 0.45);
    let y = r.y + 173.0;
    let go = R::new(r.x, y - 20.0, (r.w - 88.0).max(80.0), 40.0);
    let fill = if d.is_down(go) { mix(tint, fg, 0.28) } else if d.hot(go) { mix(tint, fg, 0.14) } else { tint };
    d.cv.squircle(go, 20.0, color(fill, 1.0), None);
    let label = if f.running() { t("Pausar", "Pause") } else if f.begun() { t("Seguir", "Resume") } else { t("Empezar", "Start") };
    let lw = d.fonts.measure(label, 13.0, Weight::Bold);
    let x = go.cx() - (lw + 22.0) / 2.0;
    icon(d.cv, if f.running() { Icon::Pause } else { Icon::Play }, x + 8.0, y, 16.0, color(on, 1.0), None);
    d.cv.text(d.fonts, label, x + 22.0, y + 4.6, 13.0, Weight::Bold, on, 1.0);
    d.add(go, Act::FocusToggle);
    d.round((r.right() - 62.0, y), 36.0, Icon::Reset, Act::FocusReset, Some(chip), fg);
    d.round((r.right() - 18.0, y), 36.0, Icon::Next, Act::FocusSkip, Some(chip), fg);
}

#[allow(clippy::too_many_arguments)]
fn draw_controls(d: &mut Draw, m: &Model, (list, pc_list): (&str, &str), body: R, wifi_confirm: bool, ui: &Ui, (pc, switch): (bool, bool)) {
    if pc {
        tabs(d, body, Page::Controls);
        if switch {
            // The phone's controls are one tap away.
            d.round((body.right() - PAD - 15.0 - 40.0, body.y + 27.0), 30.0, Icon::Phone, Act::ControlsSource, None, d.pal.fg);
        }
        draw_pc_controls(d, m, pc_list, body, ui);
        return;
    }
    back(d, body);
    if switch {
        source_switch(d, body.x + PAD, body.y + 16.0, pc, Act::ControlsSource);
    } else {
        header(d, body, t("Controles del teléfono", "Phone controls"));
    }
    let fx = &ui.tiles;
    let Some(id) = m.phone_target_id() else {
        d.cv.text_centered(d.fonts, t("Sin teléfono conectado", "No phone connected"), body.cx(), body.cy() + 14.0, 13.5, Weight::Medium, d.pal.fg, 0.6);
        return;
    };
    let st = m.phone.get(&id).cloned().unwrap_or_default();
    let radios = m.adb.get(&id).copied();
    let r = radios.unwrap_or_default();
    let keys = control_keys(list, radios.is_some());
    let tile_w = (body.w - 2.0 * PAD - 3.0 * 8.0) / 4.0;
    for (i, k) in keys.iter().enumerate() {
        let (ic, label, on, act) = match *k {
            "dnd" => (Icon::Moon, t("No molestar", "Do not disturb"), st.dnd, Act::Toggle("dnd")),
            "torch" => (Icon::Torch, t("Linterna", "Flashlight"), st.torch, Act::Toggle("torch")),
            "find" => (Icon::Find, t("Buscar", "Find"), st.finding, Act::Toggle("find")),
            "ringer" => {
                let label = match st.ringer.as_str() {
                    "silent" => t("Silencio", "Silent"),
                    "vibrate" => t("Vibrar", "Vibrate"),
                    _ => t("Sonido", "Sound"),
                };
                (Icon::Volume, label, st.ringer == "silent" || st.ringer == "vibrate", Act::Ringer)
            }
            "wifi" => (Icon::Wifi, if wifi_confirm { t("¿Apagar?", "Turn off?") } else { "Wi-Fi" }, r.wifi, Act::Adb("wifi")),
            "bt" => (Icon::Bluetooth, "Bluetooth", r.bt, Act::Adb("bt")),
            "rotate" => (Icon::Rotate, t("Rotación", "Rotation"), r.rotate, Act::Adb("rotate")),
            "lock" => (Icon::Lock, t("Bloquear", "Lock"), false, Act::Adb("lock")),
            "hotspot" => (Icon::Router, t("Zona Wi-Fi", "Hotspot"), false, Act::Adb("hotspot")),
            "camBack" => (Icon::Camera, t("Trasera", "Rear"), false, Act::App("camBack")),
            "camFront" => (Icon::CameraSwitch, t("Frontal", "Front"), false, Act::App("camFront")),
            "screen" => (Icon::Cast, t("Ver pantalla", "View screen"), false, Act::App("screen")),
            "shot" => (Icon::Screenshot, t("Captura", "Screenshot"), false, Act::App("shot")),
            "mute" => (Icon::Mute, t("Silenciar", "Mute"), st.ringer == "silent", Act::Mute),
            _ => (Icon::ClipSend, t("Portapapeles", "Clipboard"), false, Act::SendClip),
        };
        let (col, row) = (i % 4, i / 4);
        tile(d, R::new(body.x + PAD + col as f32 * (tile_w + 8.0), body.y + 48.0 + row as f32 * 70.0, tile_w, 62.0), ic, label, on, act, fx.get(k), *k == "torch");
    }
    let y = body.y + controls_top(keys.len()) + 22.0;
    // Media volume.
    let track = R::new(body.x + PAD + 30.0, y, body.w - 2.0 * PAD - 30.0, 10.0);
    icon(d.cv, Icon::Volume, body.x + PAD + 10.0, track.cy(), 20.0, color(d.pal.fg, 0.85), None);
    let f = st.media as f32 / st.media_max.max(1) as f32;
    let accent = d.pal.accent;
    d.bar(track, f, accent);
    d.cv.circle(track.x + (track.w * f.clamp(0.0, 1.0)).clamp(5.0, track.w - 5.0), track.cy(), 7.0, color(d.pal.fg, 1.0), None);
    d.add(track.inflate(8.0), Act::Volume);
    d.text(t("Volumen multimedia", "Media volume"), body.x + PAD + 30.0, track.bottom() + 17.0, 12.5, Weight::Regular, 0.5);
}

/// The closed island while something lives in it: left, what it is; right, its state. `a`: how much is shown.
/// The closed island's picture of what plays: the cover (decoded once per song, see `run.rs`) with the source app's
/// icon on its corner; no cover: the app's icon alone; neither: a music note.
fn draw_cover(d: &mut Draw, md: Option<&super::model::Media>, left: R, a: f32) {
    match (md.and_then(|x| x.art.as_ref()), md.and_then(|x| x.icon.as_ref())) {
        (Some(art), app) => badged(d, art, 7.0, app, left, a),
        (None, Some(app)) => d.cv.image(app, left, 6.0, a, None),
        (None, None) => icon(d.cv, Icon::Music, left.cx(), left.cy(), 18.0, color(d.pal.fg, a), None),
    }
}

/// A picture (a cover, a contact's photo) with the app's icon on its bottom-right corner, ringed in the island's colour.
fn badged(d: &mut Draw, pic: &Image, radius: f32, app: Option<&Image>, r: R, a: f32) {
    d.cv.image(pic, r, radius, a, None);
    if let Some(app) = app {
        let s = (r.w * 0.5).round().max(14.0);
        let b = R::new(r.right() - s + 4.0, r.bottom() - s + 4.0, s, s);
        d.cv.squircle(b.inflate(1.5), s * 0.32, color(d.pal.bg, a), None);
        d.cv.image(app, b, s * 0.21, a, None);
    }
}

/// Width of the compact player's waveform (six bars).
const WAVE_W: f32 = 6.0 * 4.6 - 2.2;

/// The song's colour, from its cover: a 24×24 sample, more saturated and never too dark to read on black.
fn cover_tint(img: &super::gfx::Image) -> Option<Rgb> {
    let (w, h) = (img.w as usize, img.h as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let mut acc = [0f32; 3];
    let mut n = 0f32;
    for sy in 0..24 {
        for sx in 0..24 {
            let i = ((sy * h / 24) * w + sx * w / 24) * 4;
            let px = &img.data[i..i + 4];
            // Near-black and near-white pixels (borders, text) say little about the colour.
            let (hi, lo) = (px[0].max(px[1]).max(px[2]), px[0].min(px[1]).min(px[2]));
            if px[3] < 128 || hi < 30 || lo > 230 {
                continue;
            }
            let weight = 1.0 + (hi - lo) as f32 / 64.0;
            for c in 0..3 {
                acc[c] += px[c] as f32 * weight;
            }
            n += weight;
        }
    }
    if n == 0.0 {
        return None;
    }
    let m = acc.map(|v| v / n);
    let grey = (m[0] + m[1] + m[2]) / 3.0;
    let sat = m.map(|v| grey + (v - grey) * 1.7);
    // Lift dark covers so the bars glow on the black body.
    let top = sat.iter().cloned().fold(1.0f32, f32::max);
    let lift = if top < 200.0 { 200.0 / top } else { 1.0 };
    Some(sat.map(|v| (v * lift).clamp(0.0, 255.0) as u8))
}

/// The music's waveform (Dynamic Island style): `n` slim bars around `cx`, taller in the middle and brighter there,
/// each rising and falling at its own pace (three waves per bar, so it never reads as a loop).
#[allow(clippy::too_many_arguments)]
fn waveform(d: &mut Draw, cx: f32, cy: f32, n: usize, max_h: f32, tint: Rgb, clock: f64, a: f32) {
    // On whole device pixels: a slim bar on a half pixel blurs thinner than its neighbours and shimmers.
    let px = d.cv.k;
    let snap = |v: f32| (v * px).round() / px;
    let (w, step) = (snap(2.4).max(1.0 / px), 4.6);
    let x0 = cx - (n as f32 * step - 2.2) / 2.0;
    let t = clock as f32;
    for i in 0..n {
        let k = i as f32;
        let env = (std::f32::consts::PI * (k + 0.5) / n as f32).sin().powf(0.7);
        let wave = 0.5 + 0.28 * (t * (5.3 + k * 1.1) + k * 1.9).sin() + 0.14 * (t * (8.9 - k * 0.7) + k * 2.6).sin() + 0.08 * (t * 13.1 + k * 4.2).sin();
        let h = snap(3.0 + (max_h - 3.0) * env * wave.clamp(0.08, 1.0));
        let x = snap(x0 + k * step);
        d.cv.squircle(R::new(x, snap(cy - h / 2.0), w, h), w / 2.0, color(tint, a * (0.45 + 0.55 * env)), None);
    }
}

/// The second bubble's content. Music: only its waveform, in the cover's colour. The timer: its ring. Anything else:
/// one glyph.
#[allow(clippy::too_many_arguments)]
fn draw_second(d: &mut Draw, m: &Model, pref: Option<bool>, l: Live, b: R, a: f32, clock: f64, focus: &Focus) {
    let c = (b.cx(), b.y + b.h / 2.0);
    let r = b.h * 0.3;
    let glyph = |d: &mut Draw, ic: Icon, tint: Rgb| icon(d.cv, ic, c.0, c.1, r * 1.5, color(tint, a), None);
    let tau = std::f32::consts::TAU;
    let top = -std::f32::consts::FRAC_PI_2;
    match l {
        Live::Media | Live::Lyric => {
            let tint = pick_media(m, pref).and_then(|(md, _)| md.art.as_ref()).and_then(cover_tint).unwrap_or(d.pal.accent);
            waveform(d, c.0, c.1, 5, b.h * 0.52, tint, clock, a);
        }
        Live::Focus | Live::FocusEnd(_) => {
            let tint = if focus.on_break { SUCCESS } else { d.pal.accent };
            d.cv.ring(c.0, c.1, r, color(d.pal.fg, 0.16 * a), 2.4, None);
            if let Some(p) = airdrop::arc(c, r, top, (1.0 - focus.fraction(Instant::now())).max(0.02) * tau) {
                d.cv.stroke_path(&p, color(tint, a), 2.4, None);
            }
        }
        Live::Call | Live::CallEnded(_) => glyph(d, Icon::Call, SUCCESS),
        Live::Xfer => glyph(d, Icon::Send, d.pal.accent),
        Live::Charging(_) => glyph(d, Icon::Bolt, SUCCESS),
        Live::Agent(_) | Live::AgentDone(_) => glyph(d, Icon::Desktop, d.pal.fg),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_live(d: &mut Draw, m: &Model, pref: Option<bool>, l: Live, pill: R, a: f32, clock: f64, lyric: &(String, String, f32), look: (f32, f32, f32), mo: &Mosaic, focus: &Focus) {
    let cy = pill.cy();
    match l {
        Live::Focus => {
            let now = Instant::now();
            let tint = if focus.on_break { SUCCESS } else { d.pal.accent };
            let c = (pill.x + 20.0, cy);
            d.cv.ring(c.0, c.1, 8.0, color(d.pal.fg, 0.16 * a), 2.4, None);
            if let Some(p) = airdrop::arc(c, 8.0, -std::f32::consts::FRAC_PI_2, (1.0 - focus.fraction(now)).max(0.02) * std::f32::consts::TAU) {
                d.cv.stroke_path(&p, color(tint, a), 2.4, None);
            }
            let s = tools::clock_text(focus.left(now));
            let w = d.fonts.measure(&s, 15.0, Weight::Bold);
            d.cv.text(d.fonts, &s, pill.right() - 18.0 - w, cy + 5.2, 15.0, Weight::Bold, d.pal.fg, a);
        }
        Live::FocusEnd(worked) => {
            let c = (pill.x + 24.0, cy);
            d.cv.circle(c.0, c.1, 11.0, color(SUCCESS, a), None);
            icon(d.cv, Icon::Check, c.0, c.1, 14.0, color([255, 255, 255], a), None);
            let s = if worked { t("Buen trabajo: toca descansar", "Well done: time for a break") } else { t("Fin del descanso", "Break is over") };
            let s = d.fonts.fit(s, 15.0, Weight::Medium, pill.right() - 16.0 - (pill.x + 44.0));
            d.cv.text(d.fonts, &s, pill.x + 44.0, cy + 5.2, 15.0, Weight::Medium, d.pal.fg, a);
        }
        Live::Lyric => {
            draw_cover(d, pick_media(m, pref).map(|(md, _)| md), R::new(pill.x + 10.0, cy - 13.0, 26.0, 26.0), a);
            let (now, before, e) = (&lyric.0, &lyric.1, lyric.2);
            let (x, max) = (pill.x + 48.0, pill.w - 48.0 - 18.0);
            // The old line leaves upwards while the new one rises into place.
            if e < 1.0 && !before.is_empty() {
                let old = d.fonts.fit(before, 15.0, Weight::Medium, max);
                d.cv.text(d.fonts, &old, x, cy + 5.2 - 14.0 * e, 15.0, Weight::Medium, d.pal.fg, a * (1.0 - e).powi(2));
            }
            let line = d.fonts.fit(now, 15.0, Weight::Medium, max);
            d.cv.text(d.fonts, &line, x, cy + 5.2 + 14.0 * (1.0 - e), 15.0, Weight::Medium, d.pal.fg, a * e * e);
        }
        Live::Media => {
            let left = R::new(pill.x + 10.0, cy - 13.0, 26.0, 26.0);
            let md = pick_media(m, pref).map(|(md, _)| md);
            draw_cover(d, md, left, a);
            if let Some(md) = md {
                let title = if md.title.is_empty() { &md.artist } else { &md.title };
                let x = left.right() + 12.0;
                let max = pill.right() - 14.0 - WAVE_W - 12.0 - x;
                let line = d.fonts.fit(title, 15.0, Weight::Medium, max);
                d.cv.text(d.fonts, &line, x, cy + 5.2, 15.0, Weight::Medium, d.pal.fg, a);
            }
            let tint = md.and_then(|md| md.art.as_ref()).and_then(cover_tint).unwrap_or(d.pal.accent);
            waveform(d, pill.right() - 14.0 - WAVE_W / 2.0, cy, 6, 18.0, tint, clock, a);
        }
        Live::Xfer => {
            let Some(b) = m.batches.shown(clock, LINGER) else { return };
            // The first files' tiles stacked at the left; the text and the ring as for any other group.
            mo.draw_stack(d.cv, b, pill.x + 14.0, cy, &mosaic::Look { fg: d.pal.fg, bg: d.pal.bg, chip: d.pal.chip, accent: d.pal.accent, on: d.pal.on_accent }, a);
            let c = (pill.right() - 20.0, cy);
            let x = pill.x + 14.0 + 22.0 + 12.0 * (b.n().min(3) - 1) as f32 + 10.0;
            let text = if !b.closed { format!("{} · {}/{}", b.title(), b.finished(), b.n()) } else if b.failed() == 0 { b.sent() } else { b.partial() };
            let line = d.fonts.fit(&text, 15.0, Weight::Medium, c.0 - 16.0 - x);
            d.cv.text(d.fonts, &line, x, cy + 5.2, 15.0, Weight::Medium, d.pal.fg, a);
            d.cv.ring(c.0, c.1, 8.5, color(d.pal.fg, 0.16 * a), 2.4, None);
            let pop = mo.done_pop().clamp(0.0, 1.12);
            if b.closed && b.failed() == 0 && pop > 0.01 {
                // Over: a tick bounces in the ring.
                d.cv.circle(c.0, c.1, 9.0 * pop, color(d.pal.accent, a), None);
                icon(d.cv, Icon::Check, c.0, c.1, 12.0 * pop, color(d.pal.on_accent, a), None);
            } else if let Some(p) = airdrop::arc(c, 8.5, -std::f32::consts::FRAC_PI_2, b.fraction().clamp(0.0, 1.0).max(0.04) * std::f32::consts::TAU) {
                d.cv.stroke_path(&p, color(if b.closed { DANGER } else { d.pal.accent }, a), 2.4, None);
            }
        }
        Live::Call => {
            let Some((_, c)) = m.call() else { return };
            // The phone in a green dot with a ring that keeps spreading from it: the call goes on.
            let (cx, k) = (pill.x + 24.0, (clock * 0.8).fract() as f32);
            d.cv.ring(cx, cy, 11.0 + 6.5 * k, color(SUCCESS, a * 0.7 * (1.0 - k)), 2.0, None);
            d.cv.circle(cx, cy, 11.0, color(SUCCESS, a), None);
            icon(d.cv, Icon::Call, cx, cy, 13.0, color([255, 255, 255], a), None);
            let right = match c.since {
                Some(s) => fmt_time(s.elapsed().as_millis() as i64),
                None => t("Entrante", "Incoming").to_string(),
            };
            let rw = d.fonts.measure(&right, 15.0, Weight::Bold);
            d.cv.text(d.fonts, &right, pill.right() - 16.0 - rw, cy + 5.2, 15.0, Weight::Bold, SUCCESS, a);
            let mut end = pill.right() - 16.0 - rw - 10.0;
            if c.muted {
                icon(d.cv, Icon::MicOff, end - 8.0, cy, 15.0, color(DANGER, a), None);
                end -= 22.0;
            }
            let name = if c.name.is_empty() { t("Llamada", "Call").to_string() } else { c.name.clone() };
            let line = d.fonts.fit(&name, 15.0, Weight::Medium, end - (pill.x + 44.0));
            d.cv.text(d.fonts, &line, pill.x + 44.0, cy + 5.2, 15.0, Weight::Medium, d.pal.fg, a);
        }
        Live::CallEnded(secs) => {
            let cx = pill.x + 24.0;
            d.cv.circle(cx, cy, 11.0, color(DANGER, a), None);
            icon(d.cv, Icon::CallEnd, cx, cy, 13.0, color([255, 255, 255], a), None);
            d.cv.text(d.fonts, t("Llamada finalizada", "Call ended"), pill.x + 44.0, cy + 5.2, 15.0, Weight::Medium, d.pal.fg, a);
            if secs >= 0 {
                let s = fmt_time(secs * 1000);
                let w = d.fonts.measure(&s, 15.0, Weight::Bold);
                d.cv.text(d.fonts, &s, pill.right() - 16.0 - w, cy + 5.2, 15.0, Weight::Bold, d.pal.fg, a * 0.6);
            }
        }
        Live::Charging(level) => {
            icon(d.cv, Icon::Bolt, pill.x + 22.0, cy, 20.0, color(SUCCESS, a), None);
            d.cv.text(d.fonts, t("Cargando", "Charging"), pill.x + 38.0, cy + 5.2, 15.0, Weight::Medium, d.pal.fg, a);
            if level >= 0 {
                let s = format!("{level}%");
                let w = d.fonts.measure(&s, 15.0, Weight::Bold);
                d.cv.text(d.fonts, &s, pill.right() - 16.0 - w, cy + 5.2, 15.0, Weight::Bold, SUCCESS, a);
            }
        }
        Live::Agent(ag) | Live::AgentDone(ag) => {
            let done = matches!(l, Live::AgentDone(_));
            let (age, mini, out) = look;
            let left = R::new(pill.x + 11.0, cy - 11.0, 26.0, 22.0);
            match ag {
                Agent::Claude => claude_mascot(d, left, age, done, out, a),
                Agent::Codex => codex_glyph(d, left, age, done, out, a),
            }
            // The words go first when it leaves.
            let a = a * (1.0 - out * 3.0).clamp(0.0, 1.0);
            // The line fades as the notch folds into the creature and its dots.
            let ta = a * (1.0 - mini);
            let x = left.right() + 11.0;
            if ta > 0.02 {
                let msg = format!("{} {}", ag.name(), if done { t("terminó", "finished") } else { t("trabajando…", "working…") });
                let line = d.fonts.fit(&msg, 15.0, Weight::Medium, pill.right() - 44.0 - x);
                d.cv.text(d.fonts, &line, x, cy + 5.2, 15.0, Weight::Medium, d.pal.fg, ta);
            }
            if done {
                icon(d.cv, Icon::Check, pill.right() - 24.0, cy, 18.0, color(SUCCESS, a * (1.0 - mini)), None);
            } else {
                // Three dots take turns at being lit.
                let tint = if ag == Agent::Claude { CLAUDE } else { d.pal.fg };
                let tick = (clock * 3.0) as u32;
                // Never over the creature while the notch folds.
                let x0 = (pill.right() - 38.0).max(left.right() + 8.0);
                for i in 0..3u32 {
                    d.cv.circle(x0 + 8.0 * i as f32, cy, 2.2, color(tint, a * if (tick + i) % 3 == 0 { 1.0 } else { 0.3 }), None);
                }
            }
        }
    }
}

/// Claude Code's orange.
const CLAUDE: Rgb = [217, 119, 87];

/// Squash-and-stretch of an entrance: (x scale, y scale) for `t` seconds after appearing.
fn pop(t: f32) -> (f32, f32) {
    let p = (t / 0.4).clamp(0.0, 1.0);
    let (s, w) = (back_out(p), (p * std::f32::consts::PI).sin() * 0.14);
    (s * (1.0 + w), s * (1.0 - w))
}

/// The way out, `o` 0..1: a quick squash and stretch, then it shrinks to nothing.
fn gone(o: f32) -> (f32, f32) {
    let s = 1.0 - smooth(((o - 0.15) / 0.85).clamp(0.0, 1.0));
    let w = (o * std::f32::consts::PI * 2.0).sin() * 0.18 * (1.0 - o);
    (s * (1.0 + w), s * (1.0 - w))
}

/// How high it has hopped on its way out, in logical pixels: up toward the notch.
fn leap(o: f32) -> f32 {
    10.0 * (o * std::f32::consts::PI * 0.75).sin().max(0.0) + 6.0 * o
}

/// Height of the two hops of a celebration, in rows, `t` seconds after finishing.
fn hop(t: f32) -> f32 {
    if !(0.0..1.2).contains(&t) {
        return 0.0;
    }
    (t * 2.0 * std::f32::consts::PI / 0.6).sin().abs() * 3.0 * (1.0 - t / 1.2)
}

/// A little blocky creature in Claude's orange, drawn on whole device pixels. Working: it bobs, its legs and arms
/// alternate like typing, it blinks and now and then glances sideways as if thinking. Done: it hops with its arms up
/// and sparkles. `t`: seconds since it appeared (or finished). `out` (0..1): it hops up and shrinks back into the
/// notch as the island lets it go.
fn claude_mascot(d: &mut Draw, r: R, t: f32, done: bool, out: f32, a: f32) {
    let k = d.cv.k;
    let snap = |v: f32| (v * k).round() / k;
    let u = snap(2.0).max(1.0 / k);
    let (x0, y0) = (snap(r.cx() - 6.5 * u), snap(r.cy() - 4.5 * u));
    let (sx, sy) = if out > 0.0 { gone(out) } else if done { (1.0, 1.0) } else { pop(t) };
    let (fx, fy) = (x0 + 6.5 * u, y0 + 9.0 * u);
    let step = (t * 6.0) as i32 & 1;
    let blink = t % 3.7 < 0.14;
    // A glance every 7 s: left, right, back.
    let g = t % 7.0 - 5.6;
    let look = if done || !(0.0..1.4).contains(&g) { 0.0 } else if g < 0.5 { -1.0 } else if g < 1.0 { 1.0 } else { 0.0 };
    let jump = if out > 0.0 { leap(out) } else if done { snap(hop(t) * u) } else { 0.0 };
    let bob = if done || step == 0 { 0.0 } else { 1.0 / k };
    let up = done && t < 1.6;
    // Blocks scale around the feet while it pops in; at rest the scale is 1 and they land on whole pixels.
    let mut block = |c: f32, row: f32, w: f32, h: f32, col: Rgb| {
        let (bx, by) = (x0 + c * u, y0 + row * u - jump - bob);
        d.cv.squircle(R::new(fx + (bx - fx) * sx, fy + (by - fy) * sy, w * u * sx, h * u * sy), 0.0, color(col, a), None);
    };
    block(2.0, 0.0, 9.0, 7.0, CLAUDE);
    // Arms: typing alternately, or raised.
    let (la, ra) = if up { (0.0, 0.0) } else { (step as f32, 1.0 - step as f32) };
    block(0.0, if up { 1.0 } else { 3.0 + la }, 2.0, 2.0, CLAUDE);
    block(11.0, if up { 1.0 } else { 3.0 + ra }, 2.0, 2.0, CLAUDE);
    let ink = [28, 20, 18];
    for c in [3.0, 9.0] {
        let c = c + look;
        if up {
            // Happy eyes: a thin arch.
            block(c, 2.5, 1.0, 1.0, ink);
        } else if blink {
            block(c, 3.0, 1.0, 1.0, ink);
        } else {
            block(c, 2.0, 1.0, 2.0, ink);
        }
    }
    // Legs: when working one pair lifts on each beat.
    for (n, c) in [2.0, 4.0, 8.0, 10.0].into_iter().enumerate() {
        let lift = if done || (n as i32 & 1) as i32 != step { 0.0 } else { 1.0 };
        let (bx, by) = (x0 + c * u, y0 + (7.0 + lift) * u);
        d.cv.squircle(R::new(fx + (bx - fx) * sx, fy + (by - fy) * sy, u * sx, (2.0 - lift) * u * sy), 0.0, color(CLAUDE, a), None);
    }
    if done && t < 1.8 {
        // Sparkles: small crosses that twinkle around its head.
        let spark = [255, 232, 200];
        for (n, (cx, cy, ph)) in [(-2.0, -1.0, 0.0), (14.5, -2.0, 0.3), (13.0, 5.0, 0.6)].into_iter().enumerate() {
            let s = ((t - ph * 0.5) * 7.0 + n as f32).sin() * 0.5 + 0.5;
            if t > ph * 0.5 && s > 0.25 {
                let (px, py) = (x0 + cx * u, y0 + cy * u - jump);
                d.cv.squircle(R::new(px - u, py, u * 3.0, u), 0.0, color(spark, a * s), None);
                d.cv.squircle(R::new(px, py - u, u, u * 3.0), 0.0, color(spark, a * s), None);
            }
        }
    }
}

/// Codex: a light chip with a terminal prompt whose cursor blinks; it pops in and hops when it finishes.
fn codex_glyph(d: &mut Draw, r: R, t: f32, done: bool, out: f32, a: f32) {
    let (sx, sy) = if out > 0.0 { gone(out) } else if done { (1.0, 1.0) } else { pop(t) };
    let rise = if out > 0.0 { leap(out) } else { hop(if done { t } else { -1.0 }) * 2.0 };
    let c = R::new(r.cx() - 11.0 * sx, r.cy() - 11.0 * sy - rise, 22.0 * sx, 22.0 * sy);
    d.cv.squircle(c, 6.0, color([240, 240, 245], a), None);
    let ink = color([20, 20, 28], a);
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(c.x + 6.5 * sx, c.y + 6.5 * sy);
    pb.line_to(c.x + 11.5 * sx, c.y + 11.0 * sy);
    pb.line_to(c.x + 6.5 * sx, c.y + 15.5 * sy);
    if let Some(p) = pb.finish() {
        d.cv.stroke_path(&p, ink, 2.0, None);
    }
    if done || (t * 3.0) as u32 & 1 == 0 {
        d.cv.squircle(R::new(c.x + 12.5 * sx, c.y + 14.5 * sy, 5.0 * sx, 2.0 * sy), 1.0, ink, None);
    }
}

fn draw_call(d: &mut Draw, m: &Model, body: R) {
    let Some((_, c)) = m.call() else { return };
    let name = if c.name.is_empty() { t("Número desconocido", "Unknown number").to_string() } else { c.name.clone() };
    d.avatar((body.x + PAD + 24.0, body.cy()), 48.0, &name);
    let status = match (c.ringing, c.since) {
        (true, _) => t("Llamada entrante…", "Incoming call…").to_string(),
        (false, Some(s)) => format!("{} · {}", t("En llamada", "On a call"), fmt_time(s.elapsed().as_millis() as i64)),
        (false, None) => t("En llamada", "On a call").to_string(),
    };
    d.text_in(&name, body.x + PAD + 62.0, body.cy() - 2.0, body.w - 2.0 * PAD - 62.0 - 118.0, 15.5, Weight::Bold, 1.0);
    d.text_in(&status, body.x + PAD + 62.0, body.cy() + 16.0, body.w - 2.0 * PAD - 62.0 - 118.0, 12.5, Weight::Regular, 0.65);
    let y = body.cy();
    if c.ringing {
        d.round((body.right() - PAD - 76.0, y), 46.0, Icon::CallEnd, Act::Call("decline"), Some(DANGER), [255, 255, 255]);
        if c.can_answer {
            d.round((body.right() - PAD - 22.0, y), 46.0, Icon::Call, Act::Call("answer"), Some(SUCCESS), [255, 255, 255]);
        }
    } else {
        // Muted: the button lights up (the island's text colour), as the phone's own in-call button does.
        let (bg, fg) = if c.muted { (d.pal.fg, d.pal.bg) } else { (d.pal.chip, d.pal.fg) };
        d.round((body.right() - PAD - 76.0, y), 46.0, Icon::MicOff, Act::Call(if c.muted { "unmute" } else { "mute" }), Some(bg), fg);
        d.round((body.right() - PAD - 22.0, y), 46.0, Icon::CallEnd, Act::Call("hangup"), Some(DANGER), [255, 255, 255]);
    }
}

fn draw_offer(d: &mut Draw, m: &Model, body: R) {
    let Some(o) = m.offers.last() else { return };
    icon(d.cv, Icon::File, body.x + PAD + 14.0, body.y + 38.0, 28.0, color(d.pal.accent, 1.0), None);
    let sub = format!("{} {}", o.peer_name, t("quiere enviarte un archivo", "wants to send you a file"));
    d.text_in(&sub, body.x + PAD + 40.0, body.y + 31.0, body.w - 2.0 * PAD - 40.0, 12.5, Weight::Regular, 0.62);
    d.text_in(&o.name, body.x + PAD + 40.0, body.y + 50.0, body.w - 2.0 * PAD - 40.0, 15.0, Weight::Bold, 1.0);
    d.text(&fmt_size(o.size), body.x + PAD + 40.0, body.y + 66.0, 12.5, Weight::Regular, 0.6);
    let y = body.bottom() - 16.0 - 34.0;
    let half = (body.w - 2.0 * PAD - 10.0) / 2.0;
    let (chip, fg, accent, on) = (d.pal.chip, d.pal.fg, d.pal.accent, d.pal.on_accent);
    d.pill(R::new(body.x + PAD, y, half, 34.0), t("Rechazar", "Decline"), Act::Decline(o.id.clone()), chip, fg);
    d.pill(R::new(body.x + PAD + half + 10.0, y, half, 34.0), t("Aceptar", "Accept"), Act::Accept(o.id.clone()), accent, on);
}

/// One card for a group of files: the device that receives them filling up with the progress of all, and a tile per
/// file; one result at the end (the wave through the tiles, a tick on the device).
fn draw_batch(d: &mut Draw, b: &Batch, body: R, id: &str, mo: &Mosaic, clock: f32) {
    let (bad, over) = (b.failed(), b.closed);
    let look = mosaic::Look { fg: d.pal.fg, bg: d.pal.bg, chip: d.pal.chip, accent: d.pal.accent, on: d.pal.on_accent };
    // The device that receives is the one that fills: the phone for a send, this computer for a receive.
    let (dev, c) = (if b.incoming { airdrop::Device::Computer } else { airdrop::Device::Phone }, (body.x + 60.0, body.y + 86.0));
    let k = mo.device_scale();
    let tf = tiny_skia::Transform::from_translate(c.0, c.1).pre_scale(k, k);
    let level = if over { 1.0 } else { mo.total() };
    airdrop::draw_device(d.cv, dev, tf, level, if over || mo.reduced() { 0.0 } else { 2.4 }, clock, d.pal.fg, d.pal.accent, 0.3);
    let pop = mo.done_pop();
    if over && pop > 0.01 {
        // Over: a tick on the full screen, or a cross on its corner when some files did not make it.
        let dy = if b.incoming { -6.0 } else { 0.0 };
        if bad == 0 {
            let s = 30.0 * pop.min(1.15);
            let p = |x: f32, y: f32| (c.0 + x * s * k, c.1 + (dy + y * s) * k);
            airdrop::stroke_lines(d.cv, &[&[p(-0.32, 0.02), p(-0.08, 0.26), p(0.34, -0.24)]], color(d.pal.on_accent, pop.min(1.0)), 0.14 * s * k);
        } else {
            let (bx, by) = if b.incoming { (30.0, 13.0) } else { (20.0, 36.0) };
            let ((x, y), r) = ((c.0 + bx * k, c.1 + by * k), 10.0 * pop.min(1.15));
            d.cv.circle(x, y, r + 2.0, color([0, 0, 0], 1.0), None);
            d.cv.circle(x, y, r, color(DANGER, 1.0), None);
            icon(d.cv, Icon::Close, x, y, 12.0 * pop.min(1.15), color([255, 255, 255], pop.min(1.0)), None);
        }
    }
    let (x0, right) = (body.x + 112.0, body.right() - PAD);
    let folder = over && b.incoming && b.ok() > 0;
    let tw = right - x0 - if folder { 78.0 } else { 30.0 } - 10.0;
    // The title changes with a short cross-fade when the group ends.
    let e = if over { smooth(mo.over_age().unwrap_or(1.0) / 0.2) } else { 0.0 };
    if e < 1.0 {
        d.text_in(&b.title(), x0, body.y + 32.0, tw, 14.5, Weight::Bold, 1.0 - e);
    }
    if e > 0.0 {
        d.text_in(&if bad == 0 { b.sent() } else { b.partial() }, x0, body.y + 32.0, tw, 14.5, Weight::Bold, e);
    }
    let line = if !over {
        let k = format!("{} {} {}", b.finished(), t("de", "of"), b.n());
        if b.rate() > 0 { format!("{k} · {}/s", fmt_size(b.rate())) } else { k }
    } else if bad > 1 {
        format!("{bad} {}", t("no se completaron", "did not finish"))
    } else if bad == 1 {
        t("1 no se completó", "1 did not finish").to_string()
    } else {
        fmt_size(b.bytes().1)
    };
    d.text_in(&line, x0, body.y + 50.0, tw, 12.5, Weight::Regular, 0.62);
    if b.running() > 0 {
        d.round((right - 15.0, body.y + 28.0), 30.0, Icon::Close, Act::Cancel(id.to_string()), None, d.pal.fg);
    } else if folder {
        let (chip, fg) = (d.pal.chip, d.pal.fg);
        d.pill(R::new(right - 78.0, body.y + 14.0, 78.0, 28.0), t("Carpeta", "Folder"), Act::ShowFile(id.to_string()), chip, fg);
    }
    // Room above for a tile's hop at the end.
    mo.draw(d.cv, d.fonts, b, (x0, body.y + 67.0), c, &look);
}

fn draw_transfer(d: &mut Draw, m: &Model, body: R, id: &str, clock: f64, mo: &Mosaic) {
    if let Some(b) = m.batches.find(id).filter(|b| b.n() > 1) {
        return draw_batch(d, b, body, id, mo, clock as f32);
    }
    let Some(x) = m.xfers.iter().find(|x| x.id == id) else { return };
    // A received file that ended while another may still join: full bar, no end yet (see `Model::held`).
    let held = m.held(id);
    let shown;
    let x = if held {
        shown = super::model::Xfer { state: XState::Running, path: None, done: x.total, rate: 0, ..x.clone() };
        &shown
    } else {
        x
    };
    // A saved file: its preview (or a placeholder with its type) and what to do with it.
    if x.saved().is_some() {
        let pic = R::new(body.x + PAD, body.y + 18.0, 120.0, 120.0);
        if let Some(img) = &x.thumb {
            d.cv.image(img, pic, 14.0, 1.0, None);
        } else {
            d.cv.squircle(pic, 14.0, color(d.pal.chip, 1.0), None);
            icon(d.cv, Icon::File, pic.cx(), pic.cy() - 8.0, 40.0, color(d.pal.fg, 0.55), None);
            let ext = x.ext().to_uppercase();
            if !ext.is_empty() && ext.chars().count() <= 5 {
                d.cv.text_centered(d.fonts, &ext, pic.cx(), pic.cy() + 38.0, 13.0, Weight::Bold, d.pal.fg, 0.6);
            }
        }
        let tx = pic.right() + 14.0;
        let tw = body.right() - PAD - tx;
        let what = match x.ext().as_str() {
            _ if x.local() => t("Descarga completa", "Download complete"),
            "jpg" | "jpeg" | "png" | "webp" | "heic" | "heif" | "gif" | "bmp" | "avif" => t("Foto recibida", "Photo received"),
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "3gp" | "m4v" => t("Vídeo recibido", "Video received"),
            "pdf" | "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "odp" | "txt" | "rtf" | "csv" => t("Documento recibido", "Document received"),
            _ => t("Archivo recibido", "File received"),
        };
        d.text_in(what, tx, body.y + 36.0, tw, 12.5, Weight::Regular, 0.62);
        d.text_in(&x.name, tx, body.y + 56.0, tw, 14.5, Weight::Bold, 1.0);
        // A download never knew its total: what was written is its size.
        d.text(&fmt_size(x.total.max(x.done)), tx, body.y + 74.0, 12.5, Weight::Regular, 0.6);
        let y = pic.bottom() - 34.0;
        let tw = body.right() - PAD - tx;
        // Discarding deletes only the computer's copy: the phone keeps the original. A download is the user's own file:
        // no button here deletes it.
        let n = if x.local() { 2.0 } else { 3.0 };
        let w = (tw - 8.0 * (n - 1.0)) / n;
        let (chip, fg, accent, on) = (d.pal.chip, d.pal.fg, d.pal.accent, d.pal.on_accent);
        d.pill(R::new(tx, y, w, 34.0), t("Abrir", "Open"), Act::OpenFile(x.id.clone()), accent, on);
        d.pill(R::new(tx + w + 8.0, y, w, 34.0), t("Carpeta", "Folder"), Act::ShowFile(x.id.clone()), chip, fg);
        if !x.local() {
            d.pill(R::new(tx + 2.0 * (w + 8.0), y, w, 34.0), t("Descartar", "Discard"), Act::Discard(x.id.clone()), chip, DANGER);
        }
        return;
    }
    let to_phone = m.batches.find(&x.id).is_none_or(|b| m.is_phone(&b.peer_id));
    let ic = match (&x.state, x.incoming) {
        (XState::Done, _) => Icon::Check,
        (XState::Failed(_), _) => Icon::Close,
        (_, true) => Icon::Download,
        _ => Icon::Send,
    };
    let col = match &x.state {
        XState::Done => SUCCESS,
        XState::Failed(_) => DANGER,
        _ => d.pal.accent,
    };
    d.cv.circle(body.x + PAD + 20.0, body.cy(), 20.0, color(d.pal.chip, 1.0), None);
    icon(d.cv, ic, body.x + PAD + 20.0, body.cy(), 20.0, color(col, 1.0), None);
    let tx = body.x + PAD + 52.0;
    let tw = body.w - 2.0 * PAD - 52.0 - 38.0;
    d.text_in(&x.name, tx, body.y + 32.0, tw, 14.5, Weight::Bold, 1.0);
    let line = match &x.state {
        XState::Running => {
            let verb = if x.local() { t("Descargando", "Downloading") } else if x.incoming { t("Recibiendo", "Receiving") } else { t("Enviando", "Sending") };
            match (x.rate > 0, x.no_total()) {
                (true, true) => format!("{verb} · {} · {}/s", fmt_size(x.done), fmt_size(x.rate)),
                (true, false) => format!("{verb} · {}/s", fmt_size(x.rate)),
                (false, true) => format!("{verb} · {}", fmt_size(x.done)),
                (false, false) => verb.to_string(),
            }
        }
        XState::Done => if x.incoming { t("Archivo recibido", "File received").into() } else if to_phone { t("Enviado al teléfono", "Sent to the phone").into() } else { t("Enviado", "Sent").into() },
        XState::Failed(msg) => if msg.is_empty() { t("No se pudo completar", "Could not finish").to_string() } else { msg.clone() },
    };
    d.text_in(&line, tx, body.y + 50.0, tw, 12.5, Weight::Regular, 0.62);
    let accent = col;
    let bar = R::new(tx, body.y + 62.0, tw, 5.0);
    if x.no_total() {
        // No total to measure against: a stretch of the bar glides back and forth (a smooth triangle wave).
        d.cv.squircle(bar, bar.h / 2.0, color(d.pal.fg, 0.16), None);
        let (len, phase) = (bar.w * 0.28, (clock as f32 * 0.7).fract());
        let e = smooth(if phase < 0.5 { phase * 2.0 } else { 2.0 - phase * 2.0 });
        d.cv.squircle(R::new(bar.x + (bar.w - len) * e, bar.y, len, bar.h), bar.h / 2.0, color(accent, 1.0), None);
    } else {
        d.bar(bar, x.fraction(), accent);
    }
    if x.state == XState::Running && !x.local() && !held {
        d.round((body.right() - PAD - 15.0, body.cy()), 30.0, Icon::Close, Act::Cancel(x.id.clone()), None, d.pal.fg);
    }
}

fn draw_note(d: &mut Draw, n: &Note, body: R, age: f32) {
    // A device alert comes in by parts (the island's own content fade already runs over all of it): the phone pops,
    // the text slides in a beat later, the status badge pops last. Monochrome: white on the island's black.
    let alert = n.badge.is_some();
    let step = |from: f32, len: f32| if alert { ((age - from) / len).clamp(0.0, 1.0) } else { 1.0 };
    let (pop, text_in, badge_in) = (back_out(step(0.06, 0.34)).max(0.0), smooth(step(0.16, 0.30)), back_out(step(0.34, 0.30)).max(0.0));
    match (&n.avatar, &n.img) {
        // A chat: the sender's photo, round, with the app's logo on its corner.
        (Some(av), app) => badged(d, av, 20.0, app.as_ref(), R::new(body.x + PAD, body.cy() - 20.0, 40.0, 40.0), 1.0),
        (None, Some(img)) => d.cv.image(img, R::new(body.x + PAD, body.cy() - 20.0, 40.0, 40.0), 11.0, 1.0, None),
        (None, None) => {
            let (cx, cy) = (body.x + PAD + 20.0, body.cy());
            d.cv.circle(cx, cy, 20.0 * pop, color(d.pal.chip, 1.0), None);
            if let Some(ic) = n.icon {
                let (fg, a) = match n.badge {
                    Some(up) => (d.pal.fg, if up { 1.0 } else { 0.55 }),
                    None => (if n.good { SUCCESS } else { d.pal.fg }, 1.0),
                };
                icon(d.cv, ic, cx, cy, 20.0 * pop, color(fg, a), None);
            }
            if let Some(up) = n.badge {
                // Ringed in the island's colour so it reads over the chip.
                let (bx, by, r) = (cx + 14.0, cy + 14.0, 9.0 * badge_in);
                d.cv.circle(bx, by, r + 2.0, color(d.pal.bg, 1.0), None);
                d.cv.circle(bx, by, r, color(if up { d.pal.fg } else { d.pal.chip_hi }, 1.0), None);
                icon(d.cv, if up { Icon::Check } else { Icon::Close }, bx, by, 11.0 * badge_in, color(if up { d.pal.bg } else { d.pal.fg }, 1.0), None);
            }
        }
    }
    let (tx_alpha, slide) = (text_in, (1.0 - text_in) * 10.0);
    let tx = body.x + PAD + 52.0 + slide;
    let tw = body.w - PAD - tx + body.x;
    // Baselines that put the two lines (cap height to descender) on the icon's centre line.
    if n.text.is_empty() {
        d.text_in(&n.title, tx, body.cy() + 5.0, tw, 14.0, Weight::Bold, tx_alpha);
    } else {
        d.text_in(&n.title, tx, body.cy() - 4.5, tw, 14.0, Weight::Bold, tx_alpha);
        d.text_in(&n.text, tx, body.cy() + 13.5, tw, 12.5, Weight::Regular, 0.65 * tx_alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pb_core::engine::{Event, PeerState, PeerView};
    use serde_json::json;

    fn island() -> Island {
        let mut cfg = IslandConfig::default();
        cfg.animation = "off".into();
        Island::new(cfg)
    }

    fn run(i: &mut Island, secs: f32) {
        let mut t = 0.0;
        while t < secs {
            i.update(1.0 / 120.0);
            t += 1.0 / 120.0;
        }
    }

    fn with_phone(i: &mut Island) {
        let peer = PeerView { id: "p".into(), name: "Pixel 9a".into(), addr: String::new(), state: PeerState::Connected, trusted: true, detail: String::new() };
        i.model.feed(&Event::PeerChanged { peer });
        i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.info".into(), body: json!({"kind":"phone","battery":{"level":78,"charging":false}}) });
        i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.phone.state".into(), body: json!({"dnd":false,"torch":true,"ringer":"normal","media":6,"mediaMax":15}) });
    }

    #[test]
    fn a_button_answers_only_while_held_and_leaves_no_click_afterimage() {
        let mut i = island();
        i.model.pc_media = Some(super::super::model::Media {
            app: "Spotify".into(), title: "Test".into(), playing: true, ..Default::default()
        });
        i.open(View::Page(Page::Player), Reason::Key);
        run(&mut i, 1.0);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let button = i.hits.iter().find(|h| matches!(h.act, Act::PcMedia(_))).unwrap().r;
        i.set_pointer(Some((button.cx(), button.cy())));
        i.render(&mut cv);
        let before = cv.pm.data().to_vec();
        i.press();
        i.render(&mut cv);
        assert_ne!(before, cv.pm.data(), "a held button has immediate feedback");
        i.release();
        i.render(&mut cv);
        assert_eq!(before, cv.pm.data(), "release removes the press feedback in the same frame");
        assert!(i.take_cmds().iter().any(|c| matches!(c, Cmd::PcMedia(_))));
        i.take_dirty();
        assert!(!i.update(1.0 / 60.0).animating, "a click must not schedule decorative frames");
    }

    #[test]
    fn cached_frames_survive_buffer_release_and_dpi_changes() {
        let mut i = island();
        for k in [1.0, 2.0] {
            let mut cv = i.new_canvas(k);
            i.render(&mut cv);
            assert!(i.layer.is_none(), "a closed notch needs no content layer");
            let first = cv.pm.data().to_vec();
            i.render(&mut cv);
            assert_eq!(first, cv.pm.data(), "repeated frames preserve the pixels");
            i.release_buffers();
            i.render(&mut cv);
            assert_eq!(first, cv.pm.data(), "released buffers are rebuilt correctly");
        }
    }

    #[test]
    fn opening_and_closing_leave_no_shadow_below_the_body() {
        for k in [1.0, 1.5, 2.0] {
            let mut i = Island::new(IslandConfig::default());
            let mut cv = i.new_canvas(k);
            i.open(View::Page(Page::Home), Reason::Key);
            for frame in 0..90 {
                if frame == 45 { i.close(); }
                i.update(1.0 / 60.0);
                i.render(&mut cv);
                // Leave two logical pixels for the antialiased rim.
                let y = ((i.pill().bottom() + 2.0) * k).ceil() as usize;
                let start = (y * cv.width_px() as usize * 4).min(cv.pm.data().len());
                assert!(cv.pm.data()[start..].chunks_exact(4).all(|p| p[3] == 0), "shadow below the body: frame={frame} scale={k}");
            }
        }
    }

    #[test]
    fn player_controls_keep_a_bottom_margin() {
        for lyrics in [false, true] {
            let mut i = island();
            i.model.pc_media = Some(super::super::model::Media {
                title: "WhatsApp".into(), app: "Spotify".into(), duration_ms: 8000,
                ..Default::default()
            });
            i.set_lyrics_pref(lyrics);
            i.open(View::Page(Page::Player), Reason::Key);
            run(&mut i, 1.0);
            for k in [1.0, 1.5, 2.0] {
                let mut cv = i.new_canvas(k);
                i.render(&mut cv);
                let bottom = i.pill().bottom() - 18.0;
                let controls: Vec<_> = i.hits.iter().filter(|h| matches!(h.act, Act::PcMedia(_) | Act::VolButton | Act::Lyrics)).collect();
                assert!(controls.len() >= 4);
                for h in controls {
                    assert!(h.r.bottom() <= bottom + 0.1, "control {:?}: {:?}, bottom {bottom}, lyrics {lyrics}", h.act, h.r);
                }
            }
        }
    }

    /// Uses the real compositor without moving the pointer or taking keyboard focus.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn transition_profile() {
        use super::super::run::Host;
        let load: usize = std::env::var("ISLAND_PROFILE_LOAD").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
        let running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let workers: Vec<_> = (0..load).map(|_| {
            let running = running.clone();
            std::thread::spawn(move || {
                while running.load(std::sync::atomic::Ordering::Relaxed) {
                    std::hint::black_box((0..1000).fold(1.0f64, |a, n| (a + n as f64).sqrt()));
                }
            })
        }).collect();
        println!("cpu_load_workers={load}");
        let mut host = super::super::win::WinHost::new().expect("desktop window");
        let mon = host.monitors()[0];
        let dpi = host.dpi(mon);
        let k = dpi * ((mon.3 - mon.1) as f32 / dpi / 950.0).clamp(1.0, 1.2);
        println!("monitor={mon:?} dpi={dpi} render_scale={k}");
        let mut cfg = IslandConfig::default();
        cfg.animation = "soft".into();
        let mut i = Island::new(cfg);
        i.model.pc_media = Some(super::super::model::Media {
            app: "Spotify".into(), title: "Transition profile".into(), artist: "Alero".into(),
            playing: true, duration_ms: 180000, at: Some(Instant::now()), ..Default::default()
        });
        let scene = std::env::var("ISLAND_PROFILE_VIEW").unwrap_or_else(|_| "player".into());
        let view = match scene.as_str() {
            "home" => View::Page(Page::Home),
            "notifs" => View::Page(Page::Notifs),
            "lyrics" => View::Page(Page::Player),
            "drop" => View::Drop,
            "batch" => View::Transfer("f0".into()),
            _ => View::Page(Page::Player),
        };
        if scene == "notifs" {
            with_phone(&mut i);
            for n in 0..3 {
                i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.notif.posted".into(), body: json!({"key": format!("{n}"), "app": "WhatsApp", "title": "Ana", "text": "¿Vienes hoy? 🎧", "replyable": true}) });
            }
        }
        if scene == "lyrics" {
            i.model.pc_media.as_mut().unwrap().art = Some(super::super::gfx::Image::from_rgba(32, 32, [180, 70, 120, 255].repeat(32 * 32)).unwrap());
            i.set_lyrics_pref(true);
            i.set_lyrics("Transition profile|Alero".into(), Some(crate::lyrics::parse_lrc("[00:00.00]Una línea para comprobar el movimiento\n[00:01.50]La siguiente línea se desplaza suavemente")));
        }
        if scene == "drop" {
            with_phone(&mut i);
            i.drag(Drag::Enter);
        }
        if scene == "batch" {
            with_phone(&mut i);
            for f in 0..10 {
                let n = i.model.feed(&Event::TransferStarted { id: format!("f{f}"), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: format!("IMG_{f}.jpg"), size: 110_000, incoming: false });
                i.notices(n);
            }
        }
        println!("scene={scene}");
        let mut cv = i.new_canvas(k);
        let mut pixels = Vec::new();
        let mut render = Vec::new();
        let mut present = Vec::new();
        let mut intervals = Vec::new();
        let mut stages = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        let mut last = Instant::now();
        for frame in 0..180 {
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f32();
            last = now;
            if frame > 0 { intervals.push(dt as f64 * 1000.0); }
            if frame == 0 || frame == 100 { i.open(view.clone(), Reason::Key); }
            if frame == 65 { i.close(); }
            if scene == "drop" {
                if frame == 35 {
                    i.dropped(vec![PathBuf::from("alero-share-qa.png")]);
                    i.take_cmds();
                    let n = i.model.feed(&Event::TransferStarted { id: "qa".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "alero-share-qa.png".into(), size: 105, incoming: false });
                    i.notices(n);
                }
                if (35..140).contains(&frame) {
                    i.model.feed(&Event::TransferProgress { id: "qa".into(), done: (frame - 35) as u64, total: 105, bytes_per_sec: 60 });
                }
                if frame == 140 {
                    let n = i.model.feed(&Event::TransferFinished { id: "qa".into(), ok: true, code: String::new(), message: String::new(), path: String::new() });
                    i.notices(n);
                }
            }
            if scene == "batch" && (35..140).contains(&frame) {
                for f in 0..10u64 {
                    i.model.feed(&Event::TransferProgress { id: format!("f{f}"), done: ((frame - 35) as u64 * (900 + 40 * f)).min(110_000), total: 110_000, bytes_per_sec: 60 });
                }
            }
            if scene == "batch" && frame == 150 {
                for f in 0..10 {
                    let n = i.model.feed(&Event::TransferFinished { id: format!("f{f}"), ok: true, code: String::new(), message: String::new(), path: String::new() });
                    i.notices(n);
                }
            }
            i.update(dt);
            let start = Instant::now();
            i.render(&mut cv);
            render.push(start.elapsed().as_secs_f64() * 1000.0);
            for (stage, ms) in stages.iter_mut().zip(i.profile) { stage.push(ms); }
            let b = i.crop_box().unwrap();
            let x0 = (b.x * k).floor().max(0.0) as u32;
            let x1 = (b.right() * k).ceil().min(cv.width_px() as f32) as u32;
            let h = (b.bottom() * k).ceil().min(cv.height_px() as f32) as u32;
            pixels.clear();
            for row in 0..h as usize {
                let at = (row * cv.width_px() as usize + x0 as usize) * 4;
                pixels.extend_from_slice(&cv.pm.data()[at..at + (x1 - x0) as usize * 4]);
            }
            let start = Instant::now();
            host.present(Some((&pixels, x1 - x0, h, (mon.0 + mon.2) / 2 - (CANVAS_W * k / 2.0) as i32 + x0 as i32, mon.1)));
            present.push(start.elapsed().as_secs_f64() * 1000.0);
            host.pump(0);
            host.vsync();
        }
        host.present(None);
        running.store(false, std::sync::atomic::Ordering::Relaxed);
        for worker in workers { worker.join().unwrap(); }
        for (name, mut samples) in ["setup", "background", "content", "composite"].into_iter().zip(stages) {
            samples.sort_by(f64::total_cmp);
            println!("{name}: p95={:.3} max={:.3} ms", samples[samples.len()*95/100], samples.last().unwrap());
        }
        for (name, mut samples) in [("render", render), ("present", present), ("frame interval", intervals)] {
            samples.sort_by(f64::total_cmp);
            println!("{name}: p50={:.3} p95={:.3} max={:.3} ms", samples[samples.len()/2], samples[samples.len()*95/100], samples.last().unwrap());
        }
    }

    /// Run explicitly on the same machine/build to compare CPU rendering; no timing threshold in CI.
    #[test]
    #[ignore]
    fn render_benchmark() {
        let mut i = island();
        i.model.pc_media = Some(super::super::model::Media {
            title: "Test track".into(), app: "Spotify".into(), duration_ms: 8000, ..Default::default()
        });
        i.open(View::Page(Page::Player), Reason::Key);
        run(&mut i, 1.0);
        for k in [1.0, 1.5, 2.0] {
            let mut cv = i.new_canvas(k);
            i.render(&mut cv);
            let start = Instant::now();
            for _ in 0..60 { i.render(&mut cv); }
            println!("player scale={k}: {:.3} ms/frame", start.elapsed().as_secs_f64() * 1000.0 / 60.0);
        }
        // The card of a group of ten files (with previews, mid-progress, ripple on) against the airdrop card; then the
        // frames of its entrance and of the wave at the end (the costliest ones).
        let mut g = live_island();
        for f in 0..10 {
            xfer_start(&mut g, &format!("f{f}"), 1_000_000, false);
            g.model.feed(&Event::TransferProgress { id: format!("f{f}"), done: 100_000 * (f as u64 + 1) / 2, total: 1_000_000, bytes_per_sec: 1 });
        }
        run(&mut g, 0.4);
        for f in 0..10 {
            g.ui.mosaic.put_thumb(&format!("f{f}"), Image::from_rgba(96, 96, [60, 120, 200, 255].repeat(96 * 96)));
        }
        let mut a = live_island();
        a.drag(Drag::Enter);
        run(&mut a, 1.0);
        for k in [1.0, 1.5, 2.0] {
            let mut cv = g.new_canvas(k);
            let mut bench = |name: &str, i: &mut Island, frames: usize, step: f32| {
                i.render(&mut cv);
                let mut worst = 0.0f64;
                let start = Instant::now();
                for _ in 0..frames {
                    i.update(step);
                    let t = Instant::now();
                    i.render(&mut cv);
                    worst = worst.max(t.elapsed().as_secs_f64() * 1000.0);
                }
                println!("{name} scale={k}: {:.3} ms/frame (worst {:.3})", start.elapsed().as_secs_f64() * 1000.0 / frames as f64, worst);
            };
            bench("airdrop card", &mut a, 60, 1.0 / 60.0);
            bench("group card, steady", &mut g, 60, 1.0 / 60.0);
            let mut e = live_island();
            for f in 0..10 {
                xfer_start(&mut e, &format!("f{f}"), 1_000_000, false);
            }
            bench("group card, tiles flying in", &mut e, 40, 1.0 / 60.0);
            for f in 0..10 {
                xfer_end(&mut g, &format!("f{f}"), true, "");
            }
            run(&mut g, 0.45);
            bench("group card, wave", &mut g, 30, 1.0 / 60.0);
            g = live_island();
            for f in 0..10 {
                xfer_start(&mut g, &format!("f{f}"), 1_000_000, false);
                g.model.feed(&Event::TransferProgress { id: format!("f{f}"), done: 100_000 * (f as u64 + 1) / 2, total: 1_000_000, bytes_per_sec: 1 });
            }
            run(&mut g, 0.4);
        }
    }

    #[test]
    fn it_opens_after_the_delay_and_not_before() {
        let mut i = island();
        i.set_zone(true, false, 0.05);
        assert!(!i.is_open());
        i.set_zone(true, false, 0.10);
        assert!(i.is_open());
        assert_eq!(i.shown, View::Page(Page::Home));
    }

    #[test]
    fn passing_by_quickly_does_nothing() {
        let mut i = island();
        i.set_zone(true, false, 0.06);
        i.set_zone(false, false, 0.06);
        i.set_zone(true, false, 0.06);
        assert!(!i.is_open());
    }

    #[test]
    fn a_dropped_file_keeps_the_airdrop_card_until_it_finishes() {
        let mut i = island();
        i.cfg.auto_expand = false;
        with_phone(&mut i);
        i.set_zone(true, true, 0.3);
        assert_eq!(i.want, View::Drop);
        i.dropped(vec![PathBuf::from("a.txt")]);
        assert!(matches!(i.take_cmds().as_slice(), [Cmd::SendFiles(_)]));
        let n = i.model.feed(&Event::TransferStarted { id: "s".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "a.txt".into(), size: 10, incoming: false });
        i.notices(n);
        run(&mut i, 0.6);
        assert_eq!(i.want, View::Drop);
        assert!(i.ui.air_files.contains_key("s"));
        assert!(i.is_open());
        i.model.feed(&Event::TransferProgress { id: "s".into(), done: 10, total: 10, bytes_per_sec: 10 });
        run(&mut i, 0.6);
        assert_eq!(i.ui.air.stage, airdrop::Stage::Send, "wait for the receiver, even with all bytes sent");
        let n = i.model.feed(&Event::TransferFinished { id: "s".into(), ok: true, code: String::new(), message: String::new(), path: String::new() });
        i.notices(n);
        run(&mut i, 0.5);
        assert_eq!(i.ui.air.stage, airdrop::Stage::Done);
        run(&mut i, 3.0);
        assert!(!i.ui.air.active());
    }

    #[test]
    fn airdrop_waits_for_every_file_and_leaves_incoming_previews_alone() {
        let mut i = island();
        with_phone(&mut i);
        i.set_agent(Agent::Claude, Work::Working);
        i.drag(Drag::Enter);
        i.dropped(vec![PathBuf::from("a.txt"), PathBuf::from("b.txt")]);
        for (id, name) in [("a", "a.txt"), ("b", "b.txt")] {
            let n = i.model.feed(&Event::TransferStarted { id: id.into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: name.into(), size: 10, incoming: false });
            i.notices(n);
        }
        let n = i.model.feed(&Event::TransferFinished { id: "a".into(), ok: true, code: String::new(), message: String::new(), path: String::new() });
        i.notices(n);
        run(&mut i, 1.0);
        assert_eq!(i.ui.air.stage, airdrop::Stage::Send, "the second file is still sending");
        i.close();
        run(&mut i, 1.0);
        assert!(i.rest_size().0 >= LIVE.0, "the agent's mini notch must not clip the transfer ring");
        let n = i.model.feed(&Event::TransferStarted { id: "in".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "photo.jpg".into(), size: 10, incoming: true });
        i.notices(n);
        run(&mut i, 0.6);
        assert_eq!(i.want, View::Transfer("in".into()));
        assert_eq!(i.ui.air_files.len(), 2);
    }

    #[test]
    fn a_drag_or_drop_during_a_send_joins_it_instead_of_resetting_it() {
        let mut i = island();
        with_phone(&mut i);
        i.drag(Drag::Enter);
        i.dropped(vec![PathBuf::from("a.txt")]);
        let n = i.model.feed(&Event::TransferStarted { id: "a".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "a.txt".into(), size: 10, incoming: false });
        i.notices(n);
        run(&mut i, 0.6);
        let land = i.ui.land;
        i.drag(Drag::Enter);
        assert_eq!(i.ui.land, land, "a drag over a send keeps its landing");
        i.dropped(vec![PathBuf::from("b.txt")]);
        assert_eq!(i.ui.air_files.len(), 1, "the first file is still followed");
        let n = i.model.feed(&Event::TransferStarted { id: "b".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "b.txt".into(), size: 10, incoming: false });
        i.notices(n);
        let n = i.model.feed(&Event::TransferFinished { id: "a".into(), ok: true, code: String::new(), message: String::new(), path: String::new() });
        i.notices(n);
        run(&mut i, 1.0);
        assert_eq!(i.ui.air.stage, airdrop::Stage::Send, "waits for the joined file");
    }

    #[test]
    fn a_failed_drop_does_not_leave_a_permanent_progress_pill() {
        let mut i = island();
        with_phone(&mut i);
        i.drag(Drag::Enter);
        i.dropped(vec![PathBuf::from("missing.txt")]);
        i.flash(false, "missing.txt".into(), "File not found".into());
        run(&mut i, 6.0);
        assert!(!i.ui.air.active());
        assert!(i.ui.air_pending.is_empty());
    }

    #[test]
    fn a_working_agent_lives_in_the_closed_island_yields_to_a_call_and_says_when_it_finishes() {
        let mut i = island();
        with_phone(&mut i);
        i.set_agent(Agent::Claude, Work::Working);
        assert_eq!(i.live(), Some(Live::Agent(Agent::Claude)));
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":true,"ringing":false,"name":"Ana"}) });
        i.notices(n);
        assert_eq!(i.live(), Some(Live::Call), "a call outranks the agent");
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":false}) });
        i.notices(n);
        run(&mut i, 3.0);
        assert_eq!(i.live(), Some(Live::Agent(Agent::Claude)));
        i.set_agent(Agent::Claude, Work::Idle);
        assert_eq!(i.live(), Some(Live::AgentDone(Agent::Claude)));
        run(&mut i, 4.5);
        assert_eq!(i.live(), None);
        // Drawn without panicking, closed (the creature and the Codex chip).
        i.set_rest(true);
        for a in [Agent::Claude, Agent::Codex] {
            i.set_agent(a, Work::Working);
            run(&mut i, 0.5);
            let mut cv = i.new_canvas(1.5);
            i.render(&mut cv);
        }
        i.cfg.modules.agents = false;
        assert_eq!(i.live(), None);
    }

    #[test]
    fn the_agent_line_steps_back_to_a_notch_hover_brings_it_back_and_the_switch_hides_it() {
        let mut i = island();
        i.set_rest(true);
        i.set_agent(Agent::Claude, Work::Working);
        run(&mut i, 2.0);
        assert!(!i.agent_mini());
        assert_eq!((i.w.value.round(), i.h.value.round()), (LIVE.0, LIVE.1), "the full line first");
        run(&mut i, 5.0);
        assert!(i.agent_mini());
        assert_eq!((i.w.value.round(), i.h.value.round()), (MINI.0, MINI.1), "then just the creature");
        // The pointer on the notch: the line comes back, and goes again a moment after it leaves.
        i.set_pointer(Some((CANVAS_W / 2.0, 10.0)));
        run(&mut i, 0.1);
        assert!(!i.agent_mini());
        i.set_pointer(None);
        run(&mut i, 3.0);
        assert!(i.agent_mini());
        // Finished: the full line with the celebration, then nothing.
        i.set_agent(Agent::Claude, Work::Idle);
        assert_eq!(i.live(), Some(Live::AgentDone(Agent::Claude)));
        assert!(!i.agent_mini());
        assert!(i.agent_look().0 < 0.1, "the celebration starts now");
        // Its own switch: off, nothing shows; the computer's downloads still work.
        i.set_agent(Agent::Claude, Work::Working);
        i.cfg.modules.agents = false;
        assert_eq!(i.live(), None);
        i.cfg.modules.pc = true;
        let id = "pc:/dl/c.zip.crdownload".to_string();
        let n = i.model.feed(&Event::TransferStarted { id: id.clone(), peer_id: String::new(), peer_name: String::new(), name: "c.zip".into(), size: 0, incoming: true });
        i.notices(n);
        assert_eq!(i.want, View::Transfer(id));
    }

    /// Frames of the closed island with the agent, for looking at: `cargo test -- --ignored agent_frames`.
    #[test]
    #[ignore]
    fn agent_frames() {
        let dir = std::path::PathBuf::from(std::env::var("FRAMES_DIR").expect("FRAMES_DIR"));
        std::fs::create_dir_all(&dir).unwrap();
        // With the animation on, so the fold into the minimal notch and the way out can be looked at.
        let mut i = Island::new(IslandConfig::default());
        i.set_rest(true);
        let mut shots: Vec<(String, Canvas)> = Vec::new();
        let mut snap = |i: &mut Island, name: &str| {
            let mut cv = i.new_canvas(2.0);
            i.render(&mut cv);
            shots.push((name.to_string(), cv));
        };
        i.set_agent(Agent::Claude, Work::Working);
        for (n, secs) in [("pop0", 0.08), ("pop1", 0.1), ("pop2", 0.12)] {
            run(&mut i, secs);
            snap(&mut i, n);
        }
        for n in 0..4 {
            run(&mut i, 0.17);
            snap(&mut i, &format!("work{n}"));
        }
        // t = 3.7 s: the blink; 5.6 s: the glance.
        let t = i.agent_look().0;
        run(&mut i, 3.72 - t);
        snap(&mut i, "blink");
        let t = i.agent_look().0;
        run(&mut i, 5.7 - t);
        snap(&mut i, "glance");
        let t = i.agent_look().0;
        run(&mut i, 5.98 - t);
        for n in 0..6 {
            run(&mut i, 0.07);
            snap(&mut i, &format!("fold{n}"));
        }
        run(&mut i, 1.0);
        snap(&mut i, "mini");
        i.set_agent(Agent::Claude, Work::Idle);
        for (n, secs) in [("done0", 0.15), ("done1", 0.15), ("done2", 0.3), ("done3", 0.4)] {
            run(&mut i, secs);
            snap(&mut i, n);
        }
        // The celebration ends and the notch shrinks back to rest.
        run(&mut i, 2.9);
        for n in 0..6 {
            run(&mut i, 0.07);
            snap(&mut i, &format!("away{n}"));
        }
        i.set_agent(Agent::Codex, Work::Working);
        run(&mut i, 0.5);
        snap(&mut i, "codex");
        for (name, cv) in &shots {
            save_crop(cv, &dir.join(format!("{name}.png")), 340.0, 56.0);
        }
    }

    /// The top-centre `w` x `h` logical units of a 2x canvas, over a grey desktop, doubled again, as a PNG.
    fn save_crop(cv: &Canvas, path: &std::path::Path, w: f32, h: f32) {
        let (z, x0, w, h) = (2usize, (CANVAS_W / 2.0 - w / 2.0) as usize * 2, w as usize * 2, h as usize * 2);
        let mut out = vec![0u8; w * z * h * z * 3];
        for y in 0..h * z {
            for x in 0..w * z {
                let o = ((y / z) * cv.width_px() as usize + x0 + x / z) * 4;
                let p = &cv.pm.data()[o..o + 4];
                for c in 0..3 {
                    out[(y * w * z + x) * 3 + c] = (p[c] as u32 + 90 * (255 - p[3] as u32) / 255) as u8;
                }
            }
        }
        let mut enc = png::Encoder::new(std::fs::File::create(path).unwrap(), (w * z) as u32, (h * z) as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&out).unwrap();
    }

    /// Received-file cards for looking at: `cargo test -- --ignored card_frames`.
    #[test]
    #[ignore]
    fn card_frames() {
        let dir = std::path::PathBuf::from(std::env::var("FRAMES_DIR").expect("FRAMES_DIR"));
        std::fs::create_dir_all(&dir).unwrap();
        // A synthetic picture: a diagonal gradient with a bright disc.
        let img = {
            let (w, h) = (160u32, 90u32);
            let mut px = Vec::new();
            for y in 0..h {
                for x in 0..w {
                    let d = ((x as f32 - 80.0).powi(2) + (y as f32 - 45.0).powi(2)).sqrt();
                    px.extend(if d < 22.0 { [250, 220, 90, 255] } else { [(x * 255 / w) as u8, 80, (y * 255 / h) as u8, 255] });
                }
            }
            Image::from_rgba(w, h, px).unwrap()
        };
        for (name, id, file, thumb) in [
            ("card_photo", "a", "C:/Descargas/PXL_1.jpg", true),
            ("card_video", "b", "C:/Descargas/clip.mp4", true),
            ("card_placeholder", "c", "C:/Descargas/informe.pdf", false),
            ("card_unknown", "e", "C:/Descargas/datos.bin", false),
            ("card_download", "pc:/dl/setup.exe", "C:/Descargas/setup.exe", false),
        ] {
            let mut i = island();
            with_phone(&mut i);
            let file_name = file.rsplit('/').next().unwrap();
            let n = i.model.feed(&Event::TransferStarted { id: id.into(), peer_id: "p".into(), peer_name: "Pixel".into(), name: file_name.into(), size: 3_000_000, incoming: true });
            i.notices(n);
            let n = i.model.feed(&Event::TransferFinished { id: id.into(), ok: true, code: String::new(), message: String::new(), path: file.into() });
            i.notices(n);
            if thumb {
                i.set_thumb(id, Some(img.clone()));
            }
            run(&mut i, 1.0);
            let mut cv = i.new_canvas(2.0);
            i.render(&mut cv);
            save_crop(&cv, &dir.join(format!("{name}.png")), 470.0, 170.0);
        }
        // Groups of files: entry, progress, the end's wave, "+N", a receive, the closed island and the airdrop's turn.
        let pics: Vec<Image> = [[250, 220, 90], [60, 140, 230], [90, 200, 140], [230, 90, 110]]
            .iter()
            .map(|c| {
                let mut px = Vec::new();
                for y in 0..64u32 {
                    for x in 0..96u32 {
                        let d = ((x as f32 - 48.0).powi(2) + (y as f32 - 32.0).powi(2)).sqrt();
                        px.extend(if d < 14.0 { [255, 255, 255, 255] } else { [(c[0] * (x + 40) / 136) as u8, (c[1] * (y + 60) / 124) as u8, c[2] as u8, 255] });
                    }
                }
                Image::from_rgba(96, 64, px).unwrap()
            })
            .collect();
        let shot = |i: &mut Island, name: &str| {
            let mut cv = i.new_canvas(2.0);
            i.render(&mut cv);
            save_crop(&cv, &dir.join(format!("{name}.png")), 450.0, 190.0);
        };
        let names = ["IMG_2041.jpg", "Informe final.pdf", "clip.mp4", "cancion.mp3", "notas.txt", "IMG_2043.jpg", "datos.zip", "IMG_2044.jpg"];
        let start = |i: &mut Island, n: usize, incoming: bool, size: u64| {
            for f in 0..n {
                let n = i.model.feed(&Event::TransferStarted { id: format!("g{f}"), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: names[f % names.len()].into(), size, incoming });
                i.notices(n);
            }
        };
        let end = |i: &mut Island, ids: std::ops::Range<usize>, bad: Option<usize>, incoming: bool| {
            for f in ids {
                let n = i.model.feed(&Event::TransferFinished { id: format!("g{f}"), ok: Some(f) != bad, code: String::new(), message: if Some(f) == bad { "failed".into() } else { String::new() }, path: if incoming { format!("C:/Descargas/{}", names[f % names.len()]) } else { String::new() } });
                i.notices(n);
            }
        };
        // Answers the island's requests for previews: a picture for the listed files, none for the rest.
        let thumbs = |i: &mut Island, ids: &[usize]| {
            for _ in 0..30 {
                i.update(1.0 / 120.0);
                for c in i.take_cmds() {
                    if let Cmd::BatchThumb { id, .. } = c {
                        let k = id.trim_start_matches('g').parse::<usize>().unwrap_or(0);
                        i.set_batch_thumb(&id, ids.iter().position(|f| *f == k).map(|p| pics[p % pics.len()].clone()));
                    }
                }
            }
        };
        let tick = |i: &mut Island, secs: f32| {
            let mut t = 0.0;
            while t < secs {
                i.update(1.0 / 120.0);
                t += 1.0 / 120.0;
            }
        };
        // A send of six files: the tiles flying in, then the progress, the wave and the end.
        let mut i = live_island();
        start(&mut i, 6, false, 3_000_000);
        thumbs(&mut i, &[0, 2, 5]);
        tick(&mut i, 0.50);
        shot(&mut i, "batch_enter0");
        tick(&mut i, 0.12);
        shot(&mut i, "batch_enter1");
        tick(&mut i, 0.9);
        for (f, done) in [(0, 3_000_000), (1, 2_100_000), (2, 1_300_000), (3, 600_000), (4, 150_000)] {
            i.model.feed(&Event::TransferProgress { id: format!("g{f}"), done, total: 3_000_000, bytes_per_sec: 2_400_000 });
        }
        end(&mut i, 0..1, None, false);
        tick(&mut i, 0.9);
        shot(&mut i, "batch_progress");
        end(&mut i, 1..6, Some(3), false);
        tick(&mut i, 0.9);
        shot(&mut i, "batch_failed");
        let mut i = live_island();
        start(&mut i, 6, false, 3_000_000);
        thumbs(&mut i, &[0, 2, 5]);
        tick(&mut i, 1.5);
        end(&mut i, 0..6, None, false);
        tick(&mut i, 0.62);
        shot(&mut i, "batch_wave0");
        tick(&mut i, 0.12);
        shot(&mut i, "batch_wave1");
        tick(&mut i, 1.4);
        shot(&mut i, "batch_end");
        // More files than tiles.
        let mut i = live_island();
        start(&mut i, 25, false, 1_000_000);
        thumbs(&mut i, &[0, 2, 5]);
        tick(&mut i, 1.8);
        for f in 0..25 {
            i.model.feed(&Event::TransferProgress { id: format!("g{f}"), done: 300_000 + 20_000 * f as u64, total: 1_000_000, bytes_per_sec: 900_000 });
        }
        tick(&mut i, 0.8);
        shot(&mut i, "batch_plus");
        // A receive: this computer fills, and the folder is offered at the end.
        let mut i = live_island();
        start(&mut i, 4, true, 3_000_000);
        end(&mut i, 0..1, None, true);
        thumbs(&mut i, &[0]);
        for (f, done) in [(1, 1_800_000), (2, 700_000)] {
            i.model.feed(&Event::TransferProgress { id: format!("g{f}"), done, total: 3_000_000, bytes_per_sec: 2_400_000 });
        }
        tick(&mut i, 1.6);
        shot(&mut i, "batch_recv");
        end(&mut i, 1..4, None, true);
        tick(&mut i, 2.2);
        shot(&mut i, "batch_recv_end");
        // The closed island: the stack as it grows, and the tick.
        let mut i = live_island();
        start(&mut i, 5, false, 3_000_000);
        thumbs(&mut i, &[0, 1]);
        tick(&mut i, 0.5);
        i.close();
        tick(&mut i, 0.9);
        i.model.feed(&Event::TransferProgress { id: "g0".into(), done: 1_700_000, total: 3_000_000, bytes_per_sec: 1 });
        tick(&mut i, 0.3);
        shot(&mut i, "batch_pill");
        end(&mut i, 0..5, None, false);
        tick(&mut i, 0.95);
        shot(&mut i, "batch_pill_end");
        // Three files dropped: the airdrop card turning into the mosaic.
        let mut i = live_island();
        i.drag(Drag::Enter);
        tick(&mut i, 0.5);
        i.dropped(vec![PathBuf::from("IMG_2041.jpg"), PathBuf::from("Informe final.pdf"), PathBuf::from("clip.mp4")]);
        start(&mut i, 3, false, 3_000_000);
        tick(&mut i, 0.44);
        i.model.feed(&Event::TransferProgress { id: "g0".into(), done: 1_000_000, total: 3_000_000, bytes_per_sec: 1 });
        tick(&mut i, 0.09);
        shot(&mut i, "batch_fade0");
        tick(&mut i, 0.08);
        shot(&mut i, "batch_fade1");
    }

    /// The send animation for looking at: `cargo test -- --ignored drop_frames`.
    #[test]
    #[ignore]
    fn drop_frames() {
        let dir = std::path::PathBuf::from(std::env::var("FRAMES_DIR").expect("FRAMES_DIR"));
        std::fs::create_dir_all(&dir).unwrap();
        // With the animation on (the tests' island has it off).
        let mut i = Island::new(IslandConfig::default());
        with_phone(&mut i);
        let snap = |i: &mut Island, name: &str| {
            let mut cv = i.new_canvas(2.0);
            i.render(&mut cv);
            save_crop(&cv, &dir.join(format!("drop_{name}.png")), 470.0, 190.0);
        };
        i.drag(Drag::Enter);
        for (n, s) in [("hover0", 0.6), ("hover1", 0.5)] {
            run(&mut i, s);
            snap(&mut i, n);
        }
        i.dropped(vec![PathBuf::from("foto.jpg")]);
        run(&mut i, 0.2);
        snap(&mut i, "fly");
        let n = i.model.feed(&Event::TransferStarted { id: "q".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "foto.jpg".into(), size: 100, incoming: false });
        i.notices(n);
        let n = i.model.feed(&Event::TransferProgress { id: "q".into(), done: 40, total: 100, bytes_per_sec: 1 });
        i.notices(n);
        run(&mut i, 1.0);
        snap(&mut i, "send40");
        let n = i.model.feed(&Event::TransferFinished { id: "q".into(), ok: true, code: String::new(), message: String::new(), path: String::new() });
        i.notices(n);
        run(&mut i, 0.5);
        snap(&mut i, "done");
    }

    #[test]
    fn a_pc_download_shows_its_card_without_a_size_and_then_its_result() {
        let mut i = island();
        let id = "pc:/dl/a.zip.crdownload".to_string();
        let n = i.model.feed(&Event::TransferStarted { id: id.clone(), peer_id: String::new(), peer_name: String::new(), name: "a.zip".into(), size: 0, incoming: true });
        i.notices(n);
        assert_eq!(i.want, View::Transfer(id.clone()));
        let n = i.model.feed(&Event::TransferProgress { id: id.clone(), done: 5_000_000, total: 0, bytes_per_sec: 1_000_000 });
        i.notices(n);
        let mut cv = i.new_canvas(1.0);
        run(&mut i, 0.6);
        i.render(&mut cv);
        // The card goes after a few seconds (a long download must not hold the island), the result brings it back.
        run(&mut i, 8.0);
        assert!(!i.is_open());
        let n = i.model.feed(&Event::TransferFinished { id: id.clone(), ok: true, code: String::new(), message: String::new(), path: "/dl/a.zip".into() });
        i.notices(n);
        // The card had closed (its view is still the last one): only a real reopening counts.
        assert!(i.is_open(), "the result brings the island back");
        assert_eq!(i.want, View::Transfer(id.clone()));
        run(&mut i, 0.6);
        i.render(&mut cv);
        assert!(i.hits.iter().any(|h| matches!(h.act, Act::OpenFile(_))));
        assert!(!i.hits.iter().any(|h| matches!(h.act, Act::Discard(_))), "a download is never deleted from the island");
        assert!(i.take_cmds().contains(&Cmd::Thumb { id, path: "/dl/a.zip".into() }), "a finished download gets a preview too");
    }

    #[test]
    fn a_new_download_does_not_jump_over_the_page_in_use() {
        let mut i = island();
        i.open(View::Page(Page::Home), Reason::Hover);
        run(&mut i, 0.2);
        let id = "pc:/dl/b.zip.crdownload".to_string();
        let n = i.model.feed(&Event::TransferStarted { id, peer_id: String::new(), peer_name: String::new(), name: "b.zip".into(), size: 0, incoming: true });
        i.notices(n);
        assert_eq!(i.want, View::Page(Page::Home));
    }

    #[test]
    fn without_a_phone_the_controls_are_this_computers_and_a_switch_picks_with_one() {
        let mut i = island();
        assert!(i.controls_pc());
        i.act(Act::Pc("mic"));
        i.act(Act::Pc("mic"));
        i.act(Act::Pc("lock"));
        i.act(Act::Pc("shot"));
        assert_eq!(i.take_cmds(), vec![Cmd::PcMute { mic: true, on: true }, Cmd::PcMute { mic: true, on: false }, Cmd::PcPower("lock"), Cmd::PcShot]);
        i.open(View::Page(Page::Controls), Reason::Key);
        run(&mut i, 0.8);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        assert!(i.hits.iter().any(|h| h.act == Act::Pc("mic")) && i.hits.iter().any(|h| h.act == Act::PcVol));
        assert_eq!(i.take_cmds().iter().filter(|c| **c == Cmd::AskPcVolume).count(), 1, "asked once per visit");
        with_phone(&mut i);
        assert!(!i.controls_pc(), "a phone connected: its controls, unless the switch says otherwise");
        i.act(Act::ControlsSource);
        assert!(i.controls_pc());
        i.cfg.modules.pc = false;
        assert!(!i.controls_pc(), "module off: as before");
    }

    #[test]
    fn a_connected_phone_has_the_time_beside_it() {
        let mut i = island();
        let home = View::Page(Page::Home);
        let (_, offline) = i.size_of(&home);
        run(&mut i, 7.0);
        feed(&mut i, peer_event("p", true));
        with_phone(&mut i);
        assert_eq!(i.size_of(&home).1, offline);
        run(&mut i, 2.0);
        assert!(i.is_open() && i.shown == home);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let calendar = i.hits.iter().find(|h| h.act == Act::Go(Page::Calendar)).unwrap();
        let phone = i.hits.iter().find(|h| h.act == Act::Device).unwrap();
        assert!(phone.r.right() <= calendar.r.x && (phone.r.y - calendar.r.y).abs() < 0.5);
        run(&mut i, LINK_SECS + 1.0);
        assert!(!i.is_open());
    }

    #[test]
    fn smart_and_auto_leave_nothing_on_screen_and_come_back() {
        let mut i = Island::new(IslandConfig::default());
        run(&mut i, 0.5);
        assert!(i.update(0.016).visible);
        i.cfg.behavior = "smart".into();
        run(&mut i, 1.0);
        assert!(i.update(0.016).visible, "smart, over the desktop: as always");
        i.set_covering(true);
        run(&mut i, 2.0);
        assert!(!i.update(0.016).visible, "a window came under it");
        i.set_zone(true, false, 0.01);
        assert!(i.update(0.016).visible, "the pointer calls it back");
        let first = i.pill().h;
        i.update(0.016);
        assert!(first > 0.0 && first < i.pill().h && i.pill().h < i.h.target);
        i.set_zone(false, false, 0.01);
        i.set_covering(false);
        run(&mut i, 1.0);
        assert!(i.update(0.016).visible);
        i.cfg.behavior = "auto".into();
        run(&mut i, 2.0);
        assert!(!i.update(0.016).visible);
        // It opens from nothing and closes into nothing.
        i.open(View::Page(Page::Home), Reason::Drag);
        run(&mut i, 0.6);
        assert!(i.is_open() && i.pill().h > 60.0);
        i.close();
        run(&mut i, 2.0);
        assert!(!i.is_open() && !i.update(0.016).visible);
    }

    #[test]
    fn hovering_goes_to_what_is_going_on_and_two_things_show_side_by_side() {
        let mut i = island();
        i.act(Act::FocusToggle);
        run(&mut i, 2.0);
        assert_eq!(i.second(), None, "one thing: no bubble");
        assert_eq!(i.home_view(), View::Page(Page::Calendar), "the notch shows the timer: its page");
        i.model.pc_media = Some(super::super::model::Media { app: "Spotify".into(), title: "Test".into(), playing: true, ..Default::default() });
        run(&mut i, 10.0);
        assert_eq!(i.live(), Some(Live::Focus));
        assert_eq!(i.second(), Some(Live::Media), "music that plays is the second thing");
        let (pill, bubble) = (i.pill(), i.bubble());
        assert!(bubble.x > pill.right() && bubble.h > 20.0 && i.second_box().is_some(), "its own bubble beside the notch");
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        i.set_aim_second(true);
        assert_eq!(i.home_view(), View::Page(Page::Player));
        i.set_zone(true, false, 1.0);
        assert_eq!(i.want, View::Page(Page::Player), "the bubble opens what it shows");
        i.set_aim_second(false);
        i.close();
        run(&mut i, 2.0);
        i.act(Act::FocusToggle);
        run(&mut i, 1.0);
        assert_eq!(i.second(), None, "the timer paused: only the music would be left, and alone it is not in the notch");
        assert!(i.second_box().is_none());
    }

    #[test]
    fn the_focus_timer_stays_in_the_notch_every_time_it_runs() {
        let mut i = island();
        for _ in 0..2 {
            i.act(Act::FocusToggle);
            run(&mut i, 10.0);
            assert_eq!(i.live(), Some(Live::Focus));
            assert!(i.pill().h > PEEK.1 + 10.0, "{}", i.pill().h);
            i.act(Act::FocusToggle);
            i.act(Act::FocusReset);
            run(&mut i, 1.0);
            assert_eq!(i.live(), None);
        }
    }

    #[test]
    fn peek_keeps_what_lives_in_it_for_the_pointer_but_not_a_call() {
        let mut i = island();
        i.cfg.form = "peek".into();
        i.act(Act::FocusToggle);
        assert_eq!(i.live(), None);
        run(&mut i, 1.0);
        assert!(i.pill().h < 4.0, "{}", i.pill().h);
        i.hot = true;
        assert_eq!(i.live(), Some(Live::Focus));
        i.hot = false;
        i.focus_end = Some((true, i.clock + 6.0));
        assert_eq!(i.live(), Some(Live::FocusEnd(true)));
        i.cfg.form = "notch".into();
        i.focus_end = None;
        assert_eq!(i.live(), Some(Live::Focus));
    }

    #[test]
    fn a_dock_floats_and_its_pill_is_reached_by_the_pointer() {
        let mut i = island();
        assert!(i.dock_box().is_none());
        i.cfg.form = "dock".into();
        run(&mut i, 1.0);
        assert_eq!(i.pill().y, DOCK_GAP);
        assert!((i.pill().h - DOCK.1).abs() < 0.1);
        assert!(i.dock_box().is_some_and(|r| r.contains(CANVAS_W / 2.0, DOCK_GAP + 3.0)));
        i.open(View::Page(Page::Controls), Reason::Drag);
        run(&mut i, 1.0);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        // Nothing is drawn in the gap, and every button is inside the body.
        let row = |y: u32| (0..cv.width_px()).any(|x| cv.pm.pixel(x, y).is_some_and(|p| p.alpha() > 0));
        assert!(!row(2) && row(40));
        let body = i.pill();
        assert!(i.hits.iter().all(|h| h.r.y >= body.y && h.r.bottom() <= body.bottom()), "{:?}", (body.y, body.h));
    }

    #[test]
    fn this_computers_tiles_switch_at_once_and_what_it_lacks_opens_settings() {
        let mut i = island();
        i.set_pc_state(PcState { wifi: Some(true), bt: None, night: Some(false), brightness: Some(0.5) });
        i.act(Act::PcTool("wifi"));
        assert_eq!(i.ui.pc.as_ref().unwrap().wifi, Some(false));
        i.act(Act::PcTool("bt"));
        i.act(Act::PcTool("night"));
        i.act(Act::PcTool("sync"));
        assert_eq!(i.take_cmds(), vec![Cmd::PcSet("wifi", false), Cmd::PcSettings("bluetooth"), Cmd::PcSet("night", true), Cmd::Sync]);
        i.set_bright(2.0, true);
        assert_eq!(i.take_cmds(), vec![Cmd::PcBrightness(1.0)]);
    }

    #[test]
    fn the_wheel_walks_this_computers_tabs_and_the_last_one_comes_back() {
        let mut i = island();
        i.act(Act::Go(Page::Controls));
        i.open(View::Page(Page::Controls), Reason::Drag);
        run(&mut i, 0.8);
        let at = |i: &Island| match &i.want { View::Page(p) => p.clone(), _ => Page::Home };
        i.set_pointer(Some((CANVAS_W / 2.0, 30.0)));
        i.wheel(1.0);
        assert_eq!(at(&i), Page::Controls, "there is none before the first");
        run(&mut i, 0.5);
        i.wheel(-1.0);
        i.wheel(-1.0);
        assert_eq!(at(&i), Page::Status, "one at a time, however many notches come at once");
        assert!(i.wants_stats());
        run(&mut i, 0.8);
        i.set_pointer(Some((CANVAS_W / 2.0, 30.0)));
        i.wheel(-1.0);
        assert_eq!(at(&i), Page::Calendar);
        i.act(Act::Go(Page::Home));
        run(&mut i, 0.8);
        i.act(Act::Go(Page::Controls));
        assert_eq!(at(&i), Page::Calendar, "the last one used");
        i.act(Act::Tab(Page::Controls));
        run(&mut i, 0.8);
        // With a phone, its own controls have no tabs: they are a tap away.
        with_phone(&mut i);
        i.ui.controls_pc = false;
        assert!(i.tab().is_none());
        i.act(Act::ControlsSource);
        assert_eq!(i.tab(), Some(Page::Controls));
    }

    fn win(id: u32, age_s: i64) -> WinNotif {
        let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        WinNotif { id, app: "Correo".into(), aumid: "Mail!App".into(), title: format!("Mensaje {id}"), text: "Tu pedido está en camino".into(), time_ms: unix - age_s * 1000 }
    }

    #[test]
    fn windows_notifications_join_the_list_by_age_and_a_dismissed_one_stays_away() {
        let mut i = island();
        with_phone(&mut i);
        i.set_win_notifs(Some(vec![win(1, 30), win(2, 60)]));
        i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.notif.posted".into(), body: json!({"key": "k", "app":"A","title":"B","text":"C"}) });
        i.set_win_notifs(Some(vec![win(1, 30), win(3, 40), win(2, 60)]));
        let keys = |i: &Island| i.model.notifs.iter().map(|n| n.key.clone()).collect::<Vec<_>>();
        assert_eq!(keys(&i), ["k", "win:1", "win:3", "win:2"]);
        i.drop_notif("win:1");
        assert_eq!(i.take_cmds().into_iter().filter(|c| matches!(c, Cmd::WinDismiss(_))).collect::<Vec<_>>(), vec![Cmd::WinDismiss(1)]);
        i.set_win_notifs(Some(vec![win(1, 30), win(3, 40), win(2, 60)]));
        assert_eq!(keys(&i), ["k", "win:3", "win:2"], "read before Windows dropped it");
        i.act(Act::NotifClear);
        assert!(i.model.notifs.is_empty() && i.take_cmds().contains(&Cmd::WinClear));
        i.set_win_notifs(None);
        i.open(View::Page(Page::Notifs), Reason::Drag);
        assert!(!i.wants_win_notifs(), "refused: not asked again and again");
        // The phone's own limit does not count Windows'.
        i.set_win_notifs(Some((10..20).map(|n| win(n, n as i64)).collect()));
        for n in 0..14 {
            i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.notif.posted".into(), body: json!({"key": format!("{n}"), "app":"A","title":"B","text":"C"}) });
        }
        assert_eq!((i.model.notifs.iter().filter(|n| n.is_win()).count(), i.model.notifs.len()), (10, 22));
        // The wheel walks the list and stops at its end.
        run(&mut i, 0.6);
        i.set_pointer(Some((CANVAS_W / 2.0, 80.0)));
        i.wheel(-100.0);
        assert_eq!(i.ui.notif_top, 22 - NOTIF_ROWS);
        i.wheel(1.0);
        assert_eq!(i.ui.notif_top, 21 - NOTIF_ROWS);
    }

    /// The computer's pages: `ISLAND_PNG_DIR=/tmp/x cargo test gallery_pc`.
    #[test]
    fn gallery_pc() {
        let Ok(dir) = std::env::var("ISLAND_PNG_DIR") else { return };
        for form in ["notch", "dock", "peek"] {
            for name in ["home", "phone", "controls", "status", "calendar", "notifs", "rest", "live", "player", "lyrics"] {
                let mut i = island();
                i.cfg.form = form.into();
                i.set_pc_state(PcState { wifi: Some(true), bt: Some(true), night: Some(false), brightness: Some(0.7) });
                i.set_pc_volume(Some(0.45));
                i.set_win_notifs(Some((1..7).map(|n| win(n, n as i64 * 60)).collect()));
                i.set_stats(Stats { cpu: Some(0.23), ram: Some((11_200_000_000, 17_000_000_000)), disk: Some((470_000_000_000, 512_000_000_000)), battery: Some((82, false)) });
                if matches!(name, "calendar" | "live") {
                    i.act(Act::FocusToggle);
                }
                let page = match name {
                    "home" => Some(Page::Home),
                    "phone" => {
                        with_phone(&mut i);
                        Some(Page::Home)
                    }
                    "controls" => Some(Page::Controls),
                    "calendar" => Some(Page::Calendar),
                    "status" => Some(Page::Status),
                    "notifs" => Some(Page::Notifs),
                    "player" | "lyrics" => {
                        i.model.pc_media = Some(super::super::model::Media {
                            title: "Canción de prueba".into(), artist: "Artista".into(), app: "Spotify".into(), approved_source: true,
                            playing: true, position_ms: 61_000, duration_ms: 214_000, speed: 1.0, at: Some(Instant::now()),
                            ..Default::default()
                        });
                        i.set_lyrics_pref(name == "lyrics");
                        let words = ["Primera línea que ya pasó", "La línea que suena ahora mismo en la canción", "La que viene después", "Y otra más abajo", "Hasta el final"];
                        let lines = words.iter().enumerate().map(|(n, w)| (50_000 + 8_000 * n as i64, w.to_string())).collect();
                        i.set_lyrics("Canción de prueba|Artista".into(), Some(lines));
                        Some(Page::Player)
                    }
                    _ => None,
                };
                if let Some(p) = page {
                    i.open(View::Page(p), Reason::Key);
                }
                run(&mut i, 1.2);
                let mut cv = i.new_canvas(1.5);
                i.render(&mut cv);
                let mut out = Canvas::new(CANVAS_W, CANVAS_H, 1.5);
                out.pm.fill(tiny_skia::Color::from_rgba8(70, 78, 92, 255));
                out.blit(&cv.pm, 1.0, 1.0, 0.0, 0.0, None);
                let file = std::fs::File::create(format!("{dir}/pc-{form}-{name}.png")).unwrap();
                let mut enc = png::Encoder::new(file, out.width_px(), out.height_px());
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header().unwrap().write_image_data(out.pm.data()).unwrap();
            }
        }
    }

    #[test]
    fn the_landing_plays_with_animations_off_and_holds_until_the_card_arrives() {
        let mut i = island();
        with_phone(&mut i);
        i.set_zone(true, true, 0.3);
        i.dropped(vec![PathBuf::from("a.txt")]);
        run(&mut i, 0.2);
        assert!(i.ui.land.is_some_and(|t| t > 0.0 && t < 1.0));
        // No transfer yet: it holds its last frame instead of snapping back to "Drop to send".
        run(&mut i, 1.0);
        assert_eq!(i.ui.land, Some(1.0));
        // The send never started: it does not say "sending" forever.
        run(&mut i, 3.0);
        assert!(i.ui.land.is_none());
    }

    #[test]
    fn adb_controls_show_with_adb_and_wifi_off_needs_a_second_tap() {
        let mut i = island();
        with_phone(&mut i);
        assert_eq!(i.size_of(&View::Page(Page::Controls)).1, 176.0);
        i.model.adb.insert("p".into(), super::super::adb::Radios { wifi: true, bt: false, rotate: false });
        assert!(i.size_of(&View::Page(Page::Controls)).1 > 176.0);
        i.act(Act::Adb("wifi"));
        assert!(i.take_cmds().is_empty());
        i.act(Act::Adb("wifi"));
        assert_eq!(i.take_cmds(), vec![Cmd::Adb { what: "wifi", on: false }]);
        i.act(Act::Adb("bt"));
        assert_eq!(i.take_cmds(), vec![Cmd::Adb { what: "bt", on: true }]);
    }

    #[test]
    fn every_app_control_can_be_chosen_in_order_up_to_three_rows() {
        let all = CONTROLS.join(",");
        let with_adb = control_keys(&all, true);
        assert_eq!(with_adb.len(), MAX_CONTROLS);
        assert_eq!(with_adb[..3], ["dnd", "torch", "find"]);
        assert_eq!(control_keys("clip,screen,mute,camBack,nope", false), ["clip", "screen", "mute"]);
        assert_eq!(control_keys("shot,lock", true), ["shot", "lock"]);
        let mut i = island();
        with_phone(&mut i);
        i.cfg.controls = all;
        i.model.adb.insert("p".into(), super::super::adb::Radios::default());
        let (w, h) = i.size_of(&View::Page(Page::Controls));
        assert!(w * 1.08 <= CANVAS_W && h * 1.08 + 30.0 <= CANVAS_H, "{w}x{h}");
        i.act(Act::Mute);
        assert_eq!(i.take_cmds(), vec![Cmd::Phone { what: "ringer", body: json!({"mode": "silent"}) }]);
        i.act(Act::Mute);
        assert_eq!(i.take_cmds(), vec![Cmd::Phone { what: "ringer", body: json!({"mode": "normal"}) }]);
        i.act(Act::App("camFront"));
        assert_eq!(i.take_cmds(), vec![Cmd::App("camFront")]);
    }

    #[test]
    fn incidental_audio_never_wakes_the_island_and_clears_a_previous_track() {
        let mut i = island();
        // Browsers do show now (their page is checked where the session is read): a short clip in one does not.
        for (app, title) in [("WhatsApp.exe", "Voice note"), ("TikTok", "Clip"), ("unknown", "Sound"), ("Chrome", "Prank #shorts")] {
            i.model.pc_media = Some(super::super::model::Media {
                app: app.into(), title: title.into(), playing: true, ..Default::default()
            });
            run(&mut i, 0.1);
            assert_eq!(i.live(), None, "{app}");
            assert!(i.media_line().is_none(), "{app}");
        }
        let m = i.model.pc_media.as_mut().unwrap();
        (m.app, m.title) = ("Spotify".into(), "Song".into());
        run(&mut i, 0.1);
        assert_eq!(i.live(), Some(Live::Media));
        i.model.pc_media.as_mut().unwrap().app = "WhatsApp".into();
        run(&mut i, 0.1);
        assert_eq!(i.live(), None, "the previous four-second activity must disappear immediately");
    }

    #[test]
    fn an_excluded_source_does_not_hide_streaming_on_the_other_device() {
        let mut i = island();
        with_phone(&mut i);
        i.model.pc_media = Some(super::super::model::Media {
            app: "WhatsApp.exe".into(), title: "Voice note".into(), playing: true, ..Default::default()
        });
        i.model.phone_media = Some(super::super::model::Media {
            app: "Spotify".into(), pkg: "com.spotify.music".into(), title: "Track".into(), playing: true, ..Default::default()
        });
        run(&mut i, 0.1);
        assert_eq!(i.live(), Some(Live::Media));
        assert!(!i.media_line().unwrap().1, "show the phone, not WhatsApp on the PC");
        i.model.phone_media.as_mut().unwrap().pkg = "com.zhiliaoapp.musically".into();
        run(&mut i, 0.1);
        assert_eq!(i.live(), None, "the package takes precedence over a display name");
        assert!(i.media_line().is_none());
    }

    #[test]
    fn music_and_charging_live_in_the_closed_island() {
        let mut i = island();
        with_phone(&mut i);
        run(&mut i, 0.5);
        assert!((i.w.value - PEEK.0).abs() < 1.0);
        i.model.pc_media = Some(super::super::model::Media { title: "T".into(), app: "Spotify".into(), playing: true, speed: 1.0, ..Default::default() });
        run(&mut i, 1.0);
        assert_eq!(i.live(), Some(Live::Media));
        assert!((i.w.value - LIVE.0).abs() < 1.0);
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.info".into(), body: json!({"kind":"phone","battery":{"level":50,"charging":true}}) });
        i.notices(n);
        assert_eq!(i.live(), Some(Live::Charging(50)));
        run(&mut i, 4.5);
        // Both moments have passed: back to the slim notch while the music goes on.
        assert_eq!(i.live(), None);
        run(&mut i, 1.0);
        assert!((i.w.value - PEEK.0).abs() < 1.0);
        i.model.pc_media.as_mut().unwrap().title = "Next".into();
        run(&mut i, 0.1);
        assert_eq!(i.live(), Some(Live::Media));
        assert!(!i.is_open());
    }

    /// The bar is still thin when the hint starts to show.
    #[test]
    fn the_drag_hint_never_sticks_out_of_the_bar() {
        let mut i = Island::new(IslandConfig::default());
        with_phone(&mut i);
        run(&mut i, 2.0);
        let k = 2.0;
        let mut cv = Canvas::new(CANVAS_W, CANVAS_H, k);
        for near in [1.0, 0.45, 0.3, 1.0, 0.0] {
            i.set_carry(near);
            for _ in 0..30 {
                i.update(1.0 / 60.0);
                assert!(!i.is_open());
                i.render(&mut cv);
                let y0 = ((i.pill().bottom() + 1.5) * k).ceil() as usize;
                let row = cv.width_px() as usize * 4;
                assert!(cv.pm.data()[y0 * row..].chunks(4).all(|p| p[3] == 0), "near {near}: drawn below a bar {} px tall", i.h.value);
            }
        }
    }

    /// The closed window is cut to `rest_box`: nothing may ever be drawn outside it, in any closed state and on any
    /// frame of the springs (normal animation, with its overshoot), or the notch would be clipped.
    #[test]
    fn the_closed_island_never_draws_outside_its_box() {
        let mut i = Island::new(IslandConfig::default());
        with_phone(&mut i);
        let k = 1.5;
        let mut cv = Canvas::new(CANVAS_W, CANVAS_H, k);
        let mut checked = 0;
        let mut frame = |i: &mut Island, hot: bool, secs: f32| {
            let mut t = 0.0;
            while t < secs {
                i.set_zone(hot, false, 0.0);
                i.update(1.0 / 60.0);
                t += 1.0 / 60.0;
                if i.is_open() {
                    continue;
                }
                let b = i.rest_box().expect("a closed notch fits its box");
                i.render(&mut cv);
                let (w, h) = (cv.width_px() as usize, cv.height_px() as usize);
                let (x0, x1, y1) = ((b.x * k).floor() as usize, ((b.right() * k).ceil() as usize).min(w), ((b.bottom() * k).ceil() as usize).min(h));
                let px = cv.pm.data();
                for y in 0..h {
                    for x in 0..w {
                        if !(x >= x0 && x < x1 && y < y1) {
                            assert_eq!(px[(y * w + x) * 4 + 3], 0, "pixel ({x}, {y}) outside the box at w={} h={}", i.w.value, i.h.value);
                        }
                    }
                }
                checked += 1;
            }
        };
        frame(&mut i, false, 0.6);
        // Swelling under the pointer (open_delay keeps it closed for a while).
        i.cfg.open_delay_ms = 100_000;
        frame(&mut i, true, 0.8);
        frame(&mut i, false, 0.8);
        // Music: the compact island, then swollen under the pointer.
        i.model.pc_media = Some(super::super::model::Media { title: "T".into(), artist: "A".into(), app: "Spotify".into(), playing: true, speed: 1.0, ..Default::default() });
        frame(&mut i, false, 0.8);
        frame(&mut i, true, 0.8);
        frame(&mut i, false, 4.5);
        // Charging.
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.info".into(), body: json!({"kind":"phone","battery":{"level":50,"charging":true}}) });
        i.notices(n);
        frame(&mut i, true, 1.0);
        frame(&mut i, false, 4.5);
        // Opened and closed again: the frames after it is closed.
        i.cfg.open_delay_ms = 0;
        frame(&mut i, true, 0.5);
        assert!(i.is_open());
        i.cfg.open_delay_ms = 100_000;
        frame(&mut i, false, 3.0);
        assert!(!i.is_open());
        assert!(checked > 600, "{checked}");
    }

    #[test]
    fn the_controls_are_the_ones_chosen_and_adb_ones_need_adb() {
        assert_eq!(control_keys("torch, wifi,nope,dnd", false), vec!["torch", "dnd"]);
        assert_eq!(control_keys("torch,wifi", true), vec!["torch", "wifi"]);
        assert_eq!(controls_top(0), 40.0);
        assert_eq!(controls_top(4), 110.0);
        assert_eq!(controls_top(5), 180.0);
    }

    #[test]
    fn it_closes_when_the_pointer_leaves() {
        let mut i = island();
        i.set_zone(true, false, 0.2);
        run(&mut i, 0.4);
        i.set_zone(false, false, 0.0);
        i.set_pointer(Some((10.0, 250.0)));
        run(&mut i, 1.0);
        assert!(!i.is_open());
        // Closed, only the resting notch is left; over a full-screen app not even that.
        assert!(i.update(0.01).visible);
        assert!((i.h.value - PEEK.1).abs() < 0.5);
        i.set_rest(false);
        assert!(!i.update(0.01).visible);
    }

    #[test]
    fn it_stays_while_the_pointer_is_on_it() {
        let mut i = island();
        i.set_zone(true, false, 0.2);
        run(&mut i, 0.5);
        let p = i.pill();
        i.set_zone(false, false, 0.0);
        i.set_pointer(Some((p.cx(), p.cy())));
        run(&mut i, 3.0);
        assert!(i.is_open());
    }

    #[test]
    fn a_ringing_call_opens_it_and_stays_until_answered() {
        let mut i = island();
        with_phone(&mut i);
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":true,"ringing":true,"canAnswer":true,"name":"Mamá"}) });
        i.notices(n);
        assert!(i.is_open());
        assert_eq!(i.want, View::Call);
        run(&mut i, 30.0);
        assert!(i.is_open(), "a ringing phone must not time out");
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":false}) });
        i.notices(n);
        run(&mut i, 3.0);
        assert!(!i.is_open());
    }

    #[test]
    fn an_answered_call_folds_into_the_compact_island_and_hanging_up_says_so() {
        let mut i = island();
        with_phone(&mut i);
        let call = |i: &mut Island, body: Value| {
            let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body });
            i.notices(n);
        };
        call(&mut i, json!({"active":true,"ringing":true,"canAnswer":true,"name":"\u{2068}Tamarindo\u{2069}"}));
        assert_eq!(i.model.call().unwrap().1.name, "Tamarindo", "bidi isolates are not drawn as boxes");
        // Answered with the pointer still on the card: it folds anyway.
        i.set_pointer(Some((CANVAS_W / 2.0, 40.0)));
        call(&mut i, json!({"active":true,"ringing":false,"name":"Tamarindo","muted":true}));
        run(&mut i, 1.5);
        assert!(!i.is_open());
        assert_eq!(i.live(), Some(Live::Call));
        assert_eq!(i.pill().w, LIVE.0, "the compact island, not the bare notch");
        assert!(i.ui.live_a > 0.99);
        // Hovering the top edge brings the call card back, with its controls.
        i.set_zone(true, false, 1.0);
        assert_eq!(i.want, View::Call);
        i.set_zone(false, false, 0.1);
        i.set_pointer(None);
        run(&mut i, 3.0);
        assert!(!i.is_open());
        call(&mut i, json!({"active":false}));
        assert!(matches!(i.live(), Some(Live::CallEnded(s)) if s >= 0));
        run(&mut i, 3.0);
        assert_eq!(i.live(), None);
        assert_eq!(i.ui.live_a, 0.0);
        // A phone connecting says "no call": nothing ended.
        call(&mut i, json!({"active":false}));
        assert_eq!(i.live(), None);
    }

    #[test]
    fn mute_shows_at_once_beside_hang_up() {
        let mut i = island();
        with_phone(&mut i);
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":true,"ringing":false,"name":"Ana"}) });
        i.notices(n);
        i.take_cmds();
        i.act(Act::Call("mute"));
        assert!(i.model.call().unwrap().1.muted);
        assert_eq!(i.take_cmds(), vec![Cmd::CallAction("mute")]);
        let mut cv = i.new_canvas(1.0);
        i.open(View::Call, Reason::Hover);
        i.set_pointer(Some((CANVAS_W / 2.0, 40.0)));
        run(&mut i, 0.5);
        i.render(&mut cv);
        assert!(i.hits.iter().any(|h| h.act == Act::Call("unmute")), "mute shows as on");
        assert!(i.hits.iter().any(|h| h.act == Act::Call("hangup")));
    }

    #[test]
    fn the_compact_player_leaves_after_a_while_and_a_blinking_source_does_not_rearm_it() {
        let mut i = island();
        let md = |playing: bool| super::super::model::Media { title: "T".into(), artist: "A".into(), app: "Spotify".into(), playing, speed: 1.0, at: Some(Instant::now()), ..Default::default() };
        i.model.pc_media = Some(md(true));
        run(&mut i, 1.0);
        assert_eq!(i.live(), Some(Live::Media));
        // Spotify blinking (a stop of a frame or two) every second: it still goes after its four seconds.
        for _ in 0..5 {
            i.model.pc_media = Some(md(false));
            run(&mut i, 0.05);
            i.model.pc_media = Some(md(true));
            run(&mut i, 0.95);
        }
        assert_eq!(i.live(), None);
        assert_eq!(i.ui.live_a, 0.0);
        assert_eq!(i.ui.live_last, Some(Live::Media), "drawn while it fades out");
        // A real pause, then playing again: shown again.
        i.model.pc_media = Some(md(false));
        run(&mut i, 4.0);
        i.model.pc_media = Some(md(true));
        run(&mut i, 0.1);
        assert_eq!(i.live(), Some(Live::Media));
    }

    #[test]
    fn a_card_opening_over_the_compact_player_fades_it_instead_of_blanking_it() {
        let mut i = island();
        let md = |playing: bool| super::super::model::Media { title: "T".into(), artist: "A".into(), app: "Spotify".into(), playing, speed: 1.0, at: Some(Instant::now()), ..Default::default() };
        i.model.pc_media = Some(md(true));
        run(&mut i, 1.0);
        assert!(i.ui.live_a > 0.99);
        i.open(View::Note, Reason::Event(Some(1.0)));
        assert!(i.ui.live_a > 0.99, "still drawn under the growing card");
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        // The song ends while the card is up: on the way down nothing old flashes back.
        i.model.pc_media = Some(md(false));
        run(&mut i, 3.0);
        assert!(!i.is_open());
        assert_eq!(i.ui.live_a, 0.0);
    }

    #[test]
    fn a_received_photo_shows_its_preview_and_can_be_discarded() {
        let mut i = island();
        with_phone(&mut i);
        let started = i.model.feed(&Event::TransferStarted { id: "x".into(), peer_id: "p".into(), peer_name: "Pixel".into(), name: "PXL_1.jpg".into(), size: 3_000_000, incoming: true });
        i.notices(started);
        let done = i.model.feed(&Event::TransferFinished { id: "x".into(), ok: true, code: String::new(), message: String::new(), path: "C:/Descargas/PXL_1.jpg".into() });
        i.notices(done);
        run(&mut i, 1.0);
        assert!(i.take_cmds().contains(&Cmd::Thumb { id: "x".into(), path: "C:/Descargas/PXL_1.jpg".into() }));
        i.set_thumb("x", Some(Image { w: 4, h: 3, data: vec![255; 48] }));
        let (w, h) = i.size_of(&View::Transfer("x".into()));
        assert!(w * 1.08 <= CANVAS_W && h * 1.08 + 30.0 <= CANVAS_H && h > 92.0);
        run(&mut i, 2.5);
        assert!(i.is_open(), "it waits for a decision longer than a plain file");
        i.act(Act::Discard("x".into()));
        assert_eq!(i.take_cmds(), vec![Cmd::Discard("C:/Descargas/PXL_1.jpg".into())]);
        assert!(i.model.xfers.is_empty());
        assert_ne!(i.phase, Phase::Open, "the card goes once decided");
    }

    #[test]
    fn any_received_file_asks_what_to_do_with_it() {
        let mut i = island();
        with_phone(&mut i);
        let started = i.model.feed(&Event::TransferStarted { id: "d".into(), peer_id: "p".into(), peer_name: "Pixel".into(), name: "informe.pdf".into(), size: 80_000, incoming: true });
        i.notices(started);
        let done = i.model.feed(&Event::TransferFinished { id: "d".into(), ok: true, code: String::new(), message: String::new(), path: "C:/Descargas/informe.pdf".into() });
        i.notices(done);
        run(&mut i, 1.0);
        assert!(i.take_cmds().contains(&Cmd::Thumb { id: "d".into(), path: "C:/Descargas/informe.pdf".into() }), "every file asks for a preview");
        assert_eq!(i.size_of(&View::Transfer("d".into())), (440.0, 156.0), "the same card with or without a preview");
        run(&mut i, 0.6);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let acts: Vec<_> = i.hits.iter().map(|h| h.act.clone()).collect();
        assert!(acts.contains(&Act::OpenFile("d".into())) && acts.contains(&Act::ShowFile("d".into())) && acts.contains(&Act::Discard("d".into())), "the placeholder card keeps its three buttons");
        run(&mut i, 2.5);
        assert!(i.is_open(), "it waits for a decision");
        i.act(Act::OpenFile("d".into()));
        assert_eq!(i.take_cmds(), vec![Cmd::OpenFile("C:/Descargas/informe.pdf".into())]);
    }

    #[test]
    fn a_file_offer_waits_for_the_user_and_the_buttons_answer() {
        let mut i = island();
        with_phone(&mut i);
        let n = i.model.feed(&Event::TransferOffer { id: "t1".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "foto.jpg".into(), size: 3_000_000 });
        i.notices(n);
        run(&mut i, 20.0);
        assert!(i.is_open());
        // Draw once so the buttons exist, then press "Aceptar".
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let accept = i.hits.iter().find(|h| matches!(&h.act, Act::Accept(id) if id == "t1")).expect("accept button").r;
        i.set_pointer(Some((accept.cx(), accept.cy())));
        i.press();
        i.release();
        let cmds: Vec<Cmd> = i.take_cmds().into_iter().filter(|c| *c != Cmd::AskMedia).collect();
        assert_eq!(cmds, vec![Cmd::Respond { id: "t1".into(), accept: true }]);
    }

    #[test]
    fn going_to_a_notification_opens_the_island_on_the_notifications_at_once() {
        let mut i = island();
        with_phone(&mut i);
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.notif.posted".into(), body: json!({"key":"k","app":"WhatsApp","title":"Ana","text":"¿Vienes?"}) });
        i.notices(n);
        run(&mut i, 0.5);
        assert_eq!(i.want, View::Note);
        let card = i.pill();
        i.set_pointer(Some((card.cx(), card.cy())));
        run(&mut i, 0.05);
        assert_eq!(i.want, View::Page(Page::Notifs), "not after the toast's six seconds");
        assert!(i.is_open());
    }

    #[test]
    fn a_status_note_under_the_pointer_stays_a_note() {
        let mut i = island();
        i.show_note(Note { icon: Some(Icon::Check), title: "Archivo descartado".into(), text: String::new(), good: true, w: 0.0, img: None, badge: None, avatar: None, notif: false });
        run(&mut i, 0.5);
        let card = i.pill();
        i.set_pointer(Some((card.cx(), card.cy())));
        run(&mut i, 0.5);
        assert_eq!(i.want, View::Note, "the pointer was already there: it clicked what led to it");
    }

    #[test]
    fn a_notification_toast_goes_away_by_itself() {
        let mut i = island();
        with_phone(&mut i);
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.notif.posted".into(), body: json!({"key":"k","app":"WhatsApp","title":"Ana","text":"¿Vienes?"}) });
        i.notices(n);
        assert!(i.is_open());
        run(&mut i, 7.0);
        assert!(!i.is_open());
    }

    fn peer_event(id: &str, up: bool) -> Event {
        Event::PeerChanged { peer: PeerView { id: id.into(), name: format!("Phone {id}"), addr: String::new(), state: if up { PeerState::Connected } else { PeerState::Disconnected }, trusted: true, detail: String::new() } }
    }

    fn feed(i: &mut Island, e: Event) {
        let n = i.model.feed(&e);
        i.notices(n);
    }

    #[test]
    fn a_connection_after_start_opens_a_note_that_closes_by_itself() {
        let mut i = island();
        run(&mut i, 7.0);
        feed(&mut i, peer_event("a", true));
        run(&mut i, 0.5);
        assert!(!i.is_open(), "it settles first");
        run(&mut i, 1.0);
        assert!(i.is_open() && i.shown == View::Note);
        assert_eq!((i.note.title.as_str(), i.note.badge), ("Phone a", Some(true)));
        run(&mut i, LINK_SECS + 2.0);
        assert!(!i.is_open());
        feed(&mut i, peer_event("a", false));
        run(&mut i, 1.6);
        assert_eq!(i.note.badge, Some(false));
        assert!(i.is_open());
    }

    #[test]
    fn nothing_opens_at_start_with_a_device_already_there_or_with_the_alerts_off() {
        let mut i = island();
        i.model.set_peers(vec![PeerView { id: "a".into(), name: "A".into(), addr: String::new(), state: PeerState::Connected, trusted: true, detail: String::new() }]);
        i.seed_links();
        // The engine's handshake finishing right after start, and a refresh later.
        feed(&mut i, peer_event("a", true));
        run(&mut i, 2.0);
        feed(&mut i, peer_event("a", true));
        run(&mut i, 4.0);
        assert!(!i.is_open());
        let mut cfg = i.cfg.clone();
        cfg.modules.link = false;
        i.set_config(cfg);
        run(&mut i, 7.0);
        feed(&mut i, peer_event("a", false));
        run(&mut i, 3.0);
        assert!(!i.is_open(), "alerts off");
    }

    #[test]
    fn an_open_island_is_not_interrupted_and_the_alert_waits_its_turn() {
        let mut i = island();
        run(&mut i, 7.0);
        i.hotkey();
        run(&mut i, 1.0);
        assert!(i.is_open() && i.shown == View::Page(Page::Home));
        feed(&mut i, peer_event("a", true));
        run(&mut i, 3.0);
        assert!(i.shown == View::Page(Page::Home), "the page the user opened stays");
        i.close();
        run(&mut i, 1.5);
        assert!(i.is_open() && i.shown == View::Note, "its turn comes when the island is free");
    }

    /// The cover with the app's icon on its corner; without a cover the app's icon; with neither, the note.
    #[test]
    fn the_closed_pills_picture_falls_back_from_cover_to_app_icon_to_note() {
        use super::super::model::Media;
        let mut i = island();
        let pal = i.palette();
        let img = |c: u8| Image::from_rgba(8, 8, vec![c; 8 * 8 * 4]).unwrap();
        let mut draw = |md: Option<&Media>| {
            let mut cv = Canvas::new(CANVAS_W, CANVAS_H, 1.0);
            let mut hits = Vec::new();
            let mut d = Draw { cv: &mut cv, fonts: &mut i.fonts, hits: &mut hits, pal: &pal, pointer: None, pressed: None };
            draw_cover(&mut d, md, R::new(10.0, 10.0, 26.0, 26.0), 1.0);
            cv.pm.data().to_vec()
        };
        let m = |art: bool, app: bool| Media { art: art.then(|| img(200)), icon: app.then(|| img(90)), ..Default::default() };
        let note = draw(None);
        let (cover, both, app_only) = (draw(Some(&m(true, false))), draw(Some(&m(true, true))), draw(Some(&m(false, true))));
        assert_eq!(note, draw(Some(&m(false, false))), "nothing to show: the note");
        assert!(note != cover && cover != both && app_only != note && app_only != cover);
    }

    #[test]
    fn modules_can_be_turned_off() {
        let mut i = island();
        i.cfg.modules.notifications = false;
        i.cfg.modules.call = false;
        with_phone(&mut i);
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.notif.posted".into(), body: json!({"key":"k","app":"A","title":"B","text":"C"}) });
        i.notices(n);
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":true,"ringing":true}) });
        i.notices(n);
        assert!(!i.is_open());
    }

    #[test]
    fn disabled_means_it_never_opens() {
        let mut i = island();
        i.cfg.enabled = false;
        i.set_zone(true, false, 5.0);
        i.hotkey();
        assert!(!i.is_open());
    }

    #[test]
    fn holding_the_button_in_the_zone_shows_the_drop_target_and_a_drop_sends() {
        let mut i = island();
        with_phone(&mut i);
        i.set_zone(true, true, 0.3);
        assert!(i.is_open());
        assert_eq!(i.want, View::Drop);
        i.drag(Drag::Enter);
        i.dropped(vec![PathBuf::from("/tmp/a.txt")]);
        assert_eq!(i.take_cmds(), vec![Cmd::SendFiles(vec![PathBuf::from("/tmp/a.txt")])]);
    }

    #[test]
    fn dragging_a_window_by_the_top_edge_does_not_leave_the_drop_target_up() {
        let mut i = island();
        with_phone(&mut i);
        i.set_zone(true, true, 0.3);
        assert!(i.is_open());
        // No file ever arrives and the button is released.
        i.set_zone(false, false, 0.0);
        i.set_pointer(Some((10.0, 290.0)));
        run(&mut i, 3.0);
        assert!(!i.is_open());
    }

    #[test]
    fn the_toggle_sends_the_new_state_and_updates_at_once() {
        let mut i = island();
        with_phone(&mut i);
        i.act(Act::Toggle("torch"));
        i.act(Act::Toggle("dnd"));
        let cmds = i.take_cmds();
        assert_eq!(cmds[0], Cmd::Phone { what: "torch", body: json!({"on": false}) });
        assert_eq!(cmds[1], Cmd::Phone { what: "dnd", body: json!({"on": true}) });
        assert!(i.model.phone["p"].dnd && !i.model.phone["p"].torch);
    }

    #[test]
    fn the_volume_slider_maps_to_the_phones_range() {
        let mut i = island();
        with_phone(&mut i);
        i.open(View::Page(Page::Controls), Reason::Hover);
        i.set_pointer(Some((CANVAS_W / 2.0, 40.0)));
        run(&mut i, 0.5);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let slider = i.hits.iter().find(|h| h.act == Act::Volume).unwrap().r;
        let inner = slider.inflate(-8.0);
        i.set_pointer(Some((inner.x + inner.w * 0.5, inner.cy())));
        i.press();
        let cmds = i.take_cmds();
        match &cmds[0] {
            Cmd::Phone { what: "volume", body } => assert!((6..=9).contains(&body["value"].as_i64().unwrap()), "{body}"),
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn a_transfer_card_that_missed_its_end_still_goes_away() {
        let mut i = island();
        with_phone(&mut i);
        i.open(View::Transfer("t".into()), Reason::Event(None));
        i.model.feed(&Event::TransferStarted { id: "t".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "a.zip".into(), size: 10, incoming: true });
        i.model.feed(&Event::TransferFinished { id: "t".into(), ok: true, code: String::new(), message: String::new(), path: "x".into() });
        // A received file waits for a choice, then goes all the same.
        let wait = i.cfg.event_secs as f32 + 1.5;
        run(&mut i, wait);
        assert!(!i.is_open());
    }

    #[test]
    fn a_file_offer_held_back_by_a_call_shows_when_the_call_ends() {
        let mut i = island();
        with_phone(&mut i);
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":true,"ringing":true,"canAnswer":true,"name":"Mamá"}) });
        i.notices(n);
        let n = i.model.feed(&Event::TransferOffer { id: "t1".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "foto.jpg".into(), size: 3_000_000 });
        i.notices(n);
        assert_eq!(i.want, View::Call);
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":false}) });
        i.notices(n);
        run(&mut i, 5.0);
        assert!(i.is_open());
        assert_eq!(i.shown, View::Offer);
    }

    #[test]
    fn the_last_slider_value_is_sent_on_release_and_small_wheel_steps_add_up() {
        let mut i = island();
        with_phone(&mut i);
        i.open(View::Page(Page::Controls), Reason::Hover);
        i.set_pointer(Some((CANVAS_W / 2.0, 40.0)));
        run(&mut i, 0.5);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let slider = i.hits.iter().find(|h| h.act == Act::Volume).unwrap().r;
        i.set_pointer(Some((slider.x + slider.w * 0.2, slider.cy())));
        i.press();
        i.take_cmds();
        i.set_pointer(Some((slider.x + slider.w * 0.9, slider.cy())));
        i.moved();
        assert!(i.take_cmds().is_empty(), "throttled");
        i.release();
        assert!(matches!(i.take_cmds().as_slice(), [Cmd::Phone { what: "volume", .. }]));
        for _ in 0..9 {
            i.wheel(0.1);
        }
        assert!(i.take_cmds().is_empty());
        i.wheel(0.2);
        assert_eq!(i.take_cmds().len(), 1);
    }

    #[test]
    fn sizes_are_inside_the_canvas_with_room_for_the_bounce() {
        let mut i = island();
        with_phone(&mut i);
        for n in 0..12 {
            i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.notif.posted".into(), body: json!({"key": format!("{n}"), "app":"A","title":"B","text":"C"}) });
            i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.clip".into(), body: json!({"text": format!("c{n}")}) });
        }
        for v in [View::Page(Page::Home), View::Page(Page::Player), View::Page(Page::Files), View::Page(Page::Notifs), View::Page(Page::Clipboard), View::Page(Page::Controls), View::Page(Page::Status), View::Page(Page::Calendar), View::Call, View::Offer, View::Note, View::Drop] {
            let (w, h) = i.size_of(&v);
            assert!(w * 1.08 <= CANVAS_W && h * 1.08 + 10.0 + 20.0 <= CANVAS_H, "{v:?} {w}x{h}");
        }
        // This computer's controls, all of them and with both sliders, floating.
        i.ui.controls_pc = true;
        i.set_pc_state(PcState { brightness: Some(0.5), ..Default::default() });
        i.cfg.form = "dock".into();
        i.cfg.pc_controls = PC_CONTROLS.join(",");
        let (w, h) = i.size_of(&View::Page(Page::Controls));
        assert!(w * 1.08 <= CANVAS_W && h * 1.08 + 10.0 + 20.0 + DOCK_GAP <= CANVAS_H, "{w}x{h}");
    }

    /// Draws every screen to PNG files for a visual check: `ISLAND_PNG_DIR=/tmp/x cargo test gallery`.
    #[test]
    fn gallery() {
        let Ok(dir) = std::env::var("ISLAND_PNG_DIR") else { return };
        let k = 2.0;
        let art = {
            let (w, h) = (64u32, 64u32);
            let mut data = Vec::new();
            for y in 0..h {
                for x in 0..w {
                    data.extend_from_slice(&[(x * 4) as u8, (y * 3 + 40) as u8, 200u8.saturating_sub((x + y) as u8), 255]);
                }
            }
            super::super::gfx::Image { w, h, data }
        };
        let views: Vec<(&str, View)> = vec![
            ("home", View::Page(Page::Home)),
            ("player", View::Page(Page::Player)),
            ("files", View::Page(Page::Files)),
            ("notifs", View::Page(Page::Notifs)),
            ("clipboard", View::Page(Page::Clipboard)),
            ("controls", View::Page(Page::Controls)),
            ("controls-all", View::Page(Page::Controls)),
            ("call", View::Call),
            ("call-active", View::Call),
            ("live-call", View::Call),
            ("live-ended", View::Call),
            ("live-media", View::Call),
            ("note-chat", View::Note),
            ("offer", View::Offer),
            ("transfer", View::Transfer("x1".into())),
            ("photo", View::Transfer("x2".into())),
            ("file", View::Transfer("x3".into())),
            ("note", View::Note),
            ("drop", View::Drop),
        ];
        for (colour, tag) in [("#000000", "oled"), ("#f2efe9", "light")] {
            for (name, view) in &views {
                let mut cfg = IslandConfig::default();
                cfg.animation = "off".into();
                cfg.color = colour.into();
                if *name == "controls-all" {
                    cfg.controls = CONTROLS.join(",");
                }
                let mut i = Island::new(cfg);
                with_phone(&mut i);
                for (n, (app, title, text)) in [("WhatsApp", "Ana", "¿Vienes a cenar hoy? Te guardé un lugar"), ("Gmail", "Banco", "Tu estado de cuenta está listo"), ("Telegram", "Edwin", "ya lo subí al repo 👍")].iter().enumerate() {
                    i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.notif.posted".into(), body: json!({"key": format!("k{n}"), "app": app, "title": title, "text": text}) });
                }
                for c in ["https://github.com/k0op4/Alero", "Reunión mañana 10:00"] {
                    i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.clip".into(), body: json!({"text": c}) });
                }
                i.model.pc_media = Some(super::super::model::Media { title: "Un Verano Sin Ti".into(), artist: "Bad Bunny".into(), app: "Spotify".into(), playing: true, position_ms: 83_000, duration_ms: 212_000, speed: 1.0, at: Some(Instant::now()), art: Some(art.clone()), ..Default::default() });
                i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":true,"ringing":true,"canAnswer":true,"name":"Mamá"}) });
                i.model.feed(&Event::TransferOffer { id: "o1".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "Vacaciones-2026.mp4".into(), size: 482_000_000 });
                i.model.feed(&Event::TransferStarted { id: "x1".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "informe-final.pdf".into(), size: 8_000_000, incoming: false });
                i.model.feed(&Event::TransferProgress { id: "x1".into(), done: 5_200_000, total: 8_000_000, bytes_per_sec: 3_400_000 });
                i.model.feed(&Event::TransferStarted { id: "x2".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "PXL_20261125_211502.jpg".into(), size: 3_400_000, incoming: true });
                i.model.feed(&Event::TransferFinished { id: "x2".into(), ok: true, code: String::new(), message: String::new(), path: "C:/Descargas/PXL_20261125_211502.jpg".into() });
                i.set_thumb("x2", Some(art.clone()));
                i.model.feed(&Event::TransferStarted { id: "x3".into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: "Contrato-alquiler-2026.pdf".into(), size: 1_250_000, incoming: true });
                i.model.feed(&Event::TransferFinished { id: "x3".into(), ok: true, code: String::new(), message: String::new(), path: "C:/Descargas/Contrato-alquiler-2026.pdf".into() });
                i.model.adb.insert("p".into(), super::super::adb::Radios { wifi: true, bt: true, rotate: false });
                i.note = Note { icon: Some(Icon::Bell), title: "WhatsApp · Ana".into(), text: "¿Vienes a cenar hoy?".into(), good: false, w: 0.0, img: None, badge: None, avatar: None, notif: false };
                let logo = super::super::gfx::Image { w: 8, h: 8, data: [37u8, 211, 102, 255].repeat(64) };
                for n in i.model.notifs.iter_mut().take(2) {
                    n.avatar = Some(art.clone());
                }
                if *name == "note-chat" {
                    i.note.avatar = Some(art.clone());
                    i.note.img = Some(logo);
                }
                if name.starts_with("call-") || name.starts_with("live-") {
                    let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":true,"ringing":false,"name":"\u{2068}Tamarindo 🌰\u{2069}","muted":true}) });
                    i.notices(n);
                    if let Some(c) = i.model.calls.get_mut("p") {
                        c.since = Instant::now().checked_sub(std::time::Duration::from_secs(83));
                    }
                }
                if matches!(*name, "live-ended" | "live-media") {
                    let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":false}) });
                    i.notices(n);
                    if *name == "live-media" {
                        i.call_end.0 = 0.0;
                    }
                }
                if !name.starts_with("live-") {
                    i.open(view.clone(), Reason::Hover);
                }
                i.set_pointer(Some((CANVAS_W / 2.0, 40.0)));
                run(&mut i, 0.8);
                if *name == "drop" {
                    i.drag_over = true;
                }
                let mut cv = i.new_canvas(k);
                i.render(&mut cv);
                // Over a mid-grey "desktop" so the silhouette and rim are visible.
                let mut out = Canvas::new(CANVAS_W, CANVAS_H, k);
                out.pm.fill(tiny_skia::Color::from_rgba8(70, 78, 92, 255));
                out.blit(&cv.pm, 1.0, 1.0, 0.0, 0.0, None);
                let mut rgba = out.pm.data().to_vec();
                for px in rgba.chunks_exact_mut(4) {
                    px[3] = 255;
                }
                let file = std::fs::File::create(format!("{dir}/{tag}-{name}.png")).unwrap();
                let mut enc = png::Encoder::new(file, out.width_px(), out.height_px());
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header().unwrap().write_image_data(&rgba).unwrap();
            }
        }
    }

    /// The new player, lyrics, theme and touch states: `ISLAND_PNG_DIR=/tmp/x cargo test gallery_motion`.
    #[test]
    fn gallery_motion() {
        let Ok(dir) = std::env::var("ISLAND_PNG_DIR") else { return };
        let k = 2.0;
        let art = {
            let (w, h) = (64u32, 64u32);
            let mut data = Vec::new();
            for y in 0..h {
                for _x in 0..w {
                    let t = y as f32 / h as f32;
                    data.extend_from_slice(&[(246.0 - 160.0 * t) as u8, (176.0 - 120.0 * t) as u8, (122.0 + 4.0 * t) as u8, 255]);
                }
            }
            super::super::gfx::Image { w, h, data }
        };
        let save = |i: &mut Island, name: &str| {
            let mut cv = i.new_canvas(k);
            i.render(&mut cv);
            let mut out = Canvas::new(CANVAS_W, CANVAS_H, k);
            out.pm.fill(tiny_skia::Color::from_rgba8(70, 78, 92, 255));
            out.blit(&cv.pm, 1.0, 1.0, 0.0, 0.0, None);
            let mut rgba = out.pm.data().to_vec();
            for px in rgba.chunks_exact_mut(4) {
                px[3] = 255;
            }
            let file = std::fs::File::create(format!("{dir}/m-{name}.png")).unwrap();
            let mut enc = png::Encoder::new(file, out.width_px(), out.height_px());
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        };
        let fresh = |lyrics: bool| {
            let mut cfg = IslandConfig::default();
            cfg.animation = "normal".into();
            let mut i = Island::new(cfg);
            with_phone(&mut i);
            i.model.pc_media = Some(super::super::model::Media { title: "Atardecer en la costa".into(), artist: "Los Demo".into(), app: "Spotify.exe".into(), playing: true, position_ms: 17_000, duration_ms: 214_000, speed: 1.0, at: Some(Instant::now()), art: Some(art.clone()), ..Default::default() });
            i.set_lyrics_pref(lyrics);
            i.set_lyrics("Atardecer en la costa|Los Demo".into(), Some(crate::lyrics::parse_lrc("[00:06.00]Las olas borran lo que fui\n[00:11.00]y el sol se apaga sin decir\n[00:16.00]que el viento guarda tu canción entre la arena y el carbón\n[00:21.00]Camino lento hacia el final\n[00:26.00]de un día largo junto al mar")));
            for (n, (app, title, text, reply)) in [("WhatsApp", "Lucía", "¿Me pasas las fotos de ayer?", true), ("Gmail", "Banco Andino", "Tu estado de cuenta está listo", false)].iter().enumerate() {
                i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.notif.posted".into(), body: json!({"key": format!("k{n}"), "app": app, "title": title, "text": text, "replyable": reply, "markable": true}) });
            }
            for c in ["https://github.com/k0op4/Alero", "Reunión mañana 10:00"] {
                i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.clip".into(), body: json!({"text": c}) });
            }
            i
        };
        // Closed with lyrics: the sung line, themed.
        let mut i = fresh(true);
        run(&mut i, 1.5);
        save(&mut i, "closed-lyric");
        // The player, without and with lyrics; then with the volume open and the pointer on the progress bar.
        let mut i = fresh(false);
        i.open(View::Page(Page::Player), Reason::Hover);
        i.set_pointer(Some((CANVAS_W / 2.0, 40.0)));
        run(&mut i, 1.0);
        save(&mut i, "player");
        let mut i = fresh(true);
        i.open(View::Page(Page::Player), Reason::Hover);
        i.set_pointer(Some((CANVAS_W / 2.0, 40.0)));
        run(&mut i, 1.5);
        save(&mut i, "player-lyrics");
        i.act(Act::VolButton);
        i.set_pointer(Some((CANVAS_W / 2.0 - 200.0, 104.0)));
        run(&mut i, 0.8);
        save(&mut i, "player-lyrics-volume");
        // Controls: a tile caught half-way through switching on.
        let mut i = fresh(false);
        i.open(View::Page(Page::Controls), Reason::Hover);
        i.set_pointer(Some((CANVAS_W / 2.0, 40.0)));
        run(&mut i, 1.0);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let dnd = i.hits.iter().find(|h| h.act == Act::Toggle("dnd")).map(|h| h.r).unwrap();
        i.set_pointer(Some((dnd.x + 12.0, dnd.y + 12.0)));
        i.render(&mut cv);
        i.press();
        i.release();
        run(&mut i, 0.12);
        save(&mut i, "controls-switching");
        run(&mut i, 0.8);
        save(&mut i, "controls-on");
        // Clipboard: just copied.
        let mut i = fresh(false);
        i.open(View::Page(Page::Clipboard), Reason::Hover);
        i.set_pointer(Some((CANVAS_W / 2.0, 40.0)));
        run(&mut i, 1.0);
        i.act(Act::CopyClip(0));
        run(&mut i, 0.5);
        save(&mut i, "clipboard-copied");
        // Notifications: answering one, one read.
        let mut i = fresh(false);
        i.open(View::Page(Page::Notifs), Reason::Hover);
        i.set_pointer(Some((CANVAS_W / 2.0, 80.0)));
        run(&mut i, 0.6);
        i.act(Act::NotifRead("k1".into()));
        i.act(Act::NotifReply("k0".into()));
        i.text("Claro, en un rato");
        i.set_pointer(Some((CANVAS_W / 2.0, 80.0)));
        run(&mut i, 1.0);
        save(&mut i, "notifs-reply");
        i.act(Act::Dismiss("k1".into()));
        run(&mut i, 0.14);
        save(&mut i, "notifs-dismissing");
        // A file over the target, and its landing.
        let mut i = fresh(false);
        i.drag(Drag::Enter);
        run(&mut i, 0.8);
        save(&mut i, "drop-over");
        i.dropped(vec![PathBuf::from("/tmp/informe.pdf")]);
        run(&mut i, 0.18);
        save(&mut i, "drop-landing");
    }

    /// Frames of the opening and of a page change: `ISLAND_PNG_DIR=/tmp/x cargo test frames`.
    #[test]
    fn frames() {
        let Ok(dir) = std::env::var("ISLAND_PNG_DIR") else { return };
        let k = 1.0;
        let mut cfg = IslandConfig::default();
        cfg.animation = "normal".into();
        let mut i = Island::new(cfg);
        with_phone(&mut i);
        i.model.pc_media = Some(super::super::model::Media { title: "Un Verano Sin Ti".into(), artist: "Bad Bunny".into(), app: "Spotify".into(), playing: true, duration_ms: 212_000, speed: 1.0, at: Some(Instant::now()), ..Default::default() });
        i.set_zone(true, false, 0.2);
        i.set_pointer(Some((CANVAS_W / 2.0, 40.0)));
        let mut shots: Vec<(String, f32)> = [0, 30, 60, 90, 120, 160, 220, 320, 450].iter().map(|ms| (format!("open-{ms:03}"), *ms as f32 / 1000.0)).collect();
        let mut t = 0.0f32;
        let dt = 1.0 / 240.0;
        let mut phase2 = false;
        while !shots.is_empty() {
            i.update(dt);
            t += dt;
            if shots[0].1 <= t {
                let (name, _) = shots.remove(0);
                let mut cv = i.new_canvas(k);
                i.render(&mut cv);
                let mut out = Canvas::new(CANVAS_W, CANVAS_H, k);
                out.pm.fill(tiny_skia::Color::from_rgba8(70, 78, 92, 255));
                out.blit(&cv.pm, 1.0, 1.0, 0.0, 0.0, None);
                let mut rgba = out.pm.data().to_vec();
                for px in rgba.chunks_exact_mut(4) {
                    px[3] = 255;
                }
                let file = std::fs::File::create(format!("{dir}/{name}.png")).unwrap();
                let mut enc = png::Encoder::new(file, out.width_px(), out.height_px());
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header().unwrap().write_image_data(&rgba).unwrap();
            }
            if shots.is_empty() && !phase2 {
                phase2 = true;
                run(&mut i, 0.6);
                i.act(Act::Go(Page::Controls));
                t = 0.0;
                shots = [0, 40, 80, 120, 180, 260, 400].iter().map(|ms| (format!("page-{ms:03}"), *ms as f32 / 1000.0)).collect();
            }
        }
    }

    // ---------------------------------------------------------------------------------------- groups of transfers

    fn xfer_start(i: &mut Island, id: &str, size: u64, incoming: bool) {
        let n = i.model.feed(&Event::TransferStarted { id: id.into(), peer_id: "p".into(), peer_name: "Pixel 9a".into(), name: format!("{id}.bin"), size, incoming });
        i.notices(n);
    }

    fn xfer_end(i: &mut Island, id: &str, ok: bool, path: &str) {
        let n = i.model.feed(&Event::TransferFinished { id: id.into(), ok, code: String::new(), message: if ok { String::new() } else { "failed".into() }, path: path.into() });
        i.notices(n);
    }

    #[test]
    fn a_group_card_does_not_say_finished_until_the_last_file_is() {
        let mut i = island();
        with_phone(&mut i);
        for id in ["a", "b", "c"] {
            xfer_start(&mut i, id, 100, false);
        }
        run(&mut i, 0.6);
        assert_eq!(i.want, View::Transfer("a".into()), "one card for the three files");
        assert_eq!(i.size_of(&View::Transfer("a".into())), airdrop::SIZE, "the airdrop card's size: one turns into the other without a resize");
        i.model.feed(&Event::TransferProgress { id: "b".into(), done: 50, total: 100, bytes_per_sec: 10 });
        xfer_end(&mut i, "a", true, "");
        // Well past the 2.4 s a finished card stays: the card of a group with files still moving does not leave.
        run(&mut i, 4.0);
        assert!(i.is_open() && i.want == View::Transfer("a".into()), "one of three done: no end");
        let b = i.model.batches.find("a").unwrap();
        assert_eq!((b.n(), b.finished(), b.closed), (3, 1, false));
        assert!((b.fraction() - 0.5).abs() < 1e-6, "150 of 300 bytes");
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        xfer_end(&mut i, "b", true, "");
        xfer_end(&mut i, "c", true, "");
        run(&mut i, 0.2);
        assert!(!i.model.batches.find("a").unwrap().closed, "inside the gap another file could still join");
        run(&mut i, 0.5);
        assert!(i.model.batches.find("a").unwrap().closed);
        assert!(i.is_open(), "the end card is up");
        run(&mut i, 3.0);
        assert!(!i.is_open(), "and goes after its time");
    }

    #[test]
    fn a_group_that_ends_with_the_island_closed_opens_once_on_its_mosaic() {
        let mut i = island();
        with_phone(&mut i);
        xfer_start(&mut i, "a", 10, true);
        xfer_start(&mut i, "b", 10, true);
        run(&mut i, 0.6);
        i.close();
        run(&mut i, 1.0);
        assert!(!i.is_open());
        xfer_end(&mut i, "a", true, "x/a.bin");
        xfer_end(&mut i, "b", true, "x/b.bin");
        assert!(i.take_cmds().iter().all(|c| !matches!(c, Cmd::Thumb { .. })), "no preview for a group's files");
        run(&mut i, 2.0);
        assert_eq!(i.want, View::Transfer("a".into()));
        assert!(i.is_open() && i.ui.mosaic.done_pop() > 0.5, "the tick, after the tiles arrived");
        // Once: after it leaves nothing opens again.
        run(&mut i, 9.0);
        assert!(!i.is_open());
        run(&mut i, 3.0);
        assert!(!i.is_open());
    }

    #[test]
    fn a_group_with_a_failure_says_how_many_completed() {
        let mut i = island();
        with_phone(&mut i);
        for id in ["a", "b", "c"] {
            xfer_start(&mut i, id, 10, false);
        }
        run(&mut i, 0.6);
        i.close();
        run(&mut i, 1.0);
        xfer_end(&mut i, "a", true, "");
        xfer_end(&mut i, "b", false, "");
        xfer_end(&mut i, "c", true, "");
        run(&mut i, 1.5);
        assert_eq!(i.want, View::Transfer("a".into()), "on the card, with its tiles");
        let b = i.model.batches.find("a").unwrap();
        assert!(b.closed && b.failed() == 1 && b.partial().starts_with('2'));
    }

    #[test]
    fn the_closed_island_shows_the_groups_progress_while_it_lasts() {
        let mut i = island();
        with_phone(&mut i);
        xfer_start(&mut i, "a", 100, false);
        run(&mut i, 0.6);
        i.close();
        run(&mut i, 1.0);
        assert_ne!(i.live(), Some(Live::Xfer), "one file keeps looking as it did: no pill");
        xfer_start(&mut i, "b", 100, false);
        run(&mut i, 1.0);
        assert_eq!(i.live(), Some(Live::Xfer));
        assert!(i.rest_size().0 >= LIVE.0);
        i.model.feed(&Event::TransferProgress { id: "a".into(), done: 100, total: 100, bytes_per_sec: 1 });
        i.model.feed(&Event::TransferProgress { id: "b".into(), done: 50, total: 100, bytes_per_sec: 1 });
        i.dirty = true;
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        assert!(cv.pm.data().iter().any(|v| *v != 0), "the pill is drawn");
        assert!((i.model.batches.active().unwrap().fraction() - 0.75).abs() < 1e-6);
        // A call has the pill first.
        i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":true,"ringing":false,"name":"Ana"}) });
        assert_eq!(i.live(), Some(Live::Call));
        i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.call".into(), body: json!({"active":false}) });
        xfer_end(&mut i, "a", true, "");
        xfer_end(&mut i, "b", true, "");
        run(&mut i, 1.0);
        assert_eq!(i.live(), Some(Live::Xfer), "the ring keeps its tick for a moment");
        run(&mut i, 3.0);
        assert_ne!(i.live(), Some(Live::Xfer));
    }

    #[test]
    fn cancelling_a_group_cancels_every_file_still_moving() {
        let mut i = island();
        with_phone(&mut i);
        for id in ["a", "b", "c"] {
            xfer_start(&mut i, id, 10, false);
        }
        xfer_end(&mut i, "b", true, "");
        i.act(Act::Cancel("a".into()));
        let cancelled: Vec<String> = i.take_cmds().into_iter().filter_map(|c| if let Cmd::Cancel(id) = c { Some(id) } else { None }).collect();
        assert_eq!(cancelled, vec!["a".to_string(), "c".to_string()]);
        // A lone file: exactly its own.
        xfer_start(&mut i, "x", 10, true);
        i.act(Act::Cancel("x".into()));
        assert!(matches!(i.take_cmds().as_slice(), [Cmd::Cancel(id)] if id == "x"));
    }

    #[test]
    fn a_lone_received_file_keeps_its_preview_card_and_a_group_of_them_has_none() {
        let mut i = island();
        with_phone(&mut i);
        xfer_start(&mut i, "in", 10, true);
        run(&mut i, 0.6);
        xfer_end(&mut i, "in", true, "x/photo.png");
        // Another file could still join: no end yet, the card stays at full bar without a result or buttons.
        run(&mut i, 0.5);
        assert!(i.model.held("in") && i.want == View::Transfer("in".into()));
        assert!(i.take_cmds().iter().all(|c| !matches!(c, Cmd::Thumb { .. })));
        assert_eq!(i.size_of(&View::Transfer("in".into())), (384.0, 92.0));
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        assert!(i.hits.iter().all(|h| !matches!(h.act, Act::OpenFile(_) | Act::ShowFile(_) | Act::Discard(_) | Act::Cancel(_))));
        run(&mut i, 0.5);
        assert!(i.take_cmds().iter().any(|c| matches!(c, Cmd::Thumb { id, .. } if id == "in")));
        assert_eq!(i.size_of(&View::Transfer("in".into())), (440.0, 156.0));
        i.render(&mut cv);
        assert!(i.hits.iter().any(|h| matches!(h.act, Act::OpenFile(_))) && i.hits.iter().any(|h| matches!(h.act, Act::ShowFile(_))) && i.hits.iter().any(|h| matches!(h.act, Act::Discard(_))));
        assert_eq!(i.xfer_life("in"), i.cfg.event_secs as f32, "it waits for a choice");
        // Later, two files at once: one progress card, no Open/Folder/Discard.
        let mut g = island();
        with_phone(&mut g);
        xfer_start(&mut g, "p1", 10, true);
        xfer_start(&mut g, "p2", 10, true);
        xfer_end(&mut g, "p1", true, "x/p1.png");
        assert!(g.take_cmds().iter().all(|c| !matches!(c, Cmd::Thumb { .. })));
        assert_eq!(g.size_of(&View::Transfer("p1".into())), airdrop::SIZE);
    }

    #[test]
    fn a_small_received_file_never_says_received_when_a_second_one_follows() {
        let mut i = island();
        with_phone(&mut i);
        xfer_start(&mut i, "p1", 10, true);
        run(&mut i, 0.5);
        xfer_end(&mut i, "p1", true, "x/p1.png");
        run(&mut i, 0.3);
        xfer_start(&mut i, "p2", 10, true);
        for _ in 0..30 {
            run(&mut i, 0.1);
            assert!(i.take_cmds().iter().all(|c| !matches!(c, Cmd::Thumb { .. })));
            assert_eq!(i.size_of(&View::Transfer("p1".into())), airdrop::SIZE, "a group card, never the received one");
        }
        assert_eq!(i.model.batches.find("p1").unwrap().n(), 2);
        xfer_end(&mut i, "p2", true, "x/p2.png");
        run(&mut i, 0.5);
        assert!(!i.model.batches.find("p1").unwrap().closed);
        run(&mut i, 0.5);
        assert!(i.model.batches.find("p1").unwrap().closed);
    }

    #[test]
    fn downloads_of_this_computer_never_join_a_group() {
        let mut i = island();
        with_phone(&mut i);
        xfer_start(&mut i, "a", 10, true);
        for n in 0..3 {
            let id = format!("{}/dl/{n}.part", super::super::pc::PC_ID);
            let e = Event::TransferStarted { id, peer_id: String::new(), peer_name: String::new(), name: "d".into(), size: 0, incoming: true };
            let n = i.model.feed(&e);
            i.notices(n);
        }
        assert_eq!(i.model.batches.find("a").unwrap().n(), 1);
        assert!(i.model.batches.active().is_none());
    }

    #[test]
    fn dropped_files_end_on_their_own_card_and_the_group_adds_no_second_one() {
        let mut i = island();
        with_phone(&mut i);
        i.drag(Drag::Enter);
        i.dropped(vec![PathBuf::from("a.bin"), PathBuf::from("b.bin")]);
        for id in ["a", "b"] {
            xfer_start(&mut i, id, 10, false);
        }
        run(&mut i, 0.6);
        for id in ["a", "b"] {
            xfer_end(&mut i, id, true, "");
        }
        let mut t = 0.0;
        while t < 6.0 {
            run(&mut i, 0.1);
            t += 0.1;
            assert_ne!(i.want, View::Note, "no second card or note for the same files");
            assert!(!matches!(i.want, View::Transfer(_)));
        }
        assert!(!i.is_open());
    }

    // ---------------------------------------------------------------------------------------- notifications

    fn post(i: &mut Island, key: &str, text: &str) {
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: "pb.x.notif.posted".into(), body: json!({"key":key,"app":"Chat","title":"Ana","text":text,"replyable":true,"messages":[{"text":text,"out":false}]}) });
        i.notices(n);
    }

    fn say(i: &mut Island, kind: &str, body: Value) {
        let n = i.model.feed(&Event::Message { peer_id: "p".into(), kind: kind.into(), body });
        i.notices(n);
    }

    #[test]
    fn the_note_of_a_notification_that_goes_away_closes() {
        for how in ["removed", "reply-island", "reply-app", "disconnect", "snapshot"] {
            let mut i = island();
            with_phone(&mut i);
            post(&mut i, "k", "hola");
            run(&mut i, 0.5);
            assert_eq!(i.want, View::Note, "{how}");
            assert_eq!(i.note_key.as_deref(), Some("k"));
            match how {
                "removed" => say(&mut i, "pb.x.notif.removed", json!({"key":"k"})),
                "reply-island" => say(&mut i, "pb.x.notif.reply.result", json!({"key":"k","ok":true,"request":"island-1"})),
                "reply-app" => say(&mut i, "pb.x.notif.reply.result", json!({"key":"k","ok":true,"request":"123:4"})),
                "snapshot" => say(&mut i, "pb.x.notif.snapshot", json!({"items":[]})),
                _ => {
                    let peer = PeerView { id: "p".into(), name: "Pixel 9a".into(), addr: String::new(), state: PeerState::Disconnected, trusted: true, detail: String::new() };
                    let n = i.model.feed(&Event::PeerChanged { peer });
                    i.notices(n);
                }
            }
            run(&mut i, 1.0);
            assert!(!i.is_open(), "{how}: the note went");
            assert!(i.model.notifs.is_empty(), "{how}");
            assert_eq!(i.model.unread(Instant::now() - std::time::Duration::from_secs(10)), 0, "{how}");
        }
    }

    #[test]
    fn answering_from_the_island_removes_the_notification_and_a_failure_still_flashes() {
        let mut i = island();
        with_phone(&mut i);
        post(&mut i, "k", "hola");
        post(&mut i, "j", "otra");
        i.open(View::Page(Page::Notifs), Reason::Key);
        run(&mut i, 0.5);
        i.act(Act::NotifReply("k".into()));
        i.ui.reply_text = "ok".into();
        i.act(Act::SendReply("k".into()));
        assert!(i.ui.replying.is_none() && i.ui.replied.contains_key("k"));
        say(&mut i, "pb.x.notif.reply.result", json!({"key":"k","ok":true,"request":"island-9"}));
        assert!(i.model.notifs.iter().all(|n| n.key != "k") && i.ui.replied.is_empty());
        assert_eq!(i.model.notifs.len(), 1);
        run(&mut i, 0.5);
        assert_eq!(i.shown, View::Page(Page::Notifs), "the open page stays, without the row");
        // A failed answer typed on the island says so; the notification stays.
        say(&mut i, "pb.x.notif.reply.result", json!({"key":"j","ok":false,"request":"island-10"}));
        run(&mut i, 0.5);
        assert_eq!(i.want, View::Note);
        assert_eq!(i.model.notifs.len(), 1);
    }

    #[test]
    fn a_reply_and_mark_read_go_to_the_phone_that_sent_the_notification() {
        let mut i = island();
        with_phone(&mut i);
        let from = |i: &mut Island, peer: &str| {
            let n = i.model.feed(&Event::Message { peer_id: peer.into(), kind: "pb.x.notif.posted".into(), body: json!({"key":"k","app":"Chat","title":"Ana","text":peer,"replyable":true,"markable":true}) });
            i.notices(n);
        };
        from(&mut i, "b");
        i.take_cmds();
        i.act(Act::NotifRead("k".into()));
        assert!(i.take_cmds().contains(&Cmd::NotifRead { key: "k".into(), peer: Some("b".into()) }));
        i.act(Act::NotifReply("k".into()));
        // Another phone takes the row over while the answer is being written: it still goes to the first.
        from(&mut i, "c");
        i.ui.reply_text = "ok".into();
        i.act(Act::SendReply("k".into()));
        assert!(i.take_cmds().contains(&Cmd::NotifReply { key: "k".into(), peer: Some("b".into()), text: "ok".into() }));
    }

    #[test]
    fn a_phone_key_that_looks_like_windows_dismisses_nothing_there() {
        let mut i = island();
        with_phone(&mut i);
        post(&mut i, "win:7", "hola");
        i.take_cmds();
        i.drop_notif("win:7");
        assert!(i.model.notifs.is_empty());
        assert!(!i.take_cmds().iter().any(|c| matches!(c, Cmd::WinDismiss(_))));
    }

    #[test]
    fn an_answer_sent_from_the_app_changes_nothing_but_the_list() {
        let mut i = island();
        with_phone(&mut i);
        post(&mut i, "k", "hola");
        i.close();
        run(&mut i, 1.0);
        assert!(!i.is_open());
        say(&mut i, "pb.x.notif.reply.result", json!({"key":"k","ok":true,"request":"1:2"}));
        say(&mut i, "pb.x.notif.reply.result", json!({"key":"zz","ok":false,"request":"1:3","error":"expired"}));
        run(&mut i, 1.0);
        assert!(!i.is_open() && i.model.notifs.is_empty());
    }

    // ---------------------------------------------------------------------------------------- clipboard history

    #[test]
    fn the_clipboard_history_stays_and_can_be_seen_without_a_phone() {
        let mut i = island();
        with_phone(&mut i);
        say(&mut i, "pb.x.clip", json!({"text":"uno"}));
        say(&mut i, "pb.x.clip", json!({"text":"dos"}));
        let gone = PeerView { id: "p".into(), name: "Pixel 9a".into(), addr: String::new(), state: PeerState::Disconnected, trusted: true, detail: String::new() };
        let n = i.model.feed(&Event::PeerChanged { peer: gone });
        i.notices(n);
        let n = i.model.feed(&Event::PeerGone { id: "p".into() });
        i.notices(n);
        assert!(i.model.target().is_none());
        i.open(View::Page(Page::Clipboard), Reason::Key);
        run(&mut i, 2.0);
        assert_eq!(i.shown, View::Page(Page::Clipboard), "validate leaves the page alone");
        assert_eq!(i.model.clips.len(), 2);
        assert_eq!(i.size_of(&View::Page(Page::Clipboard)).1, 116.0 + 38.0 * 2.0, "the rows are there");
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        assert!(i.hits.iter().any(|h| matches!(h.act, Act::CopyClip(0))), "and they can be copied");
        i.act(Act::CopyClip(1));
        assert!(i.take_cmds().iter().any(|c| matches!(c, Cmd::CopyText(t) if t == "uno")));
    }

    // ---------------------------------------------------------------------------------------- the mosaic

    fn live_island() -> Island {
        let mut i = Island::new(IslandConfig::default());
        with_phone(&mut i);
        i
    }

    /// Every pixel outside the island's body (plus a margin for its rim and the drop target's faint halo) is clear.
    fn assert_inside_body(i: &Island, cv: &Canvas, margin: (f32, f32), what: &str) {
        let (p, k) = (i.pill(), cv.k);
        let (w, h) = (cv.width_px() as usize, cv.height_px() as usize);
        let (x0, x1, y1) = (((p.x - margin.0) * k).floor().max(0.0) as usize, ((p.right() + margin.0) * k).ceil() as usize, ((p.bottom() + margin.1) * k).ceil() as usize);
        let px = cv.pm.data();
        for y in 0..h {
            for x in 0..w {
                if !(x >= x0 && x < x1 && y < y1) {
                    assert_eq!(px[(y * w + x) * 4 + 3], 0, "{what}: pixel ({x}, {y}) outside the body, scale {k}");
                }
            }
        }
    }

    fn drop_pixels(cv: &Canvas) -> usize {
        cv.pm.data().chunks_exact(4).filter(|p| p[3] != 0).count()
    }

    #[test]
    fn the_tiles_fly_in_and_the_card_then_asks_for_no_more_frames() {
        let mut i = live_island();
        for n in 0..6 {
            xfer_start(&mut i, &format!("f{n}"), 100, false);
        }
        let mut cv = i.new_canvas(1.5);
        let mut busy = 0;
        for _ in 0..60 {
            i.update(1.0 / 60.0);
            i.render(&mut cv);
            busy += i.take_dirty() as usize;
        }
        assert!(busy > 20, "the card opens and the tiles fly: frames are asked for");
        // Nothing moves any more (a progress that stands still, no hover): the loop may sleep.
        run(&mut i, 2.0);
        while i.clock.fract() < 0.3 || i.clock.fract() > 0.7 {
            i.update(1.0 / 60.0);
        }
        i.take_dirty();
        assert!(!i.update(1.0 / 60.0).animating, "a steady card needs no frames");
        i.model.feed(&Event::TransferProgress { id: "f0".into(), done: 50, total: 100, bytes_per_sec: 5 });
        i.mark_dirty();
        for _ in 0..30 {
            i.update(1.0 / 60.0);
            i.render(&mut cv);
        }
        i.take_dirty();
        for _ in 0..90 {
            i.update(1.0 / 60.0);
        }
        while i.clock.fract() < 0.3 || i.clock.fract() > 0.7 {
            i.update(1.0 / 60.0);
        }
        i.take_dirty();
        assert!(!i.update(1.0 / 60.0).animating, "the fill settled");
    }

    #[test]
    fn the_group_card_never_leaves_the_body_whatever_the_scale_or_the_count() {
        for (k, n, incoming) in [(1.0, 3, false), (2.0, 7, true), (1.5, 100, false), (2.0, 100, true)] {
            let mut i = live_island();
            let mut cv = i.new_canvas(k);
            for f in 0..n {
                xfer_start(&mut i, &format!("f{f}"), if f % 5 == 0 { 0 } else { 1000 }, incoming);
            }
            for step in 0..200 {
                if step == 50 {
                    for f in 0..n {
                        i.model.feed(&Event::TransferProgress { id: format!("f{f}"), done: 400, total: 1000, bytes_per_sec: 10 });
                    }
                }
                if step == 110 || step == 150 {
                    for f in (if step == 110 { 0 } else { n / 2 })..(if step == 110 { n / 2 } else { n }) {
                        xfer_end(&mut i, &format!("f{f}"), f % 7 != 3, &format!("x/f{f}.png"));
                    }
                }
                i.update(1.0 / 60.0);
                i.render(&mut cv);
                // Only the settled card, and a frame in five: while the island grows its shape clips the content.
                if step % 5 == 0 && i.size_of(&i.shown.clone()) == (i.pill().w.round(), i.pill().h.round()) && i.is_open() {
                    assert_inside_body(&i, &cv, (26.0, 3.0), &format!("{n} files step {step}"));
                }
            }
            assert!(i.is_open() && matches!(i.shown, View::Transfer(_)), "{n} files");
        }
    }

    #[test]
    fn a_hundred_files_show_ten_tiles_the_last_one_saying_how_many_more() {
        let mut i = live_island();
        for f in 0..100 {
            xfer_start(&mut i, &format!("f{f}"), 10, false);
        }
        run(&mut i, 2.0);
        let b = i.model.batches.find("f0").unwrap();
        assert_eq!(b.n(), 100);
        assert_eq!(i.ui.mosaic.key(), "f0");
        // The same card with 9 files has no "+N": more pixels are lit by the text in the last tile.
        let mut cv = i.new_canvas(2.0);
        i.render(&mut cv);
        let many = cv.pm.data().to_vec();
        let mut j = live_island();
        for f in 0..10 {
            xfer_start(&mut j, &format!("f{f}"), 10, false);
        }
        run(&mut j, 2.0);
        let mut cv2 = j.new_canvas(2.0);
        j.render(&mut cv2);
        assert_ne!(many, cv2.pm.data(), "tile 10 is '+91' with a hundred files and a file with ten");
        // A 100-file group still closes properly.
        for f in 0..100 {
            xfer_end(&mut i, &format!("f{f}"), true, "");
        }
        run(&mut i, 1.0);
        assert!(i.model.batches.find("f0").unwrap().closed);
        assert_eq!(i.model.batches.find("f0").unwrap().ok(), 100);
    }

    #[test]
    fn empty_files_and_failures_draw_and_end_without_dividing_by_zero() {
        let mut i = live_island();
        for f in 0..3 {
            xfer_start(&mut i, &format!("z{f}"), 0, false);
        }
        let mut cv = i.new_canvas(1.0);
        run(&mut i, 0.8);
        i.render(&mut cv);
        xfer_end(&mut i, "z0", true, "");
        xfer_end(&mut i, "z1", false, "");
        run(&mut i, 0.5);
        i.render(&mut cv);
        xfer_end(&mut i, "z2", true, "");
        run(&mut i, 1.5);
        i.render(&mut cv);
        let b = i.model.batches.find("z0").unwrap();
        assert!(b.closed && (b.ok(), b.failed()) == (2, 1));
        assert_eq!(i.xfer_life("z0"), 4.0, "a failure is given time to be read");
    }

    #[test]
    fn reduced_motion_has_no_flights_waves_or_ripples() {
        let mut i = island();
        with_phone(&mut i);
        for f in 0..5 {
            xfer_start(&mut i, &format!("f{f}"), 100, false);
        }
        run(&mut i, 0.6);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let before = cv.pm.data().to_vec();
        // Time passes with the same progress: nothing wobbles (a surface that ripples would change the pixels).
        run(&mut i, 0.37);
        i.render(&mut cv);
        assert_eq!(before, cv.pm.data(), "no ripple, no flight");
        for f in 0..5 {
            xfer_end(&mut i, &format!("f{f}"), true, "");
        }
        run(&mut i, 0.2);
        assert!(!i.ui.mosaic.update(0.0, true), "no wave to run");
        run(&mut i, 0.6);
        assert!(i.ui.mosaic.done_pop() >= 1.0, "the tick is there at once");
    }

    #[test]
    fn the_closed_island_stacks_the_first_files_and_ticks_the_ring_at_the_end() {
        let mut i = live_island();
        for f in 0..5 {
            xfer_start(&mut i, &format!("f{f}"), 100, false);
        }
        run(&mut i, 0.6);
        i.close();
        run(&mut i, 1.2);
        assert_eq!(i.live(), Some(Live::Xfer));
        let asks: Vec<_> = i.take_cmds().into_iter().filter_map(|c| if let Cmd::BatchThumb { id, path } = c { Some((id, path)) } else { None }).collect();
        assert_eq!(asks, vec![("f0".to_string(), None)], "one preview at a time, a send asks the engine");
        let mut cv = i.new_canvas(2.0);
        i.render(&mut cv);
        let plain = cv.pm.data().to_vec();
        i.set_batch_thumb("f0", Image::from_rgba(8, 8, [220, 60, 60, 255].repeat(64)));
        i.render(&mut cv);
        assert_ne!(plain, cv.pm.data(), "the first tile shows its picture in the stack");
        i.update(0.02);
        assert!(i.take_cmds().iter().any(|c| matches!(c, Cmd::BatchThumb { id, .. } if id == "f1")), "the next one is asked once the first is answered");
        // Never outside the closed box, from the first file to the tick.
        for f in 0..5 {
            xfer_end(&mut i, &format!("f{f}"), true, "");
        }
        for _ in 0..180 {
            i.update(1.0 / 60.0);
            if !i.is_open() {
                let b = i.rest_box().expect("closed");
                i.render(&mut cv);
                let (w, h, k) = (cv.width_px() as usize, cv.height_px() as usize, cv.k);
                let (x0, x1, y1) = ((b.x * k).floor() as usize, ((b.right() * k).ceil() as usize).min(w), ((b.bottom() * k).ceil() as usize).min(h));
                for y in 0..h {
                    for x in 0..w {
                        if !(x >= x0 && x < x1 && y < y1) {
                            assert_eq!(cv.pm.data()[(y * w + x) * 4 + 3], 0, "({x}, {y}) outside the box");
                        }
                    }
                }
            }
        }
        assert!(i.ui.mosaic.done_pop() > 1.0 - 1e-3 || i.ui.mosaic.done_pop() > 0.9, "the ring got its tick");
    }

    #[test]
    fn previews_are_few_one_at_a_time_and_forgotten_with_the_group() {
        let mut i = live_island();
        for f in 0..100 {
            xfer_start(&mut i, &format!("f{f}"), 10, false);
        }
        let mut asked = Vec::new();
        for _ in 0..200 {
            i.update(1.0 / 60.0);
            for c in i.take_cmds() {
                if let Cmd::BatchThumb { id, path } = c {
                    assert!(path.is_none());
                    asked.push(id.clone());
                    i.set_batch_thumb(&id, Image::from_rgba(4, 4, [9, 90, 190, 255].repeat(16)));
                }
            }
        }
        assert_eq!(asked.len(), mosaic::SLOTS, "{asked:?}");
        assert_eq!(i.ui.mosaic.thumbs(), mosaic::SLOTS);
        for f in 0..100 {
            xfer_end(&mut i, &format!("f{f}"), true, "");
        }
        // Forgotten (ten minutes later): the pictures go with it.
        i.clock += 700.0;
        i.model.batches.tidy(i.clock, 600.0);
        run(&mut i, 3.0);
        assert_eq!(i.ui.mosaic.thumbs(), 0);
        // A received file is asked for with its saved path, once it is saved.
        let mut r = live_island();
        xfer_start(&mut r, "a", 10, true);
        xfer_start(&mut r, "b", 10, true);
        run(&mut r, 0.3);
        assert!(r.take_cmds().iter().all(|c| !matches!(c, Cmd::BatchThumb { .. })), "nothing saved yet");
        xfer_end(&mut r, "a", true, "C:/Descargas/a.png");
        run(&mut r, 0.1);
        assert!(r.take_cmds().contains(&Cmd::BatchThumb { id: "a".into(), path: Some("C:/Descargas/a.png".into()) }));
    }

    #[test]
    fn several_dropped_files_turn_the_airdrop_card_into_the_mosaic_and_one_file_does_not() {
        let mut i = live_island();
        i.drag(Drag::Enter);
        i.dropped(vec![PathBuf::from("a.bin"), PathBuf::from("b.bin"), PathBuf::from("c.bin")]);
        for id in ["a", "b", "c"] {
            xfer_start(&mut i, id, 100, false);
        }
        let mut cv = i.new_canvas(2.0);
        let mut fades = 0;
        for _ in 0..45 {
            i.update(1.0 / 60.0);
            i.render(&mut cv);
            if i.ui.air_xf > 0.0 && i.ui.air_xf < 1.0 {
                fades += 1;
                assert!(i.ui.scratch.is_some(), "the group's card is drawn apart while it fades in");
                assert_inside_body(&i, &cv, (41.0, 19.0), "the fade");
            }
        }
        assert!(fades >= 3 && fades < 30, "a short fade: {fades} frames");
        assert_eq!(i.want, View::Drop, "it stays on the drop card: no second card");
        assert!(i.ui.scratch.is_none(), "freed once it is over");
        assert_eq!(i.size_of(&View::Drop), airdrop::SIZE);
        assert!(i.hits.iter().any(|h| matches!(h.act, Act::Cancel(_))), "the group's cancel button");
        // The end is drawn on that same card and it leaves after its time.
        for id in ["a", "b", "c"] {
            xfer_end(&mut i, id, true, "");
        }
        run(&mut i, 0.8);
        assert!(i.model.batches.find("a").unwrap().closed && i.is_open());
        run(&mut i, 7.0);
        assert!(!i.is_open() && !i.ui.air.active() && i.ui.air_xf == 0.0 && !i.ui.air_many);
        // One file: the airdrop card, untouched.
        let mut j = live_island();
        j.drag(Drag::Enter);
        j.dropped(vec![PathBuf::from("a.bin")]);
        xfer_start(&mut j, "a", 100, false);
        run(&mut j, 1.5);
        assert_eq!(j.ui.air_xf, 0.0);
        assert!(!j.ui.air_many);
    }

    #[test]
    fn a_received_group_offers_its_folder_once_it_is_over() {
        let mut i = live_island();
        xfer_start(&mut i, "a", 10, true);
        xfer_start(&mut i, "b", 10, true);
        run(&mut i, 0.5);
        xfer_end(&mut i, "a", true, "C:/Descargas/a.png");
        xfer_end(&mut i, "b", true, "C:/Descargas/b.png");
        let mut cv = i.new_canvas(1.0);
        run(&mut i, 0.5);
        i.render(&mut cv);
        assert!(i.hits.iter().all(|h| !matches!(h.act, Act::ShowFile(_))), "not before the group is over");
        run(&mut i, 1.0);
        i.render(&mut cv);
        let folder = i.hits.iter().find(|h| matches!(h.act, Act::ShowFile(_))).map(|h| h.act.clone());
        assert_eq!(folder, Some(Act::ShowFile("a".into())));
        assert_eq!(i.xfer_life("a"), i.cfg.event_secs as f32, "it waits for the click");
        i.act(Act::ShowFile("a".into()));
        assert!(i.take_cmds().contains(&Cmd::ShowFile("C:/Descargas/a.png".into())));
        // A send has no folder to show.
        let mut s = live_island();
        xfer_start(&mut s, "x", 10, false);
        xfer_start(&mut s, "y", 10, false);
        xfer_end(&mut s, "x", true, "");
        xfer_end(&mut s, "y", true, "");
        run(&mut s, 1.5);
        s.render(&mut cv);
        assert!(s.hits.iter().all(|h| !matches!(h.act, Act::ShowFile(_))));
        let _ = drop_pixels(&cv);
    }
}

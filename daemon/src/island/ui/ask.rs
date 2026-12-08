//! Claude Code asking from the island: permission requests and questions that come from its hooks (see
//! `pb_core::claude` and `alero-cli claude-hook`). A queue of cards; the person answers with the pointer (or the keys
//! once they clicked the card) and the answer goes back through the channel each request carries.
//!
//! The mascot here has moods: calm for a routine request, alarmed for a risky one, curious for a question, and it
//! nods or shakes its head at the answer.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

use pb_core::claude::{self, Answer, Kind, Request, Risk, Tag, Why};
use serde_json::{json, Value};

use super::*;

/// Requests waiting at most; the rest are left to the terminal.
const MAX_PENDING: usize = 8;
/// An answered card stays this long, so the mascot can nod or shake its head.
const HOLD: f64 = 0.7;
/// A new card (or the next question) takes no click or key for this long: the one that was meant for the card before
/// it must not land on it.
const ARM: f64 = 0.4;
/// Rows of the preview and of a question's text.
const PREVIEW_ROWS: usize = 6;
const AMBER: Rgb = [255, 159, 10];
const HEADER: f32 = 64.0;
const CARD_W: f32 = 460.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Verdict {
    Yes,
    No,
    Sent,
}

pub struct Item {
    pub req: Request,
    reply: Sender<Value>,
    gone: Arc<AtomicBool>,
    /// Clock time the request gives up (a Stop card: goes away).
    deadline: f64,
    /// When it became the card on screen (the mascot's entrance).
    shown_at: Option<f64>,
    /// From this time on the card answers to clicks and keys.
    armed_at: f64,
    /// What "always allow" would do, when it is fair to offer it: the whole request is on view, it reads as it is, and
    /// a rule for a whole tool is not offered on a risky one.
    always: Option<claude::Always>,
    risk: (Risk, Option<Why>),
    head: String,
    rows: Vec<(Tag, String)>,
    code: bool,
    /// Per question, its text wrapped.
    qtext: Vec<Vec<String>>,
    q: usize,
    picks: Vec<Vec<usize>>,
    marks: Vec<bool>,
    answered: Option<(Verdict, f64)>,
    /// The answer went out (it goes only once).
    replied: bool,
    size: (f32, f32),
    /// Seconds a Stop card stays after the pointer leaves it.
    timeout: f32,
}

impl Item {
    fn kind(&self) -> Kind {
        self.req.kind
    }

    fn done(&self) -> bool {
        self.replied
    }

    fn question(&self) -> Option<&claude::Question> {
        self.req.questions.get(self.q)
    }

    fn shown_options(&self) -> usize {
        self.question().map_or(0, |q| q.options.len().min(5))
    }
}

#[derive(Default)]
pub struct Queue {
    items: VecDeque<Item>,
    /// The last card to leave, drawn while the island folds away.
    ghost: Option<Item>,
    /// The island holds the keyboard for it.
    pub kbd: bool,
    last_tick: i64,
}

impl Queue {
    pub fn current(&self) -> Option<&Item> {
        self.items.front().or(self.ghost.as_ref())
    }

    pub fn size(&self) -> (f32, f32) {
        self.current().map_or((CARD_W, 100.0), |i| i.size)
    }

    /// Requests that still wait for the person.
    pub fn pending(&self) -> usize {
        self.items.iter().filter(|i| !i.done() && i.kind() != Kind::Stop).count()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// `s` in rows of at most `max` logical units: at spaces when it can, in the middle of a word when it must; the last
/// row ends in "…" when there is more.
fn wrap_rows(fonts: &mut Fonts, s: &str, size: f32, w: Weight, max: f32, rows: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let (mut cur, mut width, mut space): (String, f32, Option<usize>) = (String::new(), 0.0, None);
    let mut cut = false;
    for ch in s.chars() {
        if ch == ' ' && cur.is_empty() {
            continue;
        }
        let adv = fonts.measure(ch.encode_utf8(&mut [0; 4]), size, w);
        if width + adv > max && !cur.is_empty() {
            let at = space.filter(|k| *k > 0).unwrap_or(cur.len());
            let rest = cur.split_off(at);
            out.push(std::mem::take(&mut cur).trim_end().to_string());
            cur = rest.trim_start().to_string();
            width = fonts.measure(&cur, size, w);
            space = None;
            if out.len() == rows {
                cut = true;
                break;
            }
        }
        if ch == ' ' {
            space = Some(cur.len());
        }
        cur.push(ch);
        width += adv;
    }
    if !cut && !cur.is_empty() {
        out.push(cur);
    }
    if out.len() > rows || cut {
        out.truncate(rows);
        if let Some(last) = out.last_mut() {
            *last = fonts.fit(&format!("{last}…"), size, w, max);
        }
    }
    out
}

fn why_text(w: Why) -> &'static str {
    match w {
        Why::Delete => t("borra archivos", "deletes files"),
        Why::Sudo => t("con privilegios", "with privileges"),
        Why::ForcePush => t("fuerza un push", "force push"),
        Why::Reset => t("descarta cambios", "discards changes"),
        Why::PipeToShell => t("ejecuta lo descargado", "runs a download"),
        Why::Outside => t("fuera del proyecto", "outside the project"),
        Why::Secrets => t("claves o secretos", "keys or secrets"),
        Why::System => t("disco o sistema", "disk or system"),
        Why::Network => t("usa la red", "uses the network"),
        Why::Install => t("instala o publica", "installs or publishes"),
        Why::Edit => t("modifica archivos", "changes files"),
        Why::Exec => t("código en línea", "inline code"),
    }
}

fn dest_text(d: &str) -> &'static str {
    match d {
        "session" => t("solo en esta sesión", "this session only"),
        "localSettings" => t("en este proyecto, solo para ti", "in this project, only for you"),
        "projectSettings" => t("en este proyecto, compartido", "in this project, shared"),
        _ => t("en todos tus proyectos", "in all your projects"),
    }
}

fn always_text(a: &claude::Always) -> String {
    let what = match a.what {
        "rule" if a.broad => format!("{} {}", t("Siempre permitir TODO", "Always allow ALL of"), a.detail),
        "rule" => format!("{} {}", t("Siempre permitir", "Always allow"), a.detail),
        "dir" => format!("{} {}", t("Permitir la carpeta", "Allow the folder"), a.detail),
        _ => t("Aceptar las ediciones sin preguntar", "Accept edits without asking").to_string(),
    };
    format!("{what} · {}", dest_text(a.dest))
}

fn tool_icon(tool: &str) -> Icon {
    match tool {
        "Bash" | "PowerShell" => Icon::Desktop,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "Read" => Icon::File,
        "Glob" | "Grep" => Icon::Find,
        "WebFetch" | "WebSearch" => Icon::Router,
        _ => Icon::Sliders,
    }
}

fn tool_label(r: &Request) -> String {
    match r.mcp() {
        Some((server, tool)) => claude::clean_line(&format!("{server} › {tool}"), 60),
        None => claude::clean_line(&r.tool, 40),
    }
}

impl Item {
    fn new(req: Request, reply: Sender<Value>, gone: Arc<AtomicBool>, fonts: &mut Fonts, now: f64, secs: f32) -> Item {
        let inner = CARD_W - 2.0 * PAD - 24.0;
        let (mut head, mut rows, mut code, mut qtext) = (String::new(), Vec::new(), false, Vec::new());
        let mut size = (CARD_W, 0.0);
        let risk = if req.kind == Kind::Permission { claude::assess(&req) } else { (Risk::Low, None) };
        let mut always = None;
        match req.kind {
            Kind::Permission => {
                let p = req.preview();
                head = p.head.clone();
                code = p.code;
                let (mut dropped, mut shortened) = (0, false);
                for (tag, line) in &p.lines {
                    let wrapped = wrap_rows(fonts, line, 12.5, Weight::Regular, inner - 14.0, PREVIEW_ROWS);
                    shortened |= wrapped.last().is_some_and(|l| l.ends_with('…'));
                    for r in wrapped {
                        if rows.len() < PREVIEW_ROWS {
                            rows.push((*tag, r));
                        } else {
                            dropped += 1;
                        }
                    }
                }
                // Whatever is not on view is said, so nobody approves what they did not see.
                let (kind, n) = match p.more {
                    Some((claude::More::Lines, n)) => (0, n + dropped),
                    Some((claude::More::Edits, n)) => (1, n),
                    Some((claude::More::Fields, n)) => (2, n),
                    None => (0, dropped),
                };
                if n > 0 {
                    let what = [t("líneas", "lines"), t("ediciones", "edits"), t("campos", "fields")][kind];
                    rows.push((Tag::Plain, format!("… +{n} {what}")));
                }
                let complete = p.complete() && dropped == 0 && !shortened;
                let pv = 12.0 + if head.is_empty() { 0.0 } else { 20.0 } + rows.len() as f32 * 17.0 + if rows.is_empty() && head.is_empty() { 14.0 } else { 6.0 };
                always = req.always().filter(|a| complete && !(a.broad && risk.0 == Risk::High));
                size.1 = 70.0 + pv + 10.0 + if always.is_some() { 18.0 } else { 0.0 } + 36.0 + 8.0 + 20.0 + 12.0;
            }
            Kind::Question => {
                for q in &req.questions {
                    let n = q.options.len().min(5);
                    qtext.push(wrap_rows(fonts, &claude::clean(&q.question, 400), 14.0, Weight::Bold, CARD_W - 2.0 * PAD, if n > 4 { 2 } else { 3 }));
                }
                size.1 = ask_height(&req.questions[0], qtext[0].len());
            }
            Kind::Stop => {
                size.0 = 420.0;
                for r in wrap_rows(fonts, &claude::clean(&req.message, 400), 13.0, Weight::Regular, size.0 - 2.0 * PAD, 3) {
                    rows.push((Tag::Plain, r));
                }
                size.1 = HEADER + 8.0 + rows.len() as f32 * 17.0 + 16.0;
            }
        }
        Item {
            risk,
            always,
            armed_at: now,
            marks: vec![false; req.questions.first().map_or(0, |q| q.options.len())],
            picks: Vec::new(),
            q: 0,
            answered: None,
            replied: false,
            shown_at: None,
            deadline: now + secs as f64,
            timeout: secs,
            head,
            rows,
            code,
            qtext,
            size,
            req,
            reply,
            gone,
        }
    }

    /// Settles the card and sends the answer. Safe to call twice: the second does nothing.
    fn answer(&mut self, a: Answer, verdict: Option<Verdict>, now: f64) {
        if self.replied {
            return;
        }
        self.replied = true;
        let _ = self.reply.send(json!(a));
        if let Some(v) = verdict {
            self.answered = Some((v, now));
        }
    }

    /// The question moves on (or, the last one, is sent).
    fn advance(&mut self, picks: Vec<usize>, now: f64) {
        self.picks.push(picks);
        self.q += 1;
        self.armed_at = now + ARM;
        if self.q >= self.req.questions.len() {
            let all = std::mem::take(&mut self.picks);
            self.answer(Answer::Picks { picks: all }, Some(Verdict::Sent), now);
            self.q = self.req.questions.len() - 1;
        } else {
            self.marks = vec![false; self.req.questions[self.q].options.len()];
            self.size.1 = ask_height(&self.req.questions[self.q], self.qtext[self.q].len());
        }
    }
}

/// Height of a question card: header, the question's rows, the options and the footer.
fn ask_height(q: &claude::Question, rows: usize) -> f32 {
    let n = q.options.len().min(5) as f32;
    let (rh, footer) = (if n > 4.0 { 40.0 } else { 44.0 }, if q.multi { 36.0 } else { 24.0 });
    70.0 + rows as f32 * 18.0 + 8.0 + n * rh + 6.0 + footer + 12.0
}

impl Island {
    /// A request from a Claude Code hook. The answer goes to `reply`; `gone` is set when the hook went away.
    pub fn claude(&mut self, req: Request, reply: Sender<Value>, gone: Arc<AtomicBool>) {
        let pass = |reply: &Sender<Value>| {
            let _ = reply.send(json!(Answer::Pass));
        };
        if !self.cfg.enabled || !self.cfg.modules.claude {
            return pass(&reply);
        }
        if req.kind == Kind::Stop {
            // Nothing to answer. The card only says it, and never over something that waits for the person or is in use.
            pass(&reply);
            if self.ask.pending() > 0 || self.phase == Phase::Open && self.want != View::Ask {
                return;
            }
            self.ask.items.retain(|i| i.kind() != Kind::Stop);
        } else if self.ask.pending() >= MAX_PENDING {
            return pass(&reply);
        }
        let secs = if req.kind == Kind::Stop { self.cfg.event_secs.max(5) as f32 } else { self.cfg.claude_secs as f32 };
        let item = Item::new(req, reply, gone, &mut self.fonts, self.clock, secs);
        if self.cfg.claude_sound && item.kind() != Kind::Stop && self.ask.pending() == 0 {
            self.cmds.push(Cmd::Beep);
        }
        self.ask.ghost = None;
        self.ask.items.push_back(item);
        self.dirty = true;
    }

    /// Everything waiting is handed back to the terminal (the module or the island was switched off).
    pub fn ask_clear(&mut self) {
        let now = self.clock;
        for mut i in std::mem::take(&mut self.ask.items) {
            i.answer(Answer::Pass, None, now);
        }
        self.ask.ghost = None;
    }

    /// Runs every frame, costs nothing with no request: expires, opens and closes the card.
    pub(super) fn ask_tick(&mut self) {
        if self.ask.items.is_empty() {
            if self.ask.kbd {
                self.ask.kbd = false;
                self.cmds.push(Cmd::Keyboard(false));
            }
            if self.phase == Phase::Closed {
                self.ask.ghost = None;
            } else if self.phase == Phase::Open && self.want == View::Ask {
                // The queue was emptied from outside (switched off): nothing to show.
                self.close();
            }
            return;
        }
        let now = self.clock;
        let near = self.pointer_near();
        let before = self.ask.items.len();
        let mut k = 0;
        while k < self.ask.items.len() {
            let i = &mut self.ask.items[k];
            // `gone` means the hook left before an answer. A card already answered plays its nod, and a Stop card
            // has nobody waiting at all: neither depends on it.
            let keep = if let Some((_, at)) = i.answered {
                now < at + HOLD
            } else if i.gone.load(Ordering::Relaxed) && !i.replied && i.kind() != Kind::Stop {
                false
            } else if i.kind() == Kind::Stop {
                // It stays while it is looked at.
                if near && i.shown_at.is_some() {
                    i.deadline = now + i.timeout as f64;
                }
                now < i.deadline
            } else if now >= i.deadline {
                i.answer(Answer::Pass, None, now);
                false
            } else {
                true
            };
            if keep {
                k += 1;
            } else {
                self.ask.ghost = self.ask.items.remove(k);
            }
        }
        if self.ask.items.len() != before {
            self.dirty = true;
        }
        let Some(head) = self.ask.items.front_mut() else {
            if self.phase == Phase::Open && self.want == View::Ask {
                self.close();
            }
            return;
        };
        if head.shown_at.is_none() {
            // Another card is in front: what was pressed or armed for the one before does not carry over.
            head.shown_at = Some(now);
            head.armed_at = now + ARM;
            self.pressed = None;
            if self.ask.kbd {
                self.ask.kbd = false;
                self.cmds.push(Cmd::Keyboard(false));
            }
        }
        let showing = self.phase == Phase::Open && self.want == View::Ask;
        // A call or a file offer on screen keeps its place; the request waits its turn.
        let blocked = self.phase == Phase::Open && self.want != View::Ask && self.want.rank() >= View::Ask.rank();
        if !showing && !blocked {
            // A request is shown even with "open by itself" off: the switch for it is the module.
            let keep = std::mem::replace(&mut self.cfg.auto_expand, true);
            self.open_event(View::Ask, None);
            self.cfg.auto_expand = keep;
        }
        // The mascot and the countdown move: a dozen frames a second while the card is up.
        let tick = (self.clock * 12.0).floor() as i64;
        if showing && tick != self.ask.last_tick {
            self.ask.last_tick = tick;
            self.dirty = true;
        }
    }

    /// A press on the card where nothing answers: the keys work from now on (the island takes the keyboard only
    /// after a click, so what is being typed in the terminal never answers by mistake).
    pub(super) fn ask_blank_click(&mut self) {
        let on = self.phase == Phase::Open && self.shown == View::Ask && self.ask.items.front().is_some_and(|i| !i.done() && i.kind() != Kind::Stop);
        if on && !self.ask.kbd {
            self.ask.kbd = true;
            self.cmds.push(Cmd::Keyboard(true));
            self.dirty = true;
        }
    }

    fn ask_head(&mut self) -> Option<&mut Item> {
        if self.phase != Phase::Open || self.shown != View::Ask {
            return None;
        }
        self.ask.items.front_mut().filter(|i| !i.done())
    }

    pub(super) fn ask_act(&mut self, a: Act) {
        let now = self.clock;
        let Some(i) = self.ask_head() else { return };
        if now < i.armed_at {
            return;
        }
        match a {
            Act::AskAllow => i.answer(Answer::Allow, Some(Verdict::Yes), now),
            Act::AskAlways if i.always.is_some() => i.answer(Answer::Always, Some(Verdict::Yes), now),
            Act::AskDeny => i.answer(Answer::Deny, Some(Verdict::No), now),
            Act::AskTerminal => {
                i.answer(Answer::Pass, None, now);
                // Gone at once: the terminal asks now.
                i.deadline = now;
            }
            Act::AskPick(n) => {
                let Some(q) = i.question() else { return };
                if n >= q.options.len() {
                    return;
                }
                if q.multi {
                    i.marks[n] = !i.marks[n];
                } else {
                    i.advance(vec![n], now);
                }
            }
            Act::AskSend => {
                let picks: Vec<usize> = i.marks.iter().enumerate().filter(|(_, m)| **m).map(|(k, _)| k).collect();
                if !picks.is_empty() {
                    i.advance(picks, now);
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    /// Typed text while the card holds the keyboard: a digit picks that option. True when the card used it.
    pub(super) fn ask_text(&mut self, s: &str) -> bool {
        if !self.ask.kbd {
            return false;
        }
        // One digit per event, and only an option that is on the card.
        let shown = self.ask_head().map_or(0, |i| i.shown_options());
        if let Some(n) = s.chars().next().and_then(|c| c.to_digit(10)).filter(|n| (1..=shown as u32).contains(n)) {
            self.ask_act(Act::AskPick(n as usize - 1));
        }
        true
    }

    /// Enter allows a routine request (or sends), Escape denies (a question: hands it to the terminal). True when the card used it.
    pub(super) fn ask_key(&mut self, k: Key) -> bool {
        if !self.ask.kbd {
            return false;
        }
        let Some((kind, calm)) = self.ask_head().map(|i| ((i.kind(), i.req.questions.get(i.q).is_some_and(|q| q.multi)), matches!(i.risk.0, Risk::Low | Risk::Medium))) else { return true };
        match (kind, k) {
            // Enter allows only what is routine: a risky or unknown request takes a click on its button.
            ((Kind::Permission, _), Key::Enter) if calm => self.ask_act(Act::AskAllow),
            ((Kind::Permission, _), Key::Escape) => self.ask_act(Act::AskDeny),
            ((Kind::Question, true), Key::Enter) => self.ask_act(Act::AskSend),
            ((Kind::Question, _), Key::Escape) => self.ask_act(Act::AskTerminal),
            _ => {}
        }
        true
    }
}

// ------------------------------------------------------------------------------------------------ the mascot

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mood {
    Calm,
    /// A question: it tilts its head and wonders.
    Ask,
    Alert,
    Yes,
    No,
}

/// Claude's creature with a face for the moment. `cx, cy`: its centre; `u`: one block in logical pixels; `t`: seconds
/// since it appeared; `since`: seconds since its mood changed; `gaze`: where it looks, each -1, 0 or 1 blocks.
fn buddy(d: &mut Draw, c: (f32, f32), u: f32, mood: Mood, t: f32, since: f32, gaze: (f32, f32), a: f32) {
    let k = d.cv.k;
    let snap = |v: f32| (v * k).round() / k;
    let u = snap(u).max(1.0 / k);
    let (x0, y0) = (snap(c.0 - 6.5 * u), snap(c.1 - 4.5 * u));
    let (sx, sy) = pop(t);
    let (fx, fy) = (x0 + 6.5 * u, y0 + 9.0 * u);
    let ease = (1.0 - since / 0.7).clamp(0.0, 1.0);
    let sway = if matches!(mood, Mood::Calm | Mood::Ask) { snap((t * 1.6).sin().round() * 0.5 * u) } else { 0.0 };
    let shake = match mood {
        Mood::No => snap((since * 30.0).sin() * 1.4 * u * ease),
        Mood::Alert => snap(((t * 26.0) as i32 & 1) as f32 * 0.5 * u - 0.25 * u),
        _ => 0.0,
    };
    let hop = if mood == Mood::Yes { snap((since * 21.0).sin().abs() * 1.5 * u * ease) } else { 0.0 };
    let breathe = if matches!(mood, Mood::Calm | Mood::Ask) && (t * 1.2) as i32 & 1 == 1 { 1.0 / k } else { 0.0 };
    let dx = sway + shake;
    let blink = t % 3.7 < 0.14;
    let lean = if mood == Mood::Ask { (t * 1.3).sin() * 0.5 + 0.5 } else { 0.0 };
    let ink = [28, 20, 18];
    let mut block = |c: f32, row: f32, w: f32, h: f32, col: Rgb| {
        let (bx, by) = (x0 + c * u + dx, y0 + row * u - hop - breathe);
        d.cv.squircle(R::new(fx + (bx - fx) * sx, fy + (by - fy) * sy, w * u * sx, h * u * sy), 0.0, color(col, a), None);
    };
    // Body in rows: with a curious mood the head leans a block one way and the feet the other.
    for row in 0..7 {
        let shift = ((3.0 - row as f32) / 3.0 * lean * 0.9).round();
        block(2.0 + shift, row as f32, 9.0, 1.0, CLAUDE);
    }
    let (arm_l, arm_r) = match mood {
        Mood::Yes => (1.0, 1.0),
        Mood::Alert => (0.5, 0.5),
        Mood::Ask => (4.0, 2.0),
        _ => (4.0, 4.0),
    };
    block(0.0, arm_l, 2.0, 2.0, CLAUDE);
    block(11.0, arm_r, 2.0, 2.0, CLAUDE);
    let (gx, gy) = (gaze.0.clamp(-1.0, 1.0).round(), gaze.1.clamp(-1.0, 1.0).round());
    for e in [3.0, 9.0] {
        let e = e + gx;
        match mood {
            Mood::Yes => block(e, 2.5, 1.0, 1.0, ink),
            _ if blink => block(e, 3.0, 1.0, 1.0, ink),
            Mood::Alert => block(e, 1.0, 1.0, 3.0, ink),
            Mood::No => block(e, 3.0, 1.0, 1.0, ink),
            _ => block(e, 2.0 + gy, 1.0, 2.0, ink),
        }
    }
    // Mouth: a smile, an open "o", a frown.
    match mood {
        Mood::Yes => {
            block(5.0, 5.0, 1.0, 1.0, ink);
            block(6.0, 6.0, 1.0, 1.0, ink);
            block(7.0, 5.0, 1.0, 1.0, ink);
        }
        Mood::Alert => block(6.0, 5.0, 1.0, 2.0, ink),
        Mood::Ask => block(6.0, 5.0, 1.0, 1.0, ink),
        Mood::No => {
            block(6.0, 5.0, 1.0, 1.0, ink);
            block(5.0, 6.0, 1.0, 1.0, ink);
            block(7.0, 6.0, 1.0, 1.0, ink);
        }
        Mood::Calm => {}
    }
    for (n, c) in [2.0, 4.0, 8.0, 10.0].into_iter().enumerate() {
        let _ = n;
        let (bx, by) = (x0 + c * u + dx, y0 + 7.0 * u - hop - breathe);
        d.cv.squircle(R::new(fx + (bx - fx) * sx, fy + (by - fy) * sy, u * sx, 2.0 * u * sy), 0.0, color(CLAUDE, a), None);
    }
    // The thought above its head: a "?" that bobs, or a "!" that trembles.
    let glyph: Option<(&[&str; 5], Rgb)> = match mood {
        Mood::Ask => Some((&["###", "..#", ".#.", "...", ".#."], [255, 214, 190])),
        Mood::Alert => Some((&[".#.", ".#.", ".#.", "...", ".#."], DANGER)),
        _ => None,
    };
    if let (Some((rows, col)), true) = (glyph, t > 0.25) {
        let bob = if mood == Mood::Ask { snap((t * 3.0).sin().abs() * u) } else { shake };
        let (gx0, gy0) = (x0 + 10.0 * u + if mood == Mood::Ask { 0.0 } else { bob }, y0 - 5.0 * u - if mood == Mood::Ask { bob } else { 0.0 });
        for (r, line) in rows.iter().enumerate() {
            for (cc, ch) in line.chars().enumerate() {
                if ch == '#' {
                    d.cv.squircle(R::new(gx0 + cc as f32 * u * 0.9, gy0 + r as f32 * u * 0.9, u * 0.9, u * 0.9), 0.0, color(col, a * smooth((t - 0.25) * 5.0)), None);
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ drawing

pub(super) fn draw(d: &mut Draw, q: &Queue, body: R, clock: f64) {
    let Some(it) = q.current() else { return };
    let age = it.shown_at.map_or(0.0, |s| (clock - s).max(0.0)) as f32;
    let pal_fg = d.pal.fg;
    let (title, sub) = header_text(it);
    let high = it.risk.0 == Risk::High && !it.done();
    if high {
        d.cv.squircle(R::new(body.x + 6.0, body.y + 8.0, body.w - 12.0, HEADER - 4.0), 18.0, color(DANGER, 0.11), None);
    }
    // The mascot, and where it looks: at the pointer.
    let mc = (body.x + PAD + 24.0, body.y + 38.0);
    let gaze = d.pointer.map_or((0.0, 0.0), |(px, py)| (((px - mc.0) / 70.0).clamp(-1.0, 1.0), ((py - mc.1) / 45.0).clamp(-1.0, 1.0)));
    match (it.kind(), it.answered) {
        (Kind::Stop, _) => {
            let r = R::new(mc.0 - 20.0, mc.1 - 16.0, 40.0, 32.0);
            claude_mascot(d, r, age, true, 0.0, 1.0);
        }
        (_, Some((v, at))) => buddy(d, mc, 3.0, if v == Verdict::No { Mood::No } else { Mood::Yes }, age, (clock - at).max(0.0) as f32, gaze, 1.0),
        (Kind::Question, _) => buddy(d, mc, 3.0, Mood::Ask, age, age, gaze, 1.0),
        _ => buddy(d, mc, 3.0, if high { Mood::Alert } else { Mood::Calm }, age, age, gaze, 1.0),
    }
    // Title line, and the count of those waiting.
    let more = q.pending();
    let mut right = body.right() - PAD;
    if more > 1 {
        let label = format!("{more} {}", t_pending());
        let w = d.fonts.measure(&label, 11.5, Weight::Medium) + 16.0;
        let r = R::new(right - w, body.y + 14.0, w, 20.0);
        d.cv.squircle(r, 10.0, color(d.pal.chip_hi, 1.0), None);
        d.text(&label, r.x + 8.0, r.y + 14.0, 11.5, Weight::Medium, 0.85);
        right = r.x - 8.0;
    }
    let tx = body.x + PAD + 58.0;
    icon(d.cv, header_icon(it), tx + 7.0, body.y + 25.0, 16.0, color(d.pal.accent, 1.0), None);
    d.text_in(&title, tx + 20.0, body.y + 30.0, right - tx - 20.0, 15.0, Weight::Bold, 1.0);
    // Subtitle, with the risk chip on the right.
    let mut sub_right = body.right() - PAD;
    if it.kind() == Kind::Permission {
        let (label, c) = match it.risk {
            (Risk::High, w) => (format!("{} · {}", t("Riesgo alto", "High risk"), w.map_or("", why_text)), DANGER),
            (Risk::Medium, Some(w)) => (format!("{} · {}", t("Revisa", "Check"), why_text(w)), AMBER),
            (Risk::Medium, None) => (t("Revisa", "Check").to_string(), AMBER),
            (Risk::Unknown, _) => (t("Revisa el comando", "Check the command").to_string(), pal_fg),
            (Risk::Low, _) => (t("Riesgo bajo", "Low risk").to_string(), SUCCESS),
        };
        let label = d.fonts.fit(&label, 11.5, Weight::Medium, 200.0);
        let w = d.fonts.measure(&label, 11.5, Weight::Medium) + 16.0;
        let r = R::new(body.right() - PAD - w, body.y + 41.0, w, 20.0);
        d.cv.squircle(r, 10.0, color(c, 0.18), None);
        d.cv.text(d.fonts, &label, r.x + 8.0, r.y + 14.0, 11.5, Weight::Medium, c, 1.0);
        sub_right = r.x - 8.0;
    }
    d.text_in(&sub, tx, body.y + 52.0, sub_right - tx, 12.5, Weight::Regular, 0.6);
    match it.kind() {
        Kind::Permission => draw_permission(d, it, body, pal_fg),
        Kind::Question => draw_question(d, it, body),
        Kind::Stop => {
            for (n, (_, line)) in it.rows.iter().enumerate() {
                d.text(line, body.x + PAD, body.y + HEADER + 20.0 + n as f32 * 17.0, 13.0, Weight::Regular, 0.85);
            }
        }
    }
    // The time left, a hairline along the bottom; the keys, once they work.
    if !it.done() && it.kind() != Kind::Stop {
        let left = ((it.deadline - clock) / it.timeout as f64).clamp(0.0, 1.0) as f32;
        let r = R::new(body.x + PAD, body.bottom() - 7.0, body.w - 2.0 * PAD, 2.0);
        d.cv.squircle(r, 1.0, color(d.pal.fg, 0.08), None);
        d.cv.squircle(R::new(r.x, r.y, r.w * left, r.h), 1.0, color(if high { DANGER } else { d.pal.accent }, 0.55), None);
    }
}

fn t_pending() -> &'static str {
    t("pendientes", "pending")
}

fn header_icon(it: &Item) -> Icon {
    match it.kind() {
        Kind::Permission => tool_icon(&it.req.tool),
        Kind::Question => Icon::Reply,
        Kind::Stop => Icon::Check,
    }
}

fn header_text(it: &Item) -> (String, String) {
    let session: String = claude::clean_line(&it.req.session.chars().take(6).collect::<String>(), 8);
    let project = claude::clean_line(&it.req.project(), 40);
    let sub = match (project.is_empty(), session.is_empty()) {
        (false, false) => format!("{project} · {} {session}", t("sesión", "session")),
        (false, true) => project,
        (true, false) => format!("{} {session}", t("sesión", "session")),
        (true, true) => String::new(),
    };
    let title = match it.kind() {
        Kind::Permission => format!("{} {}", t("Claude Code quiere usar", "Claude Code wants to use"), tool_label(&it.req)),
        Kind::Question => {
            let n = it.req.questions.len();
            let h = it.question().map(|q| claude::clean_line(&q.header, 24)).filter(|h| !h.is_empty());
            let base = t("Claude Code pregunta", "Claude Code asks").to_string();
            match (n > 1, h) {
                (true, Some(h)) => format!("{base} · {h} ({}/{n})", it.q + 1),
                (true, None) => format!("{base} ({}/{n})", it.q + 1),
                (false, Some(h)) => format!("{base} · {h}"),
                _ => base,
            }
        }
        Kind::Stop => t("Claude Code terminó", "Claude Code finished").to_string(),
    };
    (title, sub)
}

fn draw_permission(d: &mut Draw, it: &Item, body: R, fg: Rgb) {
    let x = body.x + PAD;
    let w = body.w - 2.0 * PAD;
    let pv = 12.0 + if it.head.is_empty() { 0.0 } else { 20.0 } + it.rows.len() as f32 * 17.0 + if it.rows.is_empty() && it.head.is_empty() { 14.0 } else { 6.0 };
    let box_r = R::new(x, body.y + 70.0, w, pv);
    d.cv.squircle(box_r, 12.0, color(d.pal.chip, 1.0), None);
    let mut y = box_r.y + 8.0;
    if !it.head.is_empty() {
        d.text_in(&it.head, x + 12.0, y + 13.0, w - 24.0, 13.0, Weight::Bold, 0.95);
        y += 20.0;
    }
    for (tag, line) in &it.rows {
        let (prefix, c, a) = match tag {
            Tag::Add => ("+ ", SUCCESS, 0.95),
            Tag::Del => ("- ", DANGER, 0.95),
            Tag::Plain => ("", fg, if it.code { 0.92 } else { 0.7 }),
        };
        let pw = d.fonts.measure(prefix, 12.5, Weight::Regular);
        d.cv.text(d.fonts, prefix, x + 12.0, y + 13.0, 12.5, Weight::Regular, c, a);
        d.cv.text(d.fonts, line, x + 12.0 + pw, y + 13.0, 12.5, Weight::Regular, if *tag == Tag::Plain { fg } else { c }, a);
        y += 17.0;
    }
    let mut y = box_r.bottom() + 10.0;
    if it.done() {
        let (v, _) = it.answered.unwrap_or((Verdict::Yes, 0.0));
        let (ic, label, c) = if v == Verdict::No { (Icon::Close, t("Denegado", "Denied"), DANGER) } else { (Icon::Check, t("Permitido", "Allowed"), SUCCESS) };
        icon(d.cv, ic, body.cx() - 40.0, y + 18.0, 18.0, color(c, 1.0), None);
        d.cv.text(d.fonts, label, body.cx() - 26.0, y + 23.0, 14.0, Weight::Bold, c, 1.0);
        return;
    }
    let always = it.always.clone();
    if let Some(a) = &always {
        let s = d.fonts.fit(&always_text(a), 11.5, Weight::Regular, w);
        d.text(&s, x, y + 11.0, 11.5, Weight::Regular, 0.55);
        y += 18.0;
    }
    // The risky ones put Deny forward; the rest, Allow.
    let high = it.risk.0 == Risk::High;
    // What it does not know has no highlighted button: neither answer is pushed.
    let neutral = it.risk.0 == Risk::Unknown;
    let (chip, acc, on) = (d.pal.chip, d.pal.accent, d.pal.on_accent);
    let n = if always.is_some() { 3.0 } else { 2.0 };
    let bw = (w - 8.0 * (n - 1.0)) / n;
    let mut bx = x;
    let (deny_bg, deny_fg) = if high { (DANGER, [255, 255, 255]) } else { (chip, fg) };
    d.pill(R::new(bx, y, bw, 36.0), t("Denegar", "Deny"), Act::AskDeny, deny_bg, deny_fg);
    bx += bw + 8.0;
    if always.is_some() {
        d.pill(R::new(bx, y, bw, 36.0), t("Permitir siempre", "Always allow"), Act::AskAlways, chip, fg);
        bx += bw + 8.0;
    }
    d.pill(R::new(bx, y, bw, 36.0), t("Permitir", "Allow"), Act::AskAllow, if high || neutral { chip } else { acc }, if high || neutral { fg } else { on });
    footer(d, body, y + 36.0 + 8.0);
}

/// The link to answer in the terminal, and the keys once they work.
fn footer(d: &mut Draw, body: R, y: f32) {
    let label = t("Responder en el terminal", "Answer in the terminal");
    let w = d.fonts.measure(label, 12.0, Weight::Medium);
    let r = R::new(body.x + PAD - 4.0, y, w + 8.0, 20.0);
    let a = if d.hot(r) { 0.95 } else { 0.55 };
    d.text(label, r.x + 4.0, y + 14.0, 12.0, Weight::Medium, a);
    d.add(r, Act::AskTerminal);
}

fn draw_question(d: &mut Draw, it: &Item, body: R) {
    let Some(q) = it.question() else { return };
    let x = body.x + PAD;
    let w = body.w - 2.0 * PAD;
    let mut y = body.y + 70.0;
    for line in it.qtext.get(it.q).into_iter().flatten() {
        d.text(line, x, y + 14.0, 14.0, Weight::Bold, 1.0);
        y += 18.0;
    }
    y += 8.0;
    let n = it.shown_options();
    let rh = if n > 4 { 40.0 } else { 44.0 };
    if it.done() {
        icon(d.cv, Icon::Check, body.cx() - 30.0, y + 30.0, 18.0, color(SUCCESS, 1.0), None);
        d.cv.text(d.fonts, t("Enviado", "Sent"), body.cx() - 16.0, y + 35.0, 14.0, Weight::Bold, SUCCESS, 1.0);
        return;
    }
    for (k, o) in q.options.iter().take(n).enumerate() {
        let r = R::new(x, y, w, rh - 4.0);
        let marked = it.marks.get(k).copied().unwrap_or(false);
        let fill = if marked { mix(d.pal.chip, d.pal.accent, 0.28) } else if d.is_down(r) { d.pal.chip_hi } else if d.hot(r) { mix(d.pal.chip, d.pal.fg, 0.10) } else { d.pal.chip };
        d.cv.squircle(r, 12.0, color(fill, 1.0), None);
        let c = (r.x + 20.0, r.cy());
        d.cv.circle(c.0, c.1, 10.0, color(d.pal.chip_hi, 1.0), None);
        let num = (k + 1).to_string();
        let nw = d.fonts.measure(&num, 12.0, Weight::Bold);
        d.text(&num, c.0 - nw / 2.0, c.1 + 4.2, 12.0, Weight::Bold, 0.9);
        let label = claude::clean_line(&o.label, 80);
        let desc = claude::clean_line(&o.description, 140);
        let tw = r.w - 40.0 - 38.0;
        if desc.is_empty() {
            d.text_in(&label, r.x + 40.0, r.cy() + 5.0, tw, 13.5, Weight::Bold, 1.0);
        } else {
            d.text_in(&label, r.x + 40.0, r.y + 16.0, tw, 13.5, Weight::Bold, 1.0);
            d.text_in(&desc, r.x + 40.0, r.y + 30.0, tw, 11.5, Weight::Regular, 0.6);
        }
        if q.multi {
            let b = R::new(r.right() - 30.0, r.cy() - 9.0, 18.0, 18.0);
            d.cv.squircle(b, 5.0, color(if marked { d.pal.accent } else { d.pal.chip_hi }, 1.0), None);
            if marked {
                icon(d.cv, Icon::Check, b.cx(), b.cy(), 12.0, color(d.pal.on_accent, 1.0), None);
            }
        }
        d.add(r, Act::AskPick(k));
        y += rh;
    }
    y += 2.0;
    if q.multi {
        let any = it.marks.iter().any(|m| *m);
        let (acc, on, chip, fg) = (d.pal.accent, d.pal.on_accent, d.pal.chip, d.pal.fg);
        let bw = 120.0;
        let r = R::new(x + w - bw, y, bw, 32.0);
        if any {
            d.pill(r, t("Enviar", "Send"), Act::AskSend, acc, on);
        } else {
            d.pill_dim(r, t("Enviar", "Send"), chip, fg);
        }
        footer(d, body, y + 6.0);
    } else {
        footer(d, body, y);
    }
}

impl Draw<'_> {
    /// A button that does not answer yet.
    fn pill_dim(&mut self, r: R, label: &str, bg: Rgb, fg: Rgb) {
        self.cv.squircle(r, r.h / 2.0, color(bg, 0.6), None);
        let w = self.fonts.measure(label, 13.0, Weight::Medium);
        self.cv.text(self.fonts, label, r.cx() - w / 2.0, r.cy() + 4.6, 13.0, Weight::Medium, fg, 0.4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    fn island() -> Island {
        let mut cfg = IslandConfig::default();
        cfg.animation = "off".into();
        Island::new(cfg)
    }

    fn run(i: &mut Island, secs: f32) {
        let mut t = 0.0;
        while t < secs {
            i.update(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
    }

    fn perm(cmd: &str) -> Request {
        Request::parse(&json!({"hook_event_name": "PermissionRequest", "session_id": "abcdef123", "cwd": "C:\\Users\\Ana\\proj", "tool_name": "Bash",
            "tool_input": {"command": cmd, "description": "Prueba"},
            "permission_suggestions": [{"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": cmd}], "behavior": "allow", "destination": "localSettings"}]}))
        .unwrap()
    }

    fn question(multi: bool) -> Request {
        Request::parse(&json!({"hook_event_name": "PreToolUse", "tool_name": "AskUserQuestion", "cwd": "/home/a/proj", "session_id": "s1",
            "tool_input": {"questions": [{"question": "¿Qué biblioteca usamos para la interfaz?", "header": "UI", "multiSelect": multi,
                "options": [{"label": "React", "description": "Componentes y hooks"}, {"label": "Vue", "description": "Progresivo"}, {"label": "Svelte", "description": ""}]}]}}))
        .unwrap()
    }

    fn send(i: &mut Island, req: Request) -> (Receiver<Value>, Arc<AtomicBool>) {
        let (tx, rx) = channel();
        let gone = Arc::new(AtomicBool::new(false));
        i.claude(req, tx, gone.clone());
        (rx, gone)
    }

    fn click(i: &mut Island, cv: &mut Canvas, act: Act) {
        i.render(cv);
        let r = i.hits.iter().find(|h| h.act == act).unwrap_or_else(|| panic!("no button {act:?}")).r;
        i.set_pointer(Some((r.cx(), r.cy())));
        i.render(cv);
        i.press();
        i.release();
    }

    fn answer(rx: &Receiver<Value>) -> Answer {
        serde_json::from_value(rx.try_recv().expect("an answer")).unwrap()
    }

    #[test]
    fn a_permission_opens_by_itself_and_the_buttons_answer_once() {
        let mut i = island();
        i.cfg.auto_expand = false;
        let (rx, _) = send(&mut i, perm("ls"));
        run(&mut i, 1.0);
        assert!(i.is_open() && i.want == View::Ask, "it opens even with open-by-itself off");
        let mut cv = i.new_canvas(1.0);
        click(&mut i, &mut cv, Act::AskAllow);
        assert_eq!(answer(&rx), Answer::Allow);
        assert!(rx.try_recv().is_err(), "one answer only");
        run(&mut i, 2.0);
        assert!(!i.is_open() && i.ask.is_empty(), "answered, the card goes");
    }

    #[test]
    fn always_deny_and_the_terminal_each_answer_their_own() {
        for (act, want) in [(Act::AskAlways, Answer::Always), (Act::AskDeny, Answer::Deny), (Act::AskTerminal, Answer::Pass)] {
            let mut i = island();
            let (rx, _) = send(&mut i, perm("ls"));
            run(&mut i, 1.0);
            let mut cv = i.new_canvas(1.0);
            click(&mut i, &mut cv, act.clone());
            assert_eq!(answer(&rx), want, "{act:?}");
            run(&mut i, 2.0);
            assert!(!i.is_open(), "{act:?}");
        }
        // Without a suggestion there is no "always" button.
        let mut i = island();
        let mut r = perm("ls");
        r.suggestion = None;
        let _ = send(&mut i, r);
        run(&mut i, 1.0);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        assert!(!i.hits.iter().any(|h| h.act == Act::AskAlways) && i.hits.iter().any(|h| h.act == Act::AskAllow));
    }

    #[test]
    fn requests_wait_in_order_and_a_second_one_takes_the_place_of_the_first() {
        let mut i = island();
        let (a, _) = send(&mut i, perm("ls"));
        let (b, _) = send(&mut i, perm("pwd"));
        run(&mut i, 1.0);
        assert_eq!(i.ask.pending(), 2);
        let mut cv = i.new_canvas(1.0);
        click(&mut i, &mut cv, Act::AskDeny);
        assert_eq!(answer(&a), Answer::Deny);
        assert!(b.try_recv().is_err(), "the second waits its turn");
        run(&mut i, 1.5);
        assert!(i.is_open() && i.ask.pending() == 1, "and then it shows without the island closing in between");
        click(&mut i, &mut cv, Act::AskAllow);
        assert_eq!(answer(&b), Answer::Allow);
    }

    #[test]
    fn a_request_gives_up_and_a_hook_that_went_away_takes_its_card_with_it() {
        let mut i = island();
        i.cfg.claude_secs = 10;
        let (rx, _) = send(&mut i, perm("ls"));
        run(&mut i, 9.0);
        assert!(i.is_open() && rx.try_recv().is_err());
        run(&mut i, 2.0);
        assert_eq!(answer(&rx), Answer::Pass, "the terminal asks instead");
        run(&mut i, 2.0);
        assert!(!i.is_open());
        let (rx, gone) = send(&mut i, perm("ls"));
        run(&mut i, 1.0);
        assert!(i.is_open());
        gone.store(true, Ordering::Relaxed);
        run(&mut i, 2.0);
        assert!(!i.is_open() && rx.try_recv().is_err(), "answered in the terminal: nothing is sent, the card leaves");
    }

    #[test]
    fn with_the_module_off_everything_goes_to_the_terminal_at_once() {
        let mut i = island();
        i.cfg.modules.claude = false;
        let (rx, _) = send(&mut i, perm("ls"));
        assert_eq!(answer(&rx), Answer::Pass);
        assert!(i.ask.is_empty());
        i.cfg.modules.claude = true;
        let (rx, _) = send(&mut i, perm("ls"));
        i.set_config({
            let mut c = i.cfg.clone();
            c.modules.claude = false;
            c
        });
        assert_eq!(answer(&rx), Answer::Pass, "switching it off hands back what waits");
    }

    #[test]
    fn a_question_picks_one_option_or_several_and_goes_through_all_its_questions() {
        let mut i = island();
        let (rx, _) = send(&mut i, question(false));
        run(&mut i, 1.0);
        let mut cv = i.new_canvas(1.0);
        click(&mut i, &mut cv, Act::AskPick(1));
        assert_eq!(answer(&rx), Answer::Picks { picks: vec![vec![1]] });
        run(&mut i, 2.0);
        let mut i = island();
        let (rx, _) = send(&mut i, question(true));
        run(&mut i, 1.0);
        i.render(&mut cv);
        assert!(!i.hits.iter().any(|h| h.act == Act::AskSend), "nothing to send before choosing");
        click(&mut i, &mut cv, Act::AskPick(0));
        click(&mut i, &mut cv, Act::AskPick(2));
        assert!(rx.try_recv().is_err());
        click(&mut i, &mut cv, Act::AskSend);
        assert_eq!(answer(&rx), Answer::Picks { picks: vec![vec![0, 2]] });
        // Two questions: the second card follows the first.
        let mut i = island();
        let two = Request::parse(&json!({"hook_event_name": "PreToolUse", "tool_name": "AskUserQuestion", "tool_input": {"questions": [
            {"question": "A?", "header": "a", "options": [{"label": "x"}, {"label": "y"}]}, {"question": "B?", "header": "b", "options": [{"label": "z"}, {"label": "w"}]}]}})).unwrap();
        let (rx, _) = send(&mut i, two);
        run(&mut i, 1.0);
        click(&mut i, &mut cv, Act::AskPick(0));
        assert!(rx.try_recv().is_err(), "one more question to go");
        click(&mut i, &mut cv, Act::AskPick(1));
        assert!(rx.try_recv().is_err(), "a click in the first instants of the next question is not for it");
        run(&mut i, 0.5);
        click(&mut i, &mut cv, Act::AskPick(1));
        assert_eq!(answer(&rx), Answer::Picks { picks: vec![vec![0], vec![1]] });
    }

    #[test]
    fn the_keys_work_only_after_a_click_on_the_card() {
        let mut i = island();
        let (rx, _) = send(&mut i, perm("ls"));
        run(&mut i, 1.0);
        assert!(!i.ask.kbd);
        i.text("1");
        i.key(Key::Enter);
        assert!(rx.try_recv().is_err(), "typing in the terminal must never answer");
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let body = i.pill();
        // A click on the card where nothing answers.
        i.set_pointer(Some((body.cx(), body.y + 10.0)));
        i.render(&mut cv);
        i.press();
        i.release();
        assert!(i.ask.kbd && i.take_cmds().contains(&Cmd::Keyboard(true)));
        i.key(Key::Enter);
        assert_eq!(answer(&rx), Answer::Allow);
        run(&mut i, 2.0);
        assert!(!i.ask.kbd && i.take_cmds().contains(&Cmd::Keyboard(false)), "the keyboard goes back to the terminal");
        // A question: a digit picks, Escape hands it to the terminal.
        let (rx, _) = send(&mut i, question(false));
        run(&mut i, 1.0);
        i.render(&mut cv);
        let body = i.pill();
        i.set_pointer(Some((body.cx(), body.y + 10.0)));
        i.render(&mut cv);
        i.press();
        i.release();
        i.text("3");
        assert_eq!(answer(&rx), Answer::Picks { picks: vec![vec![2]] });
    }

    #[test]
    fn a_stop_card_says_it_and_leaves_without_blocking_or_interrupting() {
        let stop = |m: &str| Request::parse(&json!({"hook_event_name": "Stop", "cwd": "/a/proj", "session_id": "s", "last_assistant_message": m})).unwrap();
        let mut i = island();
        let (rx, _) = send(&mut i, stop("Listo: hice los cambios."));
        assert_eq!(answer(&rx), Answer::Pass, "the hook never waits for it");
        run(&mut i, 1.0);
        assert!(i.is_open() && i.want == View::Ask);
        run(&mut i, 8.0);
        assert!(!i.is_open(), "it closes by itself");
        // Not over a page in use, not over a question.
        i.open(View::Page(Page::Home), Reason::Key);
        run(&mut i, 0.3);
        let _ = send(&mut i, stop("x"));
        run(&mut i, 0.5);
        assert!(i.ask.is_empty() && i.want == View::Page(Page::Home));
        let mut j = island();
        let (rx, _) = send(&mut j, perm("ls"));
        let _ = send(&mut j, stop("x"));
        assert_eq!(j.ask.pending(), 1);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_file_offer_keeps_its_place_and_the_request_follows_it() {
        let mut i = island();
        let n = i.model.feed(&pb_core::engine::Event::TransferOffer { id: "t1".into(), peer_id: "p".into(), peer_name: "Pixel".into(), name: "foto.jpg".into(), size: 3_000_000 });
        i.notices(n);
        run(&mut i, 1.0);
        let (rx, _) = send(&mut i, perm("ls"));
        run(&mut i, 1.0);
        assert_eq!(i.want, View::Offer, "an offer waiting for its answer is not covered");
        i.model.offers.clear();
        run(&mut i, 2.0);
        assert!(i.is_open() && i.want == View::Ask, "once it is answered the request shows");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn long_and_hostile_text_stays_inside_the_card() {
        let mut i = island();
        let evil = format!("echo {} \u{202e}\u{7}{}", "x".repeat(900), "\n".repeat(30) + &"y z ".repeat(100));
        let _ = send(&mut i, perm(&evil));
        run(&mut i, 1.0);
        let (w, h) = i.size_of(&View::Ask);
        assert!(w * 1.08 <= CANVAS_W && h * 1.08 + 10.0 + 20.0 <= CANVAS_H, "{w}x{h}");
        let it = i.ask.current().unwrap();
        assert!(it.rows.len() <= PREVIEW_ROWS + 1 && it.rows.iter().all(|(_, r)| !r.contains('\u{202e}') && !r.contains('\u{7}')));
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        // Even the largest question card fits.
        let many = Request::parse(&json!({"hook_event_name": "PreToolUse", "tool_name": "AskUserQuestion", "tool_input": {"questions": [
            {"question": "q ".repeat(300), "header": "h", "multiSelect": true, "options": (0..9).map(|k| json!({"label": format!("opción {k}"), "description": "d ".repeat(80)})).collect::<Vec<_>>()}]}})).unwrap();
        let mut j = island();
        let _ = send(&mut j, many);
        let (w, h) = j.size_of(&View::Ask);
        assert!(w * 1.08 <= CANVAS_W && h * 1.08 + 10.0 + 20.0 <= CANVAS_H, "{w}x{h}");
        run(&mut j, 1.0);
        j.render(&mut cv);
    }

    /// The island fed by the real connection of `pb_core::ipc`, as the daemon does it: what the hook sends arrives here
    /// with its reply channel and its `gone` flag.
    struct Wire {
        hooks: Receiver<(Value, Sender<Value>, Arc<AtomicBool>)>,
        dir: std::path::PathBuf,
    }

    fn wire(name: &str) -> Wire {
        use pb_core::ipc;
        let dir = std::env::temp_dir().join(format!("alero-ask-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, hooks) = channel();
        let tx = std::sync::Mutex::new(tx);
        let sink: ipc::ClaudeSink = Arc::new(move |hook, reply, gone| tx.lock().unwrap().send((hook, reply, gone)).is_ok());
        let none: ipc::Runner = Arc::new(|_| Err("no engine".into()));
        ipc::listen_with(&dir, none, Arc::new(ipc::Subscribers::default()), sink).unwrap();
        Wire { hooks, dir }
    }

    impl Wire {
        /// What the bridge does: connects, sends the hook and waits for the reply on another thread.
        fn hook(&self, hook: Value) -> std::thread::JoinHandle<Result<Value, String>> {
            let dir = self.dir.clone();
            std::thread::spawn(move || pb_core::ipc::Client::connect(&dir).unwrap().call(&pb_core::ipc::Cmd::Claude { hook }))
        }

        fn deliver(&self, i: &mut Island) -> Arc<AtomicBool> {
            let (hook, reply, gone) = self.hooks.recv_timeout(std::time::Duration::from_secs(5)).expect("the hook reached the daemon");
            i.claude(Request::parse(&hook).unwrap(), reply, gone.clone());
            gone
        }
    }

    #[test]
    fn a_stop_card_over_the_real_connection_stays_until_its_own_close() {
        let w = wire("stop");
        let mut i = island();
        let stop = w.hook(json!({"hook_event_name": "Stop", "cwd": "/a/proj", "session_id": "s", "last_assistant_message": "Listo."}));
        let gone = w.deliver(&mut i);
        assert_eq!(stop.join().unwrap().unwrap(), json!({"answer": "Pass"}), "the hook is answered at once and goes away");
        // The connection is closed by now; the card must not follow it.
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(!gone.load(Ordering::Relaxed), "an answered connection closing says nothing");
        run(&mut i, 3.0);
        assert!(i.is_open() && i.want == View::Ask && i.ask.current().is_some_and(|c| c.kind() == Kind::Stop), "still on screen");
        // Even if the flag were set, a Stop card has nobody to follow.
        gone.store(true, Ordering::Relaxed);
        run(&mut i, 1.0);
        assert!(i.is_open(), "{:?}", i.ask.current().map(|c| c.kind()));
        run(&mut i, 8.0);
        assert!(!i.is_open(), "and it closes when its own time is up");
        std::fs::remove_dir_all(&w.dir).ok();
    }

    #[test]
    fn an_answered_permission_over_the_real_connection_plays_its_nod_and_a_dead_hook_takes_its_card() {
        let w = wire("perm");
        let mut i = island();
        let req = |cmd: &str| json!({"hook_event_name": "PermissionRequest", "session_id": "s", "cwd": "C:\\Users\\Ana\\proj", "tool_name": "Bash", "tool_input": {"command": cmd}});
        let hook = w.hook(req("ls"));
        w.deliver(&mut i);
        run(&mut i, 1.0);
        let mut cv = i.new_canvas(1.0);
        click(&mut i, &mut cv, Act::AskAllow);
        assert_eq!(hook.join().unwrap().unwrap(), json!({"answer": "Allow"}));
        std::thread::sleep(std::time::Duration::from_millis(300));
        run(&mut i, 0.3);
        assert!(i.ask.current().is_some_and(|c| c.answered.is_some()) && i.is_open(), "the nod is seen though the connection is closed");
        run(&mut i, 2.0);
        assert!(!i.is_open());
        // A hook that dies while its card waits takes the card with it.
        let dead = {
            let dir = w.dir.clone();
            std::thread::spawn(move || {
                let info: Value = serde_json::from_slice(&std::fs::read(dir.join("ipc.json")).unwrap()).unwrap();
                let mut s = std::net::TcpStream::connect(("127.0.0.1", info["port"].as_u64().unwrap() as u16)).unwrap();
                use std::io::Write;
                writeln!(s, "{}", info["token"].as_str().unwrap()).unwrap();
                writeln!(s, "{}", serde_json::to_string(&pb_core::ipc::Cmd::Claude { hook: req("pwd") }).unwrap()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(300));
            })
        };
        let gone = w.deliver(&mut i);
        run(&mut i, 1.0);
        assert!(i.is_open());
        dead.join().unwrap();
        for _ in 0..50 {
            if gone.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(gone.load(Ordering::Relaxed));
        run(&mut i, 2.0);
        assert!(!i.is_open(), "the card of a hook that went away leaves");
        std::fs::remove_dir_all(&w.dir).ok();
    }

    #[test]
    fn the_keyboard_never_follows_a_card_to_the_next_one() {
        let mut i = island();
        let (a, _) = send(&mut i, perm("ls"));
        let (b, _) = send(&mut i, perm("pwd"));
        run(&mut i, 1.0);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let body = i.pill();
        i.set_pointer(Some((body.cx(), body.y + 10.0)));
        i.render(&mut cv);
        i.press();
        i.release();
        assert!(i.ask.kbd);
        let _ = i.take_cmds();
        // The first card goes (the terminal asks); the keyboard is let go with it and Enter allows nothing.
        click(&mut i, &mut cv, Act::AskTerminal);
        assert_eq!(answer(&a), Answer::Pass);
        run(&mut i, 0.05);
        assert!(!i.ask.kbd && i.take_cmds().contains(&Cmd::Keyboard(false)));
        i.key(Key::Enter);
        run(&mut i, 2.0);
        assert!(b.try_recv().is_err(), "nobody clicked the second card");
        // And its first instants take nothing, from a click either.
        let mut j = island();
        let (a, _) = send(&mut j, perm("ls"));
        let (b, _) = send(&mut j, perm("pwd"));
        run(&mut j, 1.0);
        click(&mut j, &mut cv, Act::AskDeny);
        assert_eq!(answer(&a), Answer::Deny);
        while j.ask.items.len() > 1 {
            run(&mut j, 0.05);
        }
        run(&mut j, 0.05);
        click(&mut j, &mut cv, Act::AskAllow);
        assert!(b.try_recv().is_err(), "a click in the first instants of a new card is not for it");
        run(&mut j, 0.5);
        click(&mut j, &mut cv, Act::AskAllow);
        assert_eq!(answer(&b), Answer::Allow);
    }

    #[test]
    fn a_press_does_not_land_on_the_card_that_came_after_it() {
        let mut i = island();
        i.cfg.claude_secs = 10;
        let (a, _) = send(&mut i, perm("ls"));
        run(&mut i, 4.0);
        let (b, _) = send(&mut i, perm("pwd"));
        run(&mut i, 5.8);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let r = i.hits.iter().find(|h| h.act == Act::AskAllow).unwrap().r;
        i.set_pointer(Some((r.cx(), r.cy())));
        i.render(&mut cv);
        i.press();
        // The first one gives up under the finger; the second takes its place; the finger comes up on its button.
        run(&mut i, 1.0);
        assert_eq!(answer(&a), Answer::Pass);
        i.render(&mut cv);
        i.release();
        assert!(b.try_recv().is_err(), "the press was for the card before");
    }

    #[test]
    fn digits_pick_only_what_is_on_the_card_and_one_per_event() {
        let mut i = island();
        let (rx, _) = send(&mut i, question(true));
        run(&mut i, 1.0);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let body = i.pill();
        i.set_pointer(Some((body.cx(), body.y + 10.0)));
        i.render(&mut cv);
        i.press();
        i.release();
        assert!(i.ask.kbd);
        i.text("9");
        i.text("4");
        i.text("0");
        assert!(i.ask.current().unwrap().marks.iter().all(|m| !m), "options that are not on the card are not picked");
        i.text("12");
        assert_eq!(i.ask.current().unwrap().marks, [true, false, false], "one digit per event: only the first of '12'");
        i.text("x3");
        assert_eq!(i.ask.current().unwrap().marks, [true, false, false]);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn enter_allows_only_the_routine_and_the_unknown_has_no_highlighted_button() {
        let keyed = |cmd: &str| {
            let mut i = island();
            let (rx, _) = send(&mut i, perm(cmd));
            run(&mut i, 1.0);
            let mut cv = i.new_canvas(1.0);
            i.render(&mut cv);
            let body = i.pill();
            i.set_pointer(Some((body.cx(), body.y + 10.0)));
            i.render(&mut cv);
            i.press();
            i.release();
            i.key(Key::Enter);
            rx.try_recv().ok()
        };
        assert_eq!(keyed("ls").map(|v| serde_json::from_value::<Answer>(v).unwrap()), Some(Answer::Allow));
        assert!(keyed("git push --force").is_none(), "risk: a click");
        assert!(keyed("./deploy.sh").is_none(), "unknown: a click");
        // Escape still denies whatever it is.
        let mut i = island();
        let (rx, _) = send(&mut i, perm("git push --force"));
        run(&mut i, 1.0);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        let body = i.pill();
        i.set_pointer(Some((body.cx(), body.y + 10.0)));
        i.render(&mut cv);
        i.press();
        i.release();
        i.key(Key::Escape);
        assert_eq!(answer(&rx), Answer::Deny);
    }

    #[test]
    fn a_truncated_request_says_so_and_does_not_offer_always() {
        let with_rule = |tool: &str, input: Value| {
            Request::parse(&json!({"hook_event_name": "PermissionRequest", "session_id": "s", "cwd": "/a/proj", "tool_name": tool, "tool_input": input,
                "permission_suggestions": [{"type": "addRules", "rules": [{"toolName": tool, "ruleContent": "x"}], "behavior": "allow", "destination": "localSettings"}]})).unwrap()
        };
        let mut i = island();
        let long: String = (0..30).map(|n| format!("echo {n}\n")).collect();
        let _ = send(&mut i, with_rule("Bash", json!({"command": long})));
        let it = i.ask.current().unwrap();
        assert!(it.rows.last().is_some_and(|r| r.1.starts_with("… +")), "{:?}", it.rows.last());
        assert!(it.always.is_none(), "not everything is on view");
        let mut j = island();
        let _ = send(&mut j, with_rule("MultiEdit", json!({"file_path": "a.rs", "edits": [{"old_string": "a", "new_string": "b"}, {"old_string": "c", "new_string": "d"}]})));
        let it = j.ask.current().unwrap();
        assert!(it.rows.last().is_some_and(|r| r.1.contains("+1") && r.1.contains(t("ediciones", "edits"))), "{:?}", it.rows);
        let mut k = island();
        let _ = send(&mut k, with_rule("Bash", json!({"command": "ls -la"})));
        assert!(k.ask.current().unwrap().always.is_some(), "a whole, short request keeps its button");
        // A rule for a whole tool, on a risky request: not offered; on a small one it says so.
        let bare = |cmd: &str| Request::parse(&json!({"hook_event_name": "PermissionRequest", "session_id": "s", "cwd": "/a/proj", "tool_name": "Bash", "tool_input": {"command": cmd},
            "permission_suggestions": [{"type": "addRules", "rules": [{"toolName": "Bash"}], "behavior": "allow", "destination": "session"}]})).unwrap();
        let mut m = island();
        let _ = send(&mut m, bare("sudo rm -rf /x"));
        assert!(m.ask.current().unwrap().always.is_none());
        let mut n = island();
        let _ = send(&mut n, bare("ls"));
        let a = n.ask.current().unwrap().always.clone().unwrap();
        assert!(always_text(&a).contains(t("TODO", "ALL")), "{}", always_text(&a));
    }

    #[test]
    fn a_command_it_does_not_know_is_neither_green_nor_highlighted() {
        let mut i = island();
        let _ = send(&mut i, perm("./deploy.sh"));
        run(&mut i, 1.0);
        assert_eq!(i.ask.current().unwrap().risk.0, Risk::Unknown);
        let mut cv = i.new_canvas(1.0);
        i.render(&mut cv);
        assert!(i.hits.iter().any(|h| h.act == Act::AskAllow) && i.hits.iter().any(|h| h.act == Act::AskDeny));
    }

    /// Cards for looking at: `ISLAND_PNG_DIR=<dir> cargo test -p pb-daemon -- --ignored claude_frames`.
    #[test]
    #[ignore]
    fn claude_frames() {
        let dir = std::path::PathBuf::from(std::env::var("ISLAND_PNG_DIR").expect("ISLAND_PNG_DIR"));
        std::fs::create_dir_all(&dir).unwrap();
        let edit = Request::parse(&json!({"hook_event_name": "PermissionRequest", "cwd": "C:\\Users\\Ana\\proj", "session_id": "abc123", "tool_name": "Edit",
            "tool_input": {"file_path": "C:\\Users\\Ana\\proj\\src\\main.rs", "old_string": "let a = 1;\nlet b = 2;", "new_string": "let a = 10;"}})).unwrap();
        let stop = Request::parse(&json!({"hook_event_name": "Stop", "cwd": "/home/a/alero", "session_id": "s", "last_assistant_message": "Listo: agregué el puente y las pruebas pasan. Falta probarlo con la isla abierta."})).unwrap();
        let cases: Vec<(&str, Request, Option<Act>, Option<(f32, f32)>)> = vec![
            ("calm", perm("cargo test -p pb-core"), None, None),
            ("alarm", perm("rm -rf ~/proyectos && git push --force origin main"), None, None),
            ("edit", edit, None, None),
            ("ask", question(false), None, None),
            ("multi", question(true), Some(Act::AskPick(1)), None),
            ("stop", stop, None, None),
            ("yes", perm("ls"), Some(Act::AskAllow), None),
            ("no", perm("ls"), Some(Act::AskDeny), None),
            ("look", question(false), None, Some((380.0, 300.0))),
        ];
        for (name, req, act, at) in cases {
            let mut i = island();
            let _keep = send(&mut i, req);
            run(&mut i, 1.4);
            let mut cv = i.new_canvas(2.0);
            if let Some(a) = act {
                click(&mut i, &mut cv, a);
                run(&mut i, 0.25);
            }
            if let Some(p) = at {
                i.set_pointer(Some(p));
            }
            i.render(&mut cv);
            let (w, h) = i.size_of(&View::Ask);
            save(&cv, &dir.join(format!("claude-{name}.png")), w + 40.0, h + 24.0);
        }
    }

    fn save(cv: &Canvas, path: &std::path::Path, w: f32, h: f32) {
        let z = 1usize;
        let (x0, w, h) = (((CANVAS_W / 2.0 - w / 2.0) * cv.k) as usize, (w * cv.k) as usize, (h * cv.k) as usize);
        let mut out = vec![0u8; w * z * h * z * 3];
        for y in 0..h {
            for x in 0..w {
                let o = (y * cv.width_px() as usize + x0 + x) * 4;
                let p = &cv.pm.data()[o..o + 4];
                for c in 0..3 {
                    out[(y * w + x) * 3 + c] = (p[c] as u32 + 90 * (255 - p[3] as u32) / 255) as u8;
                }
            }
        }
        let mut enc = png::Encoder::new(std::fs::File::create(path).unwrap(), w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&out).unwrap();
    }
}

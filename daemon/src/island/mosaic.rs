//! The mosaic of a group of files, as the app shows it: a square tile per file (its preview, or the icon of its
//! type), dark where bytes are still to come and filling from the bottom as they arrive, with a tick or a cross when
//! the file is over. Tiles fly out of the device drawing one after another; when every file is done a wave runs
//! through them. The closed island shows the first three, small, stacked.
//!
//! No I/O and no clock of its own: the island feeds it the batch ([`Mosaic::sync`]) and the passing of time
//! ([`Mosaic::update`], false = nothing moves) and asks it to draw. Previews are asked for and handed back here too.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use tiny_skia::{Path, PathBuilder, PathSegment};

use super::gfx::{color, icon, mix, squircle, squircle_n, Canvas, Fonts, Icon, Image, Rgb, Weight, R};
use super::ui::back_out;
use crate::batch::{Batch, Fin};

/// Tiles per row, and tiles in all (the last one is "+N" when there are more files than that).
pub const COLS: usize = 5;
pub const SLOTS: usize = 10;
pub const SIDE: f32 = 44.0;
pub const GAP: f32 = 6.0;
/// Previews kept at most (96 px on the long side each).
const MAX_THUMBS: usize = 24;
const THUMB_PX: u32 = 96;
/// Seconds between one tile leaving the drawing and the next; how long a flight lasts.
const STEP: f32 = 0.045;
const FLY: f32 = 0.52;
/// The wave at the end: first hop after the last file, between two tiles, one hop, its height.
const WAVE_FROM: f32 = 0.12;
const WAVE_STEP: f32 = 0.04;
const HOP: f32 = 0.42;
const HOP_PX: f32 = 9.0;
const RED: Rgb = [255, 69, 58];
/// Tiles beyond this many seen at once do not fly (as in the app: they are out of sight anyway).
const FLYING: u32 = 16;
const STILL: u32 = u32::MAX;

/// What the drawing needs besides the batch.
pub struct Look {
    pub fg: Rgb,
    pub bg: Rgb,
    pub chip: Rgb,
    pub accent: Rgb,
    pub on: Rgb,
}

#[derive(Clone)]
struct Tile {
    born: f32,
    /// Place in the order tiles were first seen together (the flight's stagger); STILL: it does not fly.
    rank: u32,
    fill: f32,
    goal: f32,
    /// Once over: (well, seconds since).
    end: Option<(bool, f32)>,
}

#[derive(Default)]
pub struct Mosaic {
    key: String,
    tiles: Vec<Tile>,
    n: usize,
    clock: f32,
    /// When the card showing the tiles became visible (the flights start from there).
    card_t0: Option<f32>,
    /// When the batch closed (the wave starts from there).
    over_t0: Option<f32>,
    reduced: bool,
    /// Fraction of the whole batch, eased.
    total: f32,
    total_goal: f32,
    /// 0: one row of tiles, centred; 1: two rows (eased, so the rows do not jump when the second one starts).
    spread: f32,
    spread_goal: f32,
    thumbs: HashMap<String, Image>,
    asked: HashSet<String>,
    inflight: bool,
}

impl Mosaic {
    pub fn set_reduced(&mut self, on: bool) {
        self.reduced = on;
    }

    /// Forgets the batch and every preview (the group was forgotten, or another one took its place).
    pub fn reset(&mut self, key: &str) {
        let reduced = self.reduced;
        *self = Self { key: key.to_string(), reduced, ..Self::default() };
    }

    pub fn reduced(&self) -> bool {
        self.reduced
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// Follows the batch: new tiles, how far each file is, which ended. Cheap: at most `SLOTS` items are looked at.
    pub fn sync(&mut self, b: &Batch) {
        if b.key() != self.key {
            self.reset(b.key());
        }
        self.n = b.n();
        let mut fresh = 0;
        for (i, it) in b.items.iter().enumerate().take(SLOTS) {
            if i >= self.tiles.len() {
                self.tiles.push(Tile { born: self.clock, rank: if fresh < FLYING { fresh } else { STILL }, fill: 0.0, goal: 0.0, end: None });
                fresh += 1;
            }
            let t = &mut self.tiles[i];
            match &it.fin {
                Fin::Running => {
                    t.end = None;
                    t.goal = if it.total == 0 { 0.0 } else { (it.done as f64 / it.total as f64).clamp(0.0, 1.0) as f32 };
                }
                f => {
                    t.goal = 1.0;
                    if t.end.is_none() {
                        t.end = Some((*f == Fin::Done, 0.0));
                    }
                }
            }
        }
        self.total_goal = b.fraction();
        self.spread_goal = if b.n() > COLS { 1.0 } else { 0.0 };
        if b.closed && self.over_t0.is_none() {
            self.over_t0 = Some(self.clock);
        }
    }

    fn start(&self, t: &Tile) -> f32 {
        t.born.max(self.card_t0.unwrap_or(t.born)) + t.rank as f32 * STEP
    }

    fn flying(&self, t: &Tile) -> bool {
        !self.reduced && t.rank != STILL && self.clock < self.start(t) + FLY + 0.02
    }

    /// Advances by `dt`; `card`: the card with the tiles is on screen. False when nothing moves any more.
    pub fn update(&mut self, dt: f32, card: bool) -> bool {
        self.clock += dt;
        if card {
            // A card that opens on a group already over: the tiles arrive, then the wave.
            if self.card_t0.is_none() && self.over_t0.is_some() && !self.reduced {
                self.over_t0 = Some(self.clock + 0.10 + STEP * self.tiles.len().min(FLYING as usize) as f32 + FLY * 0.7);
            }
            self.card_t0.get_or_insert(self.clock + 0.10);
        } else {
            self.card_t0 = None;
        }
        let ease = 1.0 - (-dt * 7.0).exp();
        let mut busy = false;
        for i in 0..self.tiles.len() {
            let t = &mut self.tiles[i];
            if self.reduced {
                t.fill = t.goal;
            } else {
                t.fill += (t.goal - t.fill) * ease;
                if (t.goal - t.fill).abs() < 0.004 {
                    t.fill = t.goal;
                }
            }
            busy |= t.fill != t.goal;
            if let Some((_, age)) = &mut t.end {
                *age += dt;
                busy |= !self.reduced && *age < 0.45;
            }
            busy |= self.flying(&self.tiles[i]);
        }
        for (v, goal) in [(&mut self.total, self.total_goal), (&mut self.spread, self.spread_goal)] {
            *v = if self.reduced { goal } else { *v + (goal - *v) * ease };
            if (goal - *v).abs() < 0.004 {
                *v = goal;
            }
            busy |= *v != goal;
        }
        if let Some(t0) = self.over_t0 {
            busy |= !self.reduced && self.clock < t0 + WAVE_FROM + WAVE_STEP * self.tiles.len() as f32 + HOP + 0.05;
        }
        busy
    }

    /// The whole batch's fill, 0..1 (what the device drawing shows).
    pub fn total(&self) -> f32 {
        self.total
    }

    /// Seconds since the batch closed.
    pub fn over_age(&self) -> Option<f32> {
        self.over_t0.map(|t| self.clock - t)
    }

    /// 0..~1.1: the tick on the device (and in the closed island's ring) popping in once everything is over.
    pub fn done_pop(&self) -> f32 {
        match self.over_age() {
            None => 0.0,
            Some(_) if self.reduced => 1.0,
            Some(a) if a < 0.1 => 0.0,
            Some(a) => back_out((a - 0.1) / 0.4),
        }
    }

    /// The device's little hop (a scale factor, 1 at rest) as the wave starts.
    pub fn device_scale(&self) -> f32 {
        match self.over_age() {
            Some(a) if !self.reduced && a > 0.0 => 1.0 + 0.08 * (a.min(0.5) * std::f32::consts::PI / 0.5).sin() * (-a * 3.0).exp(),
            _ => 1.0,
        }
    }

    // ----------------------------------------------------------------------------------------------- previews

    /// The next preview to ask for: (id, where the file is saved when it was received; None: ask the engine, it is a
    /// send). One at a time, only for the tiles on screen, never more than `MAX_THUMBS` kept.
    pub fn want_thumb(&mut self, b: &Batch) -> Option<(String, Option<PathBuf>)> {
        if self.inflight || self.thumbs.len() >= MAX_THUMBS || b.key() != self.key {
            return None;
        }
        for it in b.items.iter().take(SLOTS) {
            if self.asked.contains(&it.id) {
                continue;
            }
            match (b.incoming, &it.fin, &it.path) {
                (false, Fin::Running | Fin::Done, _) | (true, Fin::Done, Some(_)) => {}
                _ => continue,
            }
            self.asked.insert(it.id.clone());
            self.inflight = true;
            return Some((it.id.clone(), if b.incoming { it.path.clone() } else { None }));
        }
        None
    }

    /// The answer to [`Mosaic::want_thumb`].
    pub fn put_thumb(&mut self, id: &str, img: Option<Image>) {
        self.inflight = false;
        if let Some(img) = img {
            if self.asked.contains(id) && self.thumbs.len() < MAX_THUMBS {
                self.thumbs.insert(id.to_string(), img.shrunk(THUMB_PX));
            }
        }
    }

    pub fn thumbs(&self) -> usize {
        self.thumbs.len()
    }

    // ----------------------------------------------------------------------------------------------- drawing

    /// Where tile `i` rests, with the grid's top-left corner at `at`.
    fn slot(&self, at: (f32, f32), i: usize) -> R {
        let off = (SIDE + GAP) / 2.0 * (1.0 - self.spread);
        R::new(at.0 + (i % COLS) as f32 * (SIDE + GAP), at.1 + off + (i / COLS) as f32 * (SIDE + GAP), SIDE, SIDE)
    }

    /// The tiles, the grid's top-left corner at `at`; the flights start from `from` (the device's centre).
    pub fn draw(&self, cv: &mut Canvas, fonts: &mut Fonts, b: &Batch, at: (f32, f32), from: (f32, f32), look: &Look) {
        if self.card_t0.is_none() || b.key() != self.key {
            return;
        }
        for (i, (it, t)) in b.items.iter().zip(&self.tiles).enumerate().take(SLOTS) {
            let r = self.slot(at, i);
            let u = if self.reduced || t.rank == STILL { 1.0 } else { ((self.clock - self.start(t)) / FLY).clamp(0.0, 1.0) };
            let a = (u * (2.0 - u)).clamp(0.0, 1.0);
            if a < 0.02 {
                continue;
            }
            // Flies from the device and grows with a little overshoot; during the wave it hops.
            let fly = (1.0 - u).powi(3);
            let hop = match self.over_t0 {
                Some(t0) if !self.reduced => {
                    let h = (self.clock - t0 - WAVE_FROM - WAVE_STEP * i as f32) / HOP;
                    if (0.0..1.0).contains(&h) { HOP_PX * (h * std::f32::consts::PI).sin() } else { 0.0 }
                }
                _ => 0.0,
            };
            let s = SIDE * (0.35 + 0.65 * back_out(u));
            let c = (r.cx() + (from.0 - r.cx()) * fly, r.cy() + (from.1 - r.cy()) * fly - hop);
            let q = R::new(c.0 - s / 2.0, c.1 - s / 2.0, s, s);
            if b.n() > SLOTS && i == SLOTS - 1 {
                cv.squircle(q, s * 0.24, color(look.chip, a), None);
                cv.text_centered(fonts, &format!("+{}", b.n() - (SLOTS - 1)), q.cx(), q.cy() + 4.8, 14.0, Weight::Bold, look.fg, a);
            } else {
                self.tile(cv, q, it.name.as_str(), self.thumbs.get(&it.id), t, look, a);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn tile(&self, cv: &mut Canvas, q: R, name: &str, thumb: Option<&Image>, t: &Tile, look: &Look, a: f32) {
        let rad = q.w * 0.24;
        match thumb {
            Some(img) => cv.image(img, q, rad, a, None),
            None => {
                cv.squircle(q, rad, color(mix(look.bg, look.fg, 0.16), a), None);
                icon(cv, kind_icon(name), q.cx(), q.cy(), q.w * 0.46, color(look.fg, 0.78 * a), None);
            }
        }
        // What is still to come is in the dark; it shrinks upwards as the file fills in.
        let shade = 1.0 - t.fill;
        if shade > 0.005 {
            if let Some(p) = squircle(q, rad, squircle_n(rad, q.h)).and_then(|p| above(&p, q.y + q.h * shade)) {
                cv.fill_path(&p, color([0, 0, 0], 0.62 * a), None);
            }
        }
        if let Some((ok, age)) = t.end {
            if !ok {
                cv.squircle(q, rad, color(RED, 0.35 * a), None);
            }
            // The mark pops in the bottom right corner.
            let pop = if self.reduced { 1.0 } else { back_out(age / 0.38) };
            let r = q.w * 0.2 * pop;
            let (x, y) = (q.right() - q.w * 0.2 - 3.0, q.bottom() - q.w * 0.2 - 3.0);
            if r > 0.5 {
                cv.circle(x, y, r + 1.4, color(look.bg, a), None);
                cv.circle(x, y, r, color(if ok { look.accent } else { RED }, a), None);
                icon(cv, if ok { Icon::Check } else { Icon::Close }, x, y, r * 1.35, color(if ok { look.on } else { [255, 255, 255] }, a), None);
            }
        }
    }

    /// The closed island's stack: up to three small tiles overlapping from `x` (left edge), centred on `cy`. Each pops
    /// in with a small bounce when its file starts.
    pub fn draw_stack(&self, cv: &mut Canvas, b: &Batch, x: f32, cy: f32, look: &Look, a: f32) {
        const S: f32 = 22.0;
        if b.key() != self.key {
            return;
        }
        for (i, (it, t)) in b.items.iter().zip(&self.tiles).enumerate().take(3) {
            let u = if self.reduced { 1.0 } else { ((self.clock - t.born - t.rank.min(2) as f32 * STEP) / 0.36).clamp(0.0, 1.0) };
            let s = S * back_out(u);
            if s < 1.0 {
                continue;
            }
            let q = R::new(x + i as f32 * 12.0 + (S - s) / 2.0, cy - s / 2.0, s, s);
            cv.squircle(q.inflate(1.6), s * 0.3 + 1.6, color(look.bg, a * u.min(1.0)), None);
            self.mini(cv, q, it.name.as_str(), self.thumbs.get(&it.id), look, a * (u * 3.0).min(1.0));
        }
    }

    fn mini(&self, cv: &mut Canvas, q: R, name: &str, thumb: Option<&Image>, look: &Look, a: f32) {
        match thumb {
            Some(img) => cv.image(img, q, q.w * 0.28, a, None),
            None => {
                cv.squircle(q, q.w * 0.28, color(mix(look.bg, look.fg, 0.22), a), None);
                icon(cv, kind_icon(name), q.cx(), q.cy(), q.w * 0.6, color(look.fg, 0.85 * a), None);
            }
        }
    }
}

/// The icon of a file's type, from its extension.
fn kind_icon(name: &str) -> Icon {
    match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("jpg" | "jpeg" | "png" | "webp" | "heic" | "heif" | "gif" | "bmp" | "avif") => Icon::Camera,
        Some("mp3" | "m4a" | "flac" | "wav" | "ogg" | "opus" | "aac") => Icon::Music,
        Some("mp4" | "mkv" | "mov" | "avi" | "webm" | "3gp" | "m4v") => Icon::Play,
        _ => Icon::File,
    }
}

/// The part of the convex `shape` that lies above the line `y = cut` (y grows downwards), as a path: the dark zone of
/// a tile, with the tile's own rounded corners and no mask of the whole canvas to make.
fn above(shape: &Path, cut: f32) -> Option<Path> {
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(48);
    for seg in shape.segments() {
        match seg {
            PathSegment::MoveTo(p) | PathSegment::LineTo(p) => pts.push((p.x, p.y)),
            PathSegment::QuadTo(c, p) => {
                let a = *pts.last()?;
                for k in 1..=4 {
                    let (t, u) = (k as f32 / 4.0, 1.0 - k as f32 / 4.0);
                    pts.push((u * u * a.0 + 2.0 * u * t * c.x + t * t * p.x, u * u * a.1 + 2.0 * u * t * c.y + t * t * p.y));
                }
            }
            PathSegment::CubicTo(c1, c2, p) => {
                let a = *pts.last()?;
                for k in 1..=6 {
                    let (t, u) = (k as f32 / 6.0, 1.0 - k as f32 / 6.0);
                    let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    pts.push((w0 * a.0 + w1 * c1.x + w2 * c2.x + w3 * p.x, w0 * a.1 + w1 * c1.y + w2 * c2.y + w3 * p.y));
                }
            }
            PathSegment::Close => {}
        }
    }
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(pts.len() + 2);
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        let (ina, inb) = (a.1 <= cut, b.1 <= cut);
        if ina {
            out.push(a);
        }
        if ina != inb {
            out.push((a.0 + (b.0 - a.0) * (cut - a.1) / (b.1 - a.1), cut));
        }
    }
    let (first, rest) = out.split_first()?;
    if rest.len() < 2 {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(first.0, first.1);
    for p in rest {
        pb.line_to(p.0, p.1);
    }
    pb.close();
    pb.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::Batches;

    fn batch(n: usize, incoming: bool) -> Batches {
        let mut b = Batches::default();
        for i in 0..n {
            b.start(0.0, &format!("f{i}"), "p", "Pixel", incoming, &format!("f{i}.png"), 100);
        }
        b
    }

    fn step(m: &mut Mosaic, secs: f32, card: bool) -> bool {
        let mut busy = false;
        for _ in 0..(secs * 120.0) as usize {
            busy = m.update(1.0 / 120.0, card);
        }
        busy
    }

    #[test]
    fn tiles_leave_the_drawing_one_after_another_and_then_it_rests() {
        let bs = batch(6, false);
        let mut m = Mosaic::default();
        m.sync(bs.find("f0").unwrap());
        assert!(step(&mut m, 0.2, true), "flying");
        let starts: Vec<f32> = m.tiles.iter().map(|t| m.start(t)).collect();
        assert!(starts.windows(2).all(|w| (w[1] - w[0] - STEP).abs() < 1e-4), "45 ms apart: {starts:?}");
        assert!(!step(&mut m, 1.5, true), "all landed: no more frames");
        let mut r = Mosaic::default();
        r.set_reduced(true);
        r.sync(bs.find("f0").unwrap());
        assert!(!step(&mut r, 0.05, true), "reduced motion: no flights at all");
    }

    #[test]
    fn a_tile_fills_with_its_bytes_marks_its_end_and_a_failure_is_red() {
        let mut bs = batch(3, false);
        bs.progress("f0", 50, 100, 1);
        bs.finish(1.0, "f1", true, "");
        bs.finish(1.0, "f2", false, "no");
        let mut m = Mosaic::default();
        m.sync(bs.find("f0").unwrap());
        step(&mut m, 1.0, true);
        assert!((m.tiles[0].fill - 0.5).abs() < 0.01);
        assert_eq!((m.tiles[1].fill, m.tiles[2].fill), (1.0, 1.0));
        assert_eq!((m.tiles[1].end.map(|e| e.0), m.tiles[2].end.map(|e| e.0), m.tiles[0].end), (Some(true), Some(false), None));
    }

    #[test]
    fn the_wave_and_the_tick_come_only_when_the_batch_closes() {
        let mut bs = batch(3, false);
        let mut m = Mosaic::default();
        m.sync(bs.find("f0").unwrap());
        step(&mut m, 1.0, true);
        for id in ["f0", "f1"] {
            bs.finish(1.0, id, true, "");
        }
        m.sync(bs.find("f0").unwrap());
        assert!(m.over_age().is_none() && m.done_pop() == 0.0, "one is still going");
        bs.finish(1.2, "f2", true, "");
        bs.poll(2.0);
        m.sync(bs.find("f0").unwrap());
        assert!(m.over_age().is_some());
        assert!(step(&mut m, 0.3, true), "the wave runs");
        step(&mut m, 2.0, true);
        assert!(m.done_pop() > 0.9);
        assert!(!step(&mut m, 0.1, true), "and rests");
    }

    #[test]
    fn many_files_keep_ten_tiles_and_ask_for_few_previews_one_at_a_time() {
        let bs = batch(100, false);
        let b = bs.find("f0").unwrap();
        let mut m = Mosaic::default();
        m.sync(b);
        assert_eq!(m.tiles.len(), SLOTS);
        let mut asked = Vec::new();
        while let Some((id, path)) = m.want_thumb(b) {
            assert!(path.is_none(), "a send: the engine knows the path");
            asked.push(id);
            assert!(m.want_thumb(b).is_none(), "one at a time");
            m.put_thumb(&asked[asked.len() - 1].clone(), Image::from_rgba(2, 2, vec![255; 16]));
        }
        assert_eq!(asked.len(), SLOTS, "only the tiles on screen");
        assert_eq!(m.thumbs(), SLOTS);
        m.reset("");
        assert_eq!(m.thumbs(), 0, "forgotten with the batch");
    }

    #[test]
    fn a_received_file_is_previewed_only_once_it_is_saved() {
        let mut bs = batch(2, true);
        let mut m = Mosaic::default();
        m.sync(bs.find("f0").unwrap());
        assert!(m.want_thumb(bs.find("f0").unwrap()).is_none(), "nothing saved yet");
        bs.finish(1.0, "f1", true, "");
        bs.set_path("f1", "dl/f1.png");
        let got = m.want_thumb(bs.find("f0").unwrap()).unwrap();
        assert_eq!(got, ("f1".to_string(), Some(PathBuf::from("dl/f1.png"))));
    }

    #[test]
    fn the_dark_zone_follows_the_fill_and_keeps_the_corners() {
        let sq = squircle(R::new(0.0, 0.0, 44.0, 44.0), 10.0, squircle_n(10.0, 44.0)).unwrap();
        let full = above(&sq, 44.0).unwrap().bounds();
        assert!((full.bottom() - 44.0).abs() < 0.5);
        let half = above(&sq, 22.0).unwrap().bounds();
        assert!((half.bottom() - 22.0).abs() < 0.01 && (half.width() - 44.0).abs() < 0.5);
        assert!(above(&sq, -1.0).is_none(), "nothing above the tile");
    }
}

//! Transfers that move together: one send of several files, or several files received at once. The island shows one
//! progress for the whole group and says "finished" only when every file is. No I/O; the clock (seconds) is a parameter.
//!
//! A batch holds the transfers of one peer in one direction (downloads of this computer never join one). A transfer
//! that starts while another one runs, or within the gap after the last one ended, joins it; a batch closes once none
//! runs and the gap has passed. Each batch keeps its own copy of every file, so the island's list of transfers (cut
//! to 8) cannot make the totals wrong.

use std::collections::VecDeque;
use std::path::PathBuf;

use crate::lang::t;
use crate::sound::Cue;

/// How long after the last file ended another one still joins the batch: all files of a send start together, so
/// that one is short; a phone may take longer to offer the next received file.
pub const GAP_OUT: f64 = 0.4;
pub const GAP_IN: f64 = 0.8;
/// Closed batches kept so their end card can be drawn.
const KEEP: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub enum Fin {
    Running,
    Done,
    /// Failed or cancelled, with the engine's message.
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub done: u64,
    pub total: u64,
    pub rate: u64,
    pub fin: Fin,
    /// Where a received file was saved (for its preview and the folder button).
    pub path: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct Batch {
    pub peer_id: String,
    pub peer_name: String,
    pub incoming: bool,
    pub items: Vec<Item>,
    /// When a file last started or ended.
    last: f64,
    pub closed: bool,
}

impl Batch {
    pub fn n(&self) -> usize {
        self.items.len()
    }

    pub fn running(&self) -> usize {
        self.items.iter().filter(|i| i.fin == Fin::Running).count()
    }

    pub fn finished(&self) -> usize {
        self.n() - self.running()
    }

    pub fn ok(&self) -> usize {
        self.items.iter().filter(|i| i.fin == Fin::Done).count()
    }

    pub fn failed(&self) -> usize {
        self.items.iter().filter(|i| matches!(i.fin, Fin::Failed(_))).count()
    }

    /// Bytes moved and bytes in all. A file that ended counts whole, failed ones too (they stop holding the bar back).
    pub fn bytes(&self) -> (u64, u64) {
        self.items.iter().fold((0, 0), |(d, t), i| (d + if i.fin == Fin::Running { i.done.min(i.total) } else { i.total }, t + i.total))
    }

    /// Speed of the whole batch, bytes per second.
    pub fn rate(&self) -> u64 {
        self.items.iter().filter(|i| i.fin == Fin::Running).map(|i| i.rate).sum()
    }

    /// 0..1. By bytes; when no file has a size (all empty) by files, so it never divides by zero.
    pub fn fraction(&self) -> f32 {
        if self.n() == 0 || self.running() == 0 {
            return 1.0;
        }
        match self.bytes() {
            (_, 0) => self.finished() as f32 / self.n() as f32,
            (d, t) => (d as f64 / t as f64).clamp(0.0, 1.0) as f32,
        }
    }

    pub fn first(&self) -> &str {
        self.items.first().map_or("", |i| i.name.as_str())
    }

    pub fn last(&self) -> &str {
        self.items.last().map_or("", |i| i.name.as_str())
    }

    /// The id the island knows the batch by.
    pub fn key(&self) -> &str {
        self.items.first().map_or("", |i| i.id.as_str())
    }

    /// "Enviando 5 archivos" while it moves.
    pub fn title(&self) -> String {
        format!("{} {} {}", if self.incoming { t("Recibiendo", "Receiving") } else { t("Enviando", "Sending") }, self.n(), t("archivos", "files"))
    }

    /// "5 archivos enviados" once every file got there.
    pub fn sent(&self) -> String {
        format!("{} {} {}", self.n(), t("archivos", "files"), if self.incoming { t("recibidos", "received") } else { t("enviados", "sent") })
    }

    /// "3 de 5 completados" when some failed or were cancelled.
    pub fn partial(&self) -> String {
        format!("{} {} {} {}", self.ok(), t("de", "of"), self.n(), t("completados", "completed"))
    }

    /// What its end sounds like. A failure is heard even if other files got there; a cancelled file is no news, nor is
    /// one that `skip` leaves out.
    pub fn cue(&self, skip: impl Fn(&str) -> bool) -> Option<Cue> {
        let mut cue = None;
        for i in self.items.iter().filter(|i| !skip(&i.id)) {
            match &i.fin {
                Fin::Done => cue = Some(if self.incoming { Cue::Received } else { Cue::Sent }),
                // The engine's fixed message for the code CANCELLED.
                Fin::Failed(m) if m != "cancelled" => return Some(Cue::Failed),
                _ => {}
            }
        }
        cue
    }

    fn gap(&self) -> f64 {
        if self.incoming { GAP_IN } else { GAP_OUT }
    }

    fn has(&self, id: &str) -> bool {
        self.items.iter().any(|i| i.id == id)
    }

    fn joinable(&self, now: f64, peer_id: &str, incoming: bool) -> bool {
        self.peer_id == peer_id && self.incoming == incoming && (self.running() > 0 || now - self.last < self.gap())
    }

    fn settled(&self, now: f64) -> bool {
        self.running() == 0 && now - self.last >= self.gap()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Batches {
    open: Vec<Batch>,
    closed: VecDeque<Batch>,
}

impl Batches {
    #[allow(clippy::too_many_arguments)]
    pub fn start(&mut self, now: f64, id: &str, peer_id: &str, peer_name: &str, incoming: bool, name: &str, total: u64) {
        let item = Item { id: id.into(), name: name.into(), done: 0, total, rate: 0, fin: Fin::Running, path: None };
        self.closed.retain(|b| !b.has(id));
        // The same transfer again (a retry) starts over where it was.
        if let Some(b) = self.open.iter_mut().find(|b| b.has(id)) {
            b.last = now;
            if let Some(i) = b.items.iter_mut().find(|i| i.id == id) {
                *i = item;
            }
            return;
        }
        match self.open.iter_mut().find(|b| b.joinable(now, peer_id, incoming)) {
            Some(b) => {
                b.items.push(item);
                b.last = now;
            }
            None => self.open.push(Batch { peer_id: peer_id.into(), peer_name: peer_name.into(), incoming, items: vec![item], last: now, closed: false }),
        }
    }

    pub fn progress(&mut self, id: &str, done: u64, total: u64, rate: u64) {
        if let Some(i) = self.open.iter_mut().flat_map(|b| b.items.iter_mut()).find(|i| i.id == id && i.fin == Fin::Running) {
            (i.done, i.total, i.rate) = (done, total, rate);
        }
    }

    pub fn finish(&mut self, now: f64, id: &str, ok: bool, message: &str) {
        if let Some(b) = self.open.iter_mut().find(|b| b.has(id)) {
            if let Some(i) = b.items.iter_mut().find(|i| i.id == id && i.fin == Fin::Running) {
                i.fin = if ok { Fin::Done } else { Fin::Failed(message.into()) };
                i.rate = 0;
                b.last = now;
            }
        }
    }

    /// Where a received file was saved.
    pub fn set_path(&mut self, id: &str, path: &str) {
        if let Some(i) = self.open.iter_mut().flat_map(|b| b.items.iter_mut()).find(|i| i.id == id) {
            i.path = (!path.is_empty()).then(|| path.into());
        }
    }

    /// The peer went away: what it had running will not report again.
    pub fn abort_peer(&mut self, now: f64, peer_id: &str) {
        for b in self.open.iter_mut().filter(|b| b.peer_id == peer_id) {
            for i in b.items.iter_mut().filter(|i| i.fin == Fin::Running) {
                i.fin = Fin::Failed(String::new());
                i.rate = 0;
                b.last = now;
            }
        }
    }

    /// Closes the batches that are over; returns the key of each (see [`Batch::key`]).
    pub fn poll(&mut self, now: f64) -> Vec<String> {
        let mut keys = Vec::new();
        let mut i = 0;
        while i < self.open.len() {
            if self.open[i].settled(now) {
                let mut b = self.open.remove(i);
                b.closed = true;
                keys.push(b.key().to_string());
                self.closed.push_back(b);
                if self.closed.len() > KEEP {
                    self.closed.pop_front();
                }
            } else {
                i += 1;
            }
        }
        keys
    }

    pub fn find(&self, id: &str) -> Option<&Batch> {
        self.open.iter().chain(self.closed.iter().rev()).find(|b| b.has(id))
    }

    /// The batch with several files that is moving now (what the closed island shows).
    pub fn active(&self) -> Option<&Batch> {
        self.open.iter().find(|b| b.n() > 1 && b.running() > 0)
    }

    /// What the closed island shows: the batch moving now, or for `secs` after the last file of one ended.
    pub fn shown(&self, now: f64, secs: f64) -> Option<&Batch> {
        self.active().or_else(|| self.closed.iter().rev().find(|b| b.n() > 1 && now - b.last < secs))
    }

    /// Forgets closed batches that ended `secs` ago or earlier.
    pub fn tidy(&mut self, now: f64, secs: f64) {
        self.closed.retain(|b| now - b.last < secs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(b: &mut Batches, now: f64, id: &str, peer: &str, incoming: bool, total: u64) {
        b.start(now, id, peer, "Pixel", incoming, &format!("{id}.bin"), total);
    }

    fn end(b: &mut Batches, now: f64, id: &str, ok: bool) {
        b.progress(id, 0, 0, 0);
        b.finish(now, id, ok, if ok { "" } else { "cancelled" });
    }

    #[test]
    fn one_file_is_a_batch_of_one_that_closes_after_the_gap() {
        let mut b = Batches::default();
        start(&mut b, 0.0, "a", "p", false, 100);
        b.progress("a", 50, 100, 10);
        assert_eq!(b.find("a").unwrap().fraction(), 0.5);
        assert!(b.poll(5.0).is_empty(), "still running");
        end(&mut b, 5.0, "a", true);
        assert!(b.poll(5.2).is_empty(), "inside the gap another file could still join");
        assert_eq!(b.poll(5.5), vec!["a".to_string()]);
        assert!(b.find("a").unwrap().closed);
        assert!(b.poll(9.0).is_empty(), "announced once");
    }

    #[test]
    fn two_files_share_one_progress_and_finish_together() {
        let mut b = Batches::default();
        start(&mut b, 0.0, "a", "p", false, 100);
        start(&mut b, 0.01, "b", "p", false, 300);
        b.progress("a", 100, 100, 5);
        b.progress("b", 100, 300, 5);
        b.finish(0.5, "a", true, "");
        let x = b.find("b").unwrap();
        assert_eq!((x.n(), x.running(), x.ok()), (2, 1, 1));
        assert!((x.fraction() - 0.5).abs() < 1e-6, "200 of 400 bytes");
        assert_eq!(x.rate(), 5, "only what still moves");
        assert!(b.poll(9.0).is_empty(), "one of two done is not the end");
        b.finish(10.0, "b", true, "");
        assert!(b.poll(10.1).is_empty());
        assert_eq!(b.poll(10.5), vec!["a".to_string()]);
        let x = b.find("a").unwrap();
        assert_eq!((x.ok(), x.failed(), x.fraction()), (2, 0, 1.0));
        assert_eq!((x.first(), x.last()), ("a.bin", "b.bin"));
    }

    #[test]
    fn a_batch_lingers_for_the_closed_island_and_keeps_saved_paths() {
        let mut b = Batches::default();
        start(&mut b, 0.0, "a", "p", true, 10);
        start(&mut b, 0.0, "b", "p", true, 10);
        assert_eq!(b.shown(0.5, 2.0).unwrap().key(), "a");
        b.finish(1.0, "a", true, "");
        b.set_path("a", "x/a.bin");
        b.finish(1.0, "b", true, "");
        b.poll(2.0);
        assert_eq!(b.shown(2.0, 2.0).unwrap().items[0].path.as_deref(), Some(std::path::Path::new("x/a.bin")));
        assert!(b.shown(3.5, 2.0).is_none(), "gone after the linger");
    }

    #[test]
    fn a_hundred_files_keep_the_right_total() {
        let mut b = Batches::default();
        for i in 0..100 {
            start(&mut b, 0.0, &format!("f{i}"), "p", false, 10);
        }
        let x = b.find("f0").unwrap();
        assert_eq!((x.n(), x.bytes().1), (100, 1000));
        for i in 0..40 {
            b.finish(1.0, &format!("f{i}"), true, "");
        }
        let x = b.find("f99").unwrap();
        assert_eq!((x.finished(), x.running()), (40, 60));
        assert!((x.fraction() - 0.4).abs() < 1e-6);
    }

    #[test]
    fn empty_files_count_by_file_and_never_divide_by_zero() {
        let mut b = Batches::default();
        start(&mut b, 0.0, "a", "p", false, 0);
        start(&mut b, 0.0, "b", "p", false, 0);
        assert_eq!(b.find("a").unwrap().fraction(), 0.0);
        b.finish(0.1, "a", true, "");
        assert_eq!(b.find("a").unwrap().fraction(), 0.5);
        b.finish(0.2, "b", true, "");
        assert_eq!(b.find("a").unwrap().fraction(), 1.0);
        // An empty file next to a real one does not hold the bar back.
        let mut b = Batches::default();
        start(&mut b, 0.0, "a", "p", false, 0);
        start(&mut b, 0.0, "b", "p", false, 100);
        b.finish(0.1, "a", true, "");
        b.progress("b", 25, 100, 1);
        assert!((b.find("a").unwrap().fraction() - 0.25).abs() < 1e-6);
    }

    #[test]
    fn a_failed_file_counts_as_finished_but_is_reported() {
        let mut b = Batches::default();
        for id in ["a", "b", "c"] {
            start(&mut b, 0.0, id, "p", true, 100);
        }
        b.progress("a", 30, 100, 0);
        b.finish(1.0, "a", false, "no space");
        b.finish(1.0, "b", true, "");
        let x = b.find("c").unwrap();
        assert_eq!((x.ok(), x.failed(), x.finished()), (1, 1, 2));
        assert!((x.fraction() - 2.0 / 3.0).abs() < 1e-6, "the failed file stops holding the bar back");
        b.finish(2.0, "c", true, "");
        assert_eq!(b.poll(4.0), vec!["a".to_string()]);
        let x = b.find("a").unwrap();
        assert_eq!((x.ok(), x.failed()), (2, 1));
    }

    #[test]
    fn all_failing_or_cancelled_still_closes() {
        let mut b = Batches::default();
        start(&mut b, 0.0, "a", "p", false, 10);
        start(&mut b, 0.0, "b", "p", false, 10);
        end(&mut b, 1.0, "a", false);
        end(&mut b, 1.0, "b", false);
        assert_eq!(b.poll(1.5).len(), 1);
        let x = b.find("b").unwrap();
        assert_eq!((x.ok(), x.failed(), x.fraction()), (0, 2, 1.0));
    }

    #[test]
    fn the_cue_tells_a_failure_and_ignores_what_was_cancelled_or_skipped() {
        let mut b = Batches::default();
        for (id, incoming) in [("a", false), ("b", false), ("c", false), ("r", true)] {
            start(&mut b, 0.0, id, "p", incoming, 10);
        }
        assert_eq!(b.find("a").unwrap().cue(|_| false), None);
        b.finish(1.0, "a", false, "cancelled");
        assert_eq!(b.find("a").unwrap().cue(|_| false), None);
        b.finish(1.0, "b", true, "");
        assert_eq!(b.find("a").unwrap().cue(|_| false), Some(Cue::Sent));
        assert_eq!(b.find("a").unwrap().cue(|id| id == "b"), None);
        b.finish(1.0, "c", false, "no space");
        assert_eq!(b.find("a").unwrap().cue(|_| false), Some(Cue::Failed));
        b.finish(1.0, "r", true, "");
        assert_eq!(b.find("r").unwrap().cue(|_| false), Some(Cue::Received));
    }

    #[test]
    fn a_late_file_joins_inside_the_gap_and_starts_a_new_batch_outside_it() {
        let mut b = Batches::default();
        start(&mut b, 0.0, "a", "p", false, 10);
        b.finish(1.0, "a", true, "");
        start(&mut b, 1.3, "b", "p", false, 10);
        assert_eq!(b.find("a").unwrap().n(), 2, "0.3 s after the end is inside the 0.4 s gap");
        b.finish(2.0, "b", true, "");
        assert_eq!(b.poll(2.5).len(), 1);
        start(&mut b, 3.0, "c", "p", false, 10);
        assert_eq!(b.find("c").unwrap().n(), 1, "a closed batch never takes more");
        b.finish(3.1, "c", true, "");
        // Not yet polled, but past the gap: it is a new batch all the same.
        start(&mut b, 3.6, "d", "p", false, 10);
        assert_eq!(b.find("d").unwrap().n(), 1);
        assert_eq!(b.find("c").unwrap().n(), 1);
        // Received files wait longer (0.8 s).
        start(&mut b, 10.0, "i", "p", true, 10);
        b.finish(10.1, "i", true, "");
        start(&mut b, 10.7, "j", "p", true, 10);
        assert_eq!(b.find("i").unwrap().n(), 2);
    }

    #[test]
    fn directions_and_peers_never_mix() {
        let mut b = Batches::default();
        start(&mut b, 0.0, "out", "p", false, 10);
        start(&mut b, 0.0, "in", "p", true, 10);
        start(&mut b, 0.0, "other", "q", false, 10);
        for id in ["out", "in", "other"] {
            assert_eq!(b.find(id).unwrap().n(), 1, "{id}");
        }
        assert!(b.active().is_none(), "none has several files");
        start(&mut b, 0.0, "out2", "p", false, 10);
        assert_eq!(b.active().unwrap().key(), "out");
        assert_eq!(b.find("in").unwrap().n(), 1);
    }

    #[test]
    fn a_peer_that_goes_ends_what_it_had_running() {
        let mut b = Batches::default();
        start(&mut b, 0.0, "a", "p", false, 10);
        start(&mut b, 0.0, "b", "q", false, 10);
        b.abort_peer(1.0, "p");
        assert_eq!(b.find("a").unwrap().failed(), 1);
        assert_eq!(b.find("b").unwrap().running(), 1);
        assert_eq!(b.poll(2.0), vec!["a".to_string()]);
    }

    #[test]
    fn closed_batches_are_bounded_and_tidied() {
        let mut b = Batches::default();
        for i in 0..10 {
            let id = format!("x{i}");
            start(&mut b, i as f64 * 10.0, &id, "p", false, 1);
            b.finish(i as f64 * 10.0, &id, true, "");
            b.poll(i as f64 * 10.0 + 1.0);
        }
        assert!(b.find("x0").is_none() && b.find("x9").is_some());
        b.tidy(1000.0, 600.0);
        assert!(b.find("x9").is_none());
    }
}

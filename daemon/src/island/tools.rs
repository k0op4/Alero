//! The island's own small tools: the focus timer (pomodoro) and the calendar's arithmetic. No drawing and no I/O but the
//! clock, so both are tested on their own.

use std::time::{Duration, Instant};

use crate::lang::spanish;

/// Minutes of work offered; its break is a fifth of it.
pub const WORK: [u32; 3] = [15, 25, 50];

/// Work, then its break by itself, then it waits: starting again is the user's choice.
pub struct Focus {
    pub minutes: u32,
    pub on_break: bool,
    /// When this stretch ends, while it runs; else what is left of it.
    until: Option<Instant>,
    left: Duration,
}

impl Default for Focus {
    fn default() -> Self {
        Self { minutes: 25, on_break: false, until: None, left: Duration::from_secs(25 * 60) }
    }
}

impl Focus {
    fn whole(&self) -> Duration {
        Duration::from_secs(60 * if self.on_break { (self.minutes / 5).max(1) } else { self.minutes } as u64)
    }

    pub fn running(&self) -> bool {
        self.until.is_some()
    }

    /// Started, or stopped half-way.
    pub fn begun(&self) -> bool {
        self.running() || self.on_break || self.left != self.whole()
    }

    pub fn left(&self, now: Instant) -> Duration {
        self.until.map_or(self.left, |u| u.saturating_duration_since(now))
    }

    /// 0..1 of this stretch gone.
    pub fn fraction(&self, now: Instant) -> f32 {
        1.0 - (self.left(now).as_secs_f32() / self.whole().as_secs_f32()).clamp(0.0, 1.0)
    }

    pub fn toggle(&mut self, now: Instant) {
        match self.until.take() {
            Some(u) => self.left = u.saturating_duration_since(now),
            None => self.until = Some(now + self.left),
        }
    }

    pub fn reset(&mut self) {
        *self = Self { minutes: self.minutes, ..Self::default() };
        self.left = self.whole();
    }

    pub fn set(&mut self, minutes: u32) {
        self.minutes = minutes;
        self.reset();
    }

    /// Straight to the next stretch: the break (running), or work again (waiting).
    pub fn skip(&mut self, now: Instant) {
        self.on_break = !self.on_break;
        self.left = self.whole();
        self.until = self.on_break.then(|| now + self.left);
    }

    /// Some(true): the work just ended (its break starts); Some(false): the break did.
    pub fn poll(&mut self, now: Instant) -> Option<bool> {
        if self.until.is_none_or(|u| u > now) {
            return None;
        }
        let worked = !self.on_break;
        self.skip(now);
        Some(worked)
    }
}

/// "24:05", or "1:02:00".
pub fn clock_text(d: Duration) -> String {
    // Up to the next second, so a timer just started reads 25:00 and one about to end 0:01.
    let s = d.as_secs() + u64::from(d.subsec_nanos() > 0);
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

pub fn days_in(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// 0 = Monday (Sakamoto's method).
pub fn weekday(d: Date) -> u32 {
    let y = if d.month < 3 { d.year - 1 } else { d.year };
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][d.month as usize - 1];
    ((y + y / 4 - y / 100 + y / 400 + t + d.day as i32 + 6).rem_euclid(7)) as u32
}

/// The month `by` months away from this one.
pub fn shift(year: i32, month: u32, by: i32) -> (i32, u32) {
    let m = year * 12 + month as i32 - 1 + by;
    (m.div_euclid(12), m.rem_euclid(12) as u32 + 1)
}

const MONTHS: [(&str, &str); 12] = [
    ("enero", "January"), ("febrero", "February"), ("marzo", "March"), ("abril", "April"), ("mayo", "May"), ("junio", "June"),
    ("julio", "July"), ("agosto", "August"), ("septiembre", "September"), ("octubre", "October"), ("noviembre", "November"), ("diciembre", "December"),
];
const DAYS: [(&str, &str); 7] = [
    ("lunes", "Monday"), ("martes", "Tuesday"), ("miércoles", "Wednesday"), ("jueves", "Thursday"), ("viernes", "Friday"), ("sábado", "Saturday"), ("domingo", "Sunday"),
];

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// "Diciembre 2026".
pub fn month_title(year: i32, month: u32) -> String {
    let m = MONTHS[month as usize - 1];
    format!("{} {year}", cap(if spanish() { m.0 } else { m.1 }))
}

/// "Martes, 1 de diciembre".
pub fn long_date(d: Date) -> String {
    let (w, m) = (DAYS[weekday(d) as usize], MONTHS[d.month as usize - 1]);
    if spanish() { format!("{}, {} de {}", cap(w.0), d.day, m.0) } else { format!("{}, {} {}", w.1, m.1, d.day) }
}

/// "Mié, 2 dic" / "Wed, Dec 2".
pub fn short_date(d: Date) -> String {
    let (w, m) = (DAYS[weekday(d) as usize], MONTHS[d.month as usize - 1]);
    let three = |s: &str| s.chars().take(3).collect::<String>();
    if spanish() { format!("{}, {} {}", cap(&three(w.0)), d.day, three(m.0)) } else { format!("{}, {} {}", three(w.1), three(m.1), d.day) }
}

/// The letters over the calendar's columns, Monday first.
pub fn day_letters() -> [&'static str; 7] {
    if spanish() { ["L", "M", "X", "J", "V", "S", "D"] } else { ["M", "T", "W", "T", "F", "S", "S"] }
}

/// The date and time here: date, hour, minute.
#[cfg(windows)]
pub fn now() -> (Date, u32, u32) {
    // SAFETY: no arguments; it only fills the structure it returns.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (Date { year: t.wYear as i32, month: t.wMonth as u32, day: t.wDay as u32 }, t.wHour as u32, t.wMinute as u32)
}

#[cfg(target_os = "linux")]
pub fn now() -> (Date, u32, u32) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as libc::time_t;
    // SAFETY: both pointers are to live locals; localtime_r only writes `tm`.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut tm);
        tm
    };
    (Date { year: tm.tm_year + 1900, month: tm.tm_mon as u32 + 1, day: tm.tm_mday.max(1) as u32 }, tm.tm_hour as u32, tm.tm_min as u32)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn now() -> (Date, u32, u32) {
    (Date { year: 2026, month: 1, day: 1 }, 0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_leads_to_its_break_and_the_break_waits() {
        let t = Instant::now();
        let min = |m: u64| Duration::from_secs(m * 60);
        let mut f = Focus::default();
        assert!(!f.begun());
        f.toggle(t);
        assert!(f.running() && f.poll(t + min(24)).is_none());
        assert!((f.fraction(t + min(5)) - 0.2).abs() < 1e-3);
        // Paused, the time left does not move.
        f.toggle(t + min(10));
        assert_eq!((f.running(), f.left(t + min(60))), (false, min(15)));
        f.toggle(t + min(60));
        assert_eq!(f.poll(t + min(75)), Some(true));
        assert!(f.on_break && f.running());
        assert_eq!(f.left(t + min(75)), min(5));
        assert_eq!(f.poll(t + min(80)), Some(false));
        assert!(!f.on_break && !f.running() && !f.begun(), "a new stretch is the user's choice");
        f.set(50);
        assert_eq!(f.left(t), min(50));
        f.toggle(t);
        f.reset();
        assert!(!f.begun());
    }

    #[test]
    fn times_read_well() {
        assert_eq!(clock_text(Duration::from_secs(25 * 60)), "25:00");
        assert_eq!(clock_text(Duration::from_millis(59_200)), "1:00");
        assert_eq!(clock_text(Duration::ZERO), "0:00");
        assert_eq!(clock_text(Duration::from_secs(3720)), "1:02:00");
    }

    #[test]
    fn the_calendar_knows_its_days() {
        let d = |year, month, day| Date { year, month, day };
        assert_eq!(weekday(d(2026, 12, 1)), 1, "a Tuesday");
        assert_eq!(weekday(d(2000, 2, 29)), 1);
        assert_eq!(weekday(d(2024, 1, 1)), 0);
        assert_eq!((days_in(2024, 2), days_in(2100, 2), days_in(2000, 2), days_in(2026, 11)), (29, 28, 29, 30));
        assert_eq!((shift(2026, 12, 1), shift(2026, 1, -1), shift(2026, 5, -17)), ((2027, 1), (2025, 12), (2024, 12)));
        assert_eq!(month_title(2026, 12), "Diciembre 2026");
        assert_eq!(long_date(d(2026, 12, 1)), "Martes, 1 de diciembre");
        let (today, h, m) = now();
        assert!((1..=12).contains(&today.month) && (1..=31).contains(&today.day) && h < 24 && m < 60);
    }
}

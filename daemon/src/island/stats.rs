//! How this computer is doing, for the island's state tab: processor, memory, system disk and battery. Asked every 2 s,
//! and only while that tab is on screen.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// 0..1 since the last time it was asked.
    pub cpu: Option<f32>,
    /// Bytes used, and in all.
    pub ram: Option<(u64, u64)>,
    pub disk: Option<(u64, u64)>,
    /// Percent, and whether it is charging. None: no battery.
    pub battery: Option<(u8, bool)>,
}

/// Remembers the processor's last count: a load is the difference between two.
#[derive(Default)]
pub struct Meter {
    last: Option<(u64, u64)>,
}

impl Meter {
    pub fn read(&mut self) -> Stats {
        if self.last.is_none() {
            self.last = cpu_times();
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let now = cpu_times();
        let cpu = self.last.zip(now).and_then(|(a, b)| load(a, b));
        self.last = now;
        Stats { cpu, ram: memory(), disk: disk(), battery: crate::sys::battery() }
    }
}

/// Counts are (idle, total).
fn load(a: (u64, u64), b: (u64, u64)) -> Option<f32> {
    let total = b.1.checked_sub(a.1).filter(|t| *t > 0)?;
    Some(1.0 - (b.0.saturating_sub(a.0) as f32 / total as f32).clamp(0.0, 1.0))
}

#[cfg(windows)]
fn cpu_times() -> Option<(u64, u64)> {
    use windows::Win32::Foundation::FILETIME;
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: the three pointers are to live locals.
    unsafe { windows::Win32::System::Threading::GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
    let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    // The kernel's time includes the idle one.
    Some((n(idle), n(kernel) + n(user)))
}

#[cfg(windows)]
fn memory() -> Option<(u64, u64)> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the structure says its own size, as the call requires.
    unsafe { GlobalMemoryStatusEx(&mut m).ok()? };
    Some((m.ullTotalPhys.saturating_sub(m.ullAvailPhys), m.ullTotalPhys))
}

#[cfg(windows)]
fn disk() -> Option<(u64, u64)> {
    use windows::core::PCWSTR;
    let root: Vec<u16> = format!("{}\\", std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())).encode_utf16().chain(Some(0)).collect();
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: the path is null-terminated and outlives the call, and so do the two counters.
    unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&mut free), Some(&mut total), None).ok()? };
    Some((total.saturating_sub(free), total))
}

#[cfg(target_os = "linux")]
fn cpu_times() -> Option<(u64, u64)> {
    parse_stat(&std::fs::read_to_string("/proc/stat").ok()?)
}

#[cfg(target_os = "linux")]
fn memory() -> Option<(u64, u64)> {
    parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(target_os = "linux")]
fn disk() -> Option<(u64, u64)> {
    // SAFETY: the path is null-terminated and the structure is a live local that the call fills.
    let s = unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(c"/".as_ptr(), &mut s) == 0).then_some(s)?
    };
    let unit = s.f_frsize as u64;
    Some(((s.f_blocks as u64).saturating_sub(s.f_bavail as u64) * unit, s.f_blocks as u64 * unit))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn cpu_times() -> Option<(u64, u64)> {
    None
}
#[cfg(not(any(windows, target_os = "linux")))]
fn memory() -> Option<(u64, u64)> {
    None
}
#[cfg(not(any(windows, target_os = "linux")))]
fn disk() -> Option<(u64, u64)> {
    None
}

/// "cpu  user nice system idle iowait …" -> (idle, total).
#[cfg(any(test, target_os = "linux"))]
fn parse_stat(s: &str) -> Option<(u64, u64)> {
    let n: Vec<u64> = s.lines().next()?.strip_prefix("cpu ")?.split_whitespace().filter_map(|x| x.parse().ok()).take(8).collect();
    Some((n.get(3)? + n.get(4).copied().unwrap_or(0), n.iter().sum()))
}

#[cfg(any(test, target_os = "linux"))]
fn parse_meminfo(s: &str) -> Option<(u64, u64)> {
    let kb = |k: &str| s.lines().find_map(|l| l.strip_prefix(k)?.split_whitespace().next()?.parse::<u64>().ok());
    let total = kb("MemTotal:")?;
    Some((total.saturating_sub(kb("MemAvailable:")?) * 1024, total * 1024))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_load_is_what_was_not_idle_between_two_counts() {
        assert_eq!(load((50, 100), (125, 200)), Some(0.25));
        assert_eq!(load((50, 100), (50, 100)), None, "no time has passed");
        assert_eq!(load((50, 100), (10, 90)), None, "a counter that went back says nothing");
    }

    #[test]
    fn the_linux_files_are_read() {
        assert_eq!(parse_stat("cpu  10 0 20 60 10 0 0 0 0 0\ncpu0 1 1 1 1\n"), Some((70, 100)));
        assert_eq!(parse_stat("nope"), None);
        assert_eq!(parse_meminfo("MemTotal:       1000 kB\nMemFree: 10 kB\nMemAvailable:    400 kB\n"), Some((600 * 1024, 1000 * 1024)));
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn this_computer_says_how_it_is() {
        let s = Meter::default().read();
        assert!(s.cpu.is_none_or(|c| (0.0..=1.0).contains(&c)));
        assert!(s.ram.is_some_and(|(u, t)| u > 0 && u <= t) && s.disk.is_some_and(|(u, t)| u <= t && t > 0));
    }
}

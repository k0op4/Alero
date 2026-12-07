//! This PC's quick controls and Windows notifications, for the island. No interface here: every call blocks and
//! belongs on a worker thread of its own, never the drawing one. Nothing is cached between calls, and nothing panics:
//! what the machine does not have comes back as `None` / `false`.

#![cfg_attr(not(windows), allow(dead_code))]

/// What the quick toggles show now; `None` is "this computer has no such control".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PcState {
    pub wifi: Option<bool>,
    pub bt: Option<bool>,
    pub night: Option<bool>,
    /// 0..1.
    pub brightness: Option<f32>,
}

/// A notification of the Windows notification center.
#[derive(Clone, Debug, PartialEq)]
pub struct WinNotif {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub text: String,
    /// Unix milliseconds.
    pub time_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Access {
    Allowed,
    Denied,
    Unsupported,
}

const MAX_NOTIFS: usize = 30;
const MAX_TEXT: usize = 300;
/// Our own toasts (see `win.rs`) are not the user's notifications.
const OWN_AUMID: &str = "Alero.Desktop";

fn clip(s: &str) -> String {
    s.chars().take(MAX_TEXT).collect()
}

/// An AUMID goes into a `shell:` path: only what real ones are made of, so nothing can add a path or a quote.
fn valid_aumid(a: &str) -> bool {
    !a.is_empty() && a.len() <= 256 && a.chars().all(|c| c.is_ascii_alphanumeric() || "._-!{}".contains(c))
}

fn valid_page(p: &str) -> bool {
    !p.is_empty() && p.len() <= 64 && p.chars().all(|c| c.is_ascii_lowercase() || c == '-')
}

// Night light has no public API. Its state is a blob that the CloudStore keeps and Windows watches:
// 43 42 01 00 0a 02 01 00 2a 06 | 5-byte varint unix seconds | 2a 2b 0e | n | n bytes | 00 00 00
// The n bytes start 43 42 01 00, then 10 00 only when it is on, then d0 0a 02 ... (when it last changed). n is 0x13
// off and 0x15 on. One that was never switched is 43 42 01 00 00 (n 5): the same record without its fields, so it gets
// the ones Windows writes. Anything else is not ours to touch.
const NIGHT_HEAD: [u8; 10] = [0x43, 0x42, 0x01, 0x00, 0x0a, 0x02, 0x01, 0x00, 0x2a, 0x06];
const NIGHT_MID: [u8; 3] = [0x2a, 0x2b, 0x0e];
const NIGHT_MAGIC: [u8; 4] = [0x43, 0x42, 0x01, 0x00];
const NIGHT_REST: [u8; 3] = [0xd0, 0x0a, 0x02];

/// An unsigned number as the blob writes it: 7 bits a byte, the lowest first.
fn varint(mut n: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
    out
}

/// On/off of a blob, or `None` when its structure is not exactly the known one.
fn night_state(b: &[u8]) -> Option<bool> {
    if b.len() < 27 || b[..10] != NIGHT_HEAD || b[15..18] != NIGHT_MID || b[19..23] != NIGHT_MAGIC {
        return None;
    }
    // The varint is 5 bytes: four with the continuation bit, then one without.
    if !b[10..14].iter().all(|x| x & 0x80 != 0) || b[14] & 0x80 != 0 {
        return None;
    }
    if b.len() != 22 + b[18] as usize || !b.ends_with(&[0, 0, 0]) {
        return None;
    }
    match b[18] {
        0x05 if b[23] == 0 => Some(false),
        0x13 if b[23..26] == NIGHT_REST => Some(false),
        0x15 if b[23..25] == [0x10, 0] && b[25..28] == NIGHT_REST => Some(true),
        _ => None,
    }
}

/// The blob that says `on`, from the current one; `now` is unix seconds. `None` if the current one is not recognized.
pub fn night_blob(b: &[u8], on: bool, now: u64) -> Option<Vec<u8>> {
    let cur = night_state(b)?;
    if cur == on {
        return Some(b.to_vec());
    }
    if now >= 1 << 35 {
        return None;
    }
    let mut out = b[..23].to_vec();
    for i in 0..4 {
        out[10 + i] = ((now >> (7 * i)) & 0x7f) as u8 | 0x80;
    }
    out[14] = ((now >> 28) & 0x7f) as u8;
    if on {
        out[18] = 0x15;
        out.extend_from_slice(&[0x10, 0]);
        if b[18] == 0x05 {
            out.extend_from_slice(&NIGHT_REST);
            // When it changed, as a FILETIME (nine bytes: n is what Windows' own records have).
            out.extend_from_slice(&[0xc6, 0x14]);
            out.extend_from_slice(&varint((now + 11_644_473_600) * 10_000_000));
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            out.extend_from_slice(&b[23..]);
        }
    } else {
        out[18] = 0x13;
        out.extend_from_slice(&b[25..]);
    }
    Some(out)
}

#[cfg(windows)]
mod sys {
    use super::*;
    use windows::core::{w, BSTR, HSTRING, PCWSTR};
    use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
    use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
    use windows::UI::Notifications::NotificationKinds;
    use windows::Win32::Devices::Display::{
        DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
        SetMonitorBrightness, PHYSICAL_MONITOR,
    };
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
        EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_BINARY, RRF_RT_REG_BINARY};
    use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
    use windows::Win32::System::Variant::{VARIANT, VT_UI1};
    use windows::Win32::System::Wmi::{
        IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
        WBEM_FLAG_RETURN_WBEM_COMPLETE, WBEM_INFINITE,
    };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    /// COM on this thread (WinRT and WMI need it), given back when the thread ends. It is not undone after each call:
    /// uninitializing COM and starting it again in the same thread crashes the WMI proxies.
    struct Com(bool);
    thread_local! { static COM: Com = Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok()); }
    fn com() {
        COM.with(|_| {});
    }
    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    // ---- Wi-Fi and Bluetooth (Windows.Devices.Radios) ----

    fn radios(kind: RadioKind) -> Vec<Radio> {
        let all = Radio::GetRadiosAsync().ok().and_then(|o| o.join().ok());
        all.map(|v| v.into_iter().filter(|r| r.Kind() == Ok(kind)).collect()).unwrap_or_default()
    }

    fn radio_on(kind: RadioKind) -> Option<bool> {
        let r = radios(kind);
        if r.is_empty() {
            return None;
        }
        Some(r.iter().any(|r| r.State() == Ok(RadioState::On)))
    }

    fn set_radio(kind: RadioKind, on: bool) -> bool {
        com();
        // Without this the change is refused for a process with no package.
        if Radio::RequestAccessAsync().ok().and_then(|o| o.join().ok()) != Some(RadioAccessStatus::Allowed) {
            return false;
        }
        let r = radios(kind);
        let state = if on { RadioState::On } else { RadioState::Off };
        !r.is_empty() && r.iter().all(|r| r.SetStateAsync(state).ok().and_then(|o| o.join().ok()) == Some(RadioAccessStatus::Allowed))
    }

    pub fn set_wifi(on: bool) -> bool {
        set_radio(RadioKind::WiFi, on)
    }

    pub fn set_bt(on: bool) -> bool {
        set_radio(RadioKind::Bluetooth, on)
    }

    // ---- Night light (registry blob) ----

    const NIGHT_KEY: windows::core::PCWSTR = w!(
        "Software\\Microsoft\\Windows\\CurrentVersion\\CloudStore\\Store\\DefaultAccount\\Current\\default$windows.data.bluelightreduction.bluelightreductionstate\\windows.data.bluelightreduction.bluelightreductionstate"
    );

    fn night_read() -> Option<Vec<u8>> {
        let mut len = 0u32;
        unsafe { RegGetValueW(HKEY_CURRENT_USER, NIGHT_KEY, w!("Data"), RRF_RT_REG_BINARY, None, None, Some(&mut len)) }.ok().ok()?;
        if len == 0 || len > 4096 {
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        let mut got = len;
        unsafe { RegGetValueW(HKEY_CURRENT_USER, NIGHT_KEY, w!("Data"), RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr().cast()), Some(&mut got)) }
            .ok()
            .ok()?;
        buf.truncate(got as usize);
        Some(buf)
    }

    fn night_get() -> Option<bool> {
        night_state(&night_read()?)
    }

    pub fn set_night(on: bool) -> bool {
        let Some(cur) = night_read() else { return false };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let Some(new) = night_blob(&cur, on, now) else { return false };
        if new == cur {
            return true;
        }
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, NIGHT_KEY, w!("Data"), REG_BINARY.0, Some(new.as_ptr().cast()), new.len() as u32) }.is_ok()
    }

    // ---- Brightness: WMI on a laptop panel, DDC/CI on an external monitor ----

    fn wmi() -> Option<IWbemServices> {
        unsafe {
            let loc: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let svc = loc.ConnectServer(&BSTR::from("ROOT\\WMI"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None).ok()?;
            CoSetProxyBlanket(&svc, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)
                .ok()?;
            Some(svc)
        }
    }

    /// First instance of a WMI class, if the machine has one.
    fn wmi_first(svc: &IWbemServices, class: &str) -> Option<IWbemClassObject> {
        unsafe {
            let e = svc
                .ExecQuery(&BSTR::from("WQL"), &BSTR::from(format!("SELECT * FROM {class}")), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)
                .ok()?;
            let mut o = [None];
            let mut n = 0;
            e.Next(WBEM_INFINITE, &mut o, &mut n).ok().ok()?;
            o[0].take()
        }
    }

    fn wmi_brightness() -> Option<f32> {
        let svc = wmi()?;
        let o = wmi_first(&svc, "WmiMonitorBrightness")?;
        let mut v = VARIANT::default();
        unsafe { o.Get(w!("CurrentBrightness"), 0, &mut v, None, None) }.ok()?;
        // CurrentBrightness is a uint8 (VT_UI1), which the VARIANT conversions do not cover.
        let b = unsafe { (v.Anonymous.Anonymous.vt == VT_UI1).then(|| v.Anonymous.Anonymous.Anonymous.bVal) }?;
        Some(b as f32 / 100.0)
    }

    fn wmi_set(pct: i32) -> bool {
        let Some(svc) = wmi() else { return false };
        let Some(inst) = wmi_first(&svc, "WmiMonitorBrightnessMethods") else { return false };
        unsafe {
            let mut path = VARIANT::default();
            if inst.Get(w!("__PATH"), 0, &mut path, None, None).is_err() {
                return false;
            }
            let Ok(path) = BSTR::try_from(&path) else { return false };
            let mut class = None;
            if svc.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, Some(&mut class), None).is_err() {
                return false;
            }
            let mut sig = None;
            let Some(class) = class else { return false };
            if class.GetMethod(w!("WmiSetBrightness"), 0, &mut sig, std::ptr::null_mut()).is_err() {
                return false;
            }
            let Some(Ok(args)) = sig.map(|s| s.SpawnInstance(0)) else { return false };
            if args.Put(w!("Timeout"), 0, &VARIANT::from(1i32), 0).is_err() || args.Put(w!("Brightness"), 0, &VARIANT::from(pct), 0).is_err() {
                return false;
            }
            svc.ExecMethod(&path, &BSTR::from("WmiSetBrightness"), Default::default(), None, &args, None, None).is_ok()
        }
    }

    /// Frees the handles of the physical monitors however the scope ends.
    struct Phys(Vec<PHYSICAL_MONITOR>);
    impl Drop for Phys {
        fn drop(&mut self) {
            if !self.0.is_empty() {
                let _ = unsafe { DestroyPhysicalMonitors(&self.0) };
            }
        }
    }

    unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows::core::BOOL {
        (*(data.0 as *mut Vec<HMONITOR>)).push(h);
        true.into()
    }

    fn phys_monitors() -> Phys {
        let mut hs: Vec<HMONITOR> = Vec::new();
        let _ = unsafe { EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut hs as *mut _ as isize)) };
        let mut all = Phys(Vec::new());
        for h in hs {
            let mut n = 0u32;
            if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(h, &mut n) }.is_err() || n == 0 {
                continue;
            }
            let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
            if unsafe { GetPhysicalMonitorsFromHMONITOR(h, &mut v) }.is_ok() {
                all.0.extend(v);
            }
        }
        all
    }

    fn ddc_brightness() -> Option<f32> {
        let m = phys_monitors();
        m.0.iter().find_map(|p| {
            let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
            let ok = unsafe { GetMonitorBrightness(p.hPhysicalMonitor, &mut lo, &mut cur, &mut hi) } != 0;
            (ok && hi > lo).then(|| (cur.saturating_sub(lo)) as f32 / (hi - lo) as f32)
        })
    }

    fn ddc_set(v: f32) -> bool {
        let m = phys_monitors();
        let mut any = false;
        for p in &m.0 {
            let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
            if unsafe { GetMonitorBrightness(p.hPhysicalMonitor, &mut lo, &mut cur, &mut hi) } == 0 || hi <= lo {
                continue;
            }
            let target = lo + ((hi - lo) as f32 * v).round() as u32;
            any |= unsafe { SetMonitorBrightness(p.hPhysicalMonitor, target) } != 0;
        }
        any
    }

    pub fn set_brightness(v: f32) -> bool {
        com();
        let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { return false };
        // A laptop panel has no DDC; a desktop monitor has no WMI instance. Try the internal one first.
        wmi_set((v * 100.0).round() as i32) || ddc_set(v)
    }

    pub fn read() -> PcState {
        com();
        PcState {
            wifi: radio_on(RadioKind::WiFi),
            bt: radio_on(RadioKind::Bluetooth),
            night: night_get(),
            brightness: wmi_brightness().or_else(ddc_brightness),
        }
    }

    // ---- Notifications (UserNotificationListener) ----

    /// Polled, not subscribed: NotificationChanged does not work for a process with no package.
    fn listener() -> Option<(UserNotificationListener, Access)> {
        let l = UserNotificationListener::Current().ok()?;
        let mut st = l.GetAccessStatus().ok()?;
        if st == UserNotificationListenerAccessStatus::Unspecified {
            st = l.RequestAccessAsync().ok()?.join().ok()?;
        }
        let a = if st == UserNotificationListenerAccessStatus::Allowed { Access::Allowed } else { Access::Denied };
        Some((l, a))
    }

    pub fn notifications() -> (Access, Vec<WinNotif>) {
        com();
        let Some((l, access)) = listener() else { return (Access::Unsupported, Vec::new()) };
        if access != Access::Allowed {
            return (access, Vec::new());
        }
        let Some(list) = l.GetNotificationsAsync(NotificationKinds::Toast).ok().and_then(|o| o.join().ok()) else {
            return (Access::Unsupported, Vec::new());
        };
        let mut out: Vec<WinNotif> = list.into_iter().filter_map(|n| one(&n)).filter(|n| !n.aumid.starts_with(OWN_AUMID)).collect();
        out.sort_by(|a, b| b.time_ms.cmp(&a.time_ms));
        out.truncate(MAX_NOTIFS);
        (Access::Allowed, out)
    }

    fn one(n: &windows::UI::Notifications::UserNotification) -> Option<WinNotif> {
        let app = n.AppInfo().ok()?;
        let aumid = app.AppUserModelId().ok()?.to_string();
        let name = app.DisplayInfo().and_then(|d| d.DisplayName()).map(|s| s.to_string()).unwrap_or_default();
        let texts: Vec<String> = n
            .Notification()
            .and_then(|x| x.Visual())
            .and_then(|v| v.Bindings())
            .ok()
            .and_then(|b| b.into_iter().next())
            .and_then(|b| b.GetTextElements().ok())
            .map(|t| t.into_iter().filter_map(|e| e.Text().ok()).map(|s| s.to_string()).collect())
            .unwrap_or_default();
        // DateTime counts 100 ns from 1601; unix time from 1970.
        let time_ms = n.CreationTime().map_or(0, |t| t.UniversalTime / 10_000 - 11_644_473_600_000);
        Some(WinNotif {
            id: n.Id().ok()?,
            app: clip(&name),
            aumid,
            title: clip(texts.first().map_or("", |s| s)),
            text: clip(&texts.get(1..).unwrap_or(&[]).join("\n")),
            time_ms,
        })
    }

    pub fn remove_notification(id: u32) -> bool {
        com();
        listener().is_some_and(|(l, a)| a == Access::Allowed && l.RemoveNotification(id).is_ok())
    }

    pub fn clear_notifications() -> bool {
        com();
        listener().is_some_and(|(l, a)| a == Access::Allowed && l.ClearNotifications().is_ok())
    }

    // ---- Launching ----

    fn shell_open(target: &str) -> bool {
        let t = HSTRING::from(target);
        // No cmd in between: ShellExecute gets the target as one argument.
        let r = unsafe { ShellExecuteW(None, w!("open"), PCWSTR(t.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
        r.0 as isize > 32
    }

    pub fn open_app(aumid: &str) -> bool {
        valid_aumid(aumid) && shell_open(&format!("shell:AppsFolder\\{aumid}"))
    }

    /// Windows' own notification centre.
    pub fn open_center() -> bool {
        shell_open("ms-actioncenter:")
    }

    /// A page of Settings ("" is its front page).
    pub fn open_settings(page: &str) -> bool {
        (page.is_empty() || valid_page(page)) && shell_open(&format!("ms-settings:{page}"))
    }

    /// Windows' own snipping overlay: what Win + Shift + S opens (pick an area, it goes to the clipboard).
    pub fn open_snip() -> bool {
        shell_open("ms-screenclip:")
    }
}

#[cfg(not(windows))]
mod sys {
    use super::*;

    pub fn read() -> PcState {
        PcState::default()
    }
    pub fn set_wifi(_: bool) -> bool {
        false
    }
    pub fn set_bt(_: bool) -> bool {
        false
    }
    pub fn set_night(_: bool) -> bool {
        false
    }
    pub fn set_brightness(_: f32) -> bool {
        false
    }
    pub fn notifications() -> (Access, Vec<WinNotif>) {
        (Access::Unsupported, Vec::new())
    }
    pub fn remove_notification(_: u32) -> bool {
        false
    }
    pub fn clear_notifications() -> bool {
        false
    }
    pub fn open_app(_: &str) -> bool {
        false
    }
    pub fn open_center() -> bool {
        false
    }
    pub fn open_settings(_: &str) -> bool {
        false
    }
    pub fn open_snip() -> bool {
        false
    }
}

#[allow(unused_imports)] // until the island uses them
pub use sys::{clear_notifications, notifications, open_app, open_center, open_settings, open_snip, read, remove_notification, set_bt, set_brightness, set_night, set_wifi};

#[cfg(test)]
mod tests {
    use super::*;

    fn off() -> Vec<u8> {
        let mut v = NIGHT_HEAD.to_vec();
        v.extend_from_slice(&[0x87, 0x85, 0xa5, 0xcf, 0x06]);
        v.extend_from_slice(&NIGHT_MID);
        v.push(0x13);
        v.extend_from_slice(&NIGHT_MAGIC);
        v.extend_from_slice(&[0xd0, 0x0a, 0x02, 0xc6, 0x14, 0xb8, 0x8e, 0x9d, 0xa9, 0xd0, 0xaf, 0xae, 0xee, 0x01, 0x01]);
        v.extend_from_slice(&[0, 0, 0]);
        v
    }

    #[test]
    fn night_round_trip() {
        let now = 1_800_000_000u64;
        let on = night_blob(&off(), true, now).unwrap();
        assert_eq!((off().len(), on.len()), (41, 43));
        assert_eq!(on[18], 0x15);
        assert_eq!(night_state(&on), Some(true));
        // The timestamp is the varint of `now`.
        let ts = (0..5).fold(0u64, |a, i| a | ((on[10 + i] & 0x7f) as u64) << (7 * i));
        assert_eq!(ts, now);
        let back = night_blob(&on, false, now).unwrap();
        assert_eq!(night_state(&back), Some(false));
        assert_eq!((&back[15..], back.len()), (&off()[15..], 41), "what Windows remembers besides is kept");
    }

    #[test]
    fn night_never_switched_gets_the_whole_record() {
        // Read from a computer where it never was.
        let mut never = off()[..23].to_vec();
        never[18] = 0x05;
        never.extend_from_slice(&[0, 0, 0, 0]);
        assert_eq!(night_state(&never), Some(false));
        let on = night_blob(&never, true, 1_800_000_000).unwrap();
        assert_eq!((on.len(), on[18], night_state(&on)), (43, 0x15, Some(true)));
        let back = night_blob(&on, false, 1_800_000_000).unwrap();
        assert_eq!((back.len(), night_state(&back)), (41, Some(false)));
    }

    #[test]
    fn night_same_state_is_untouched() {
        assert_eq!(night_blob(&off(), false, 1_800_000_000), Some(off()));
    }

    #[test]
    fn night_rejects_unknown() {
        let mut b = off();
        b[18] = 0x07;
        assert_eq!(night_blob(&b, true, 1), None);
        assert_eq!(night_blob(&off()[..20], true, 1), None);
        let mut b = off();
        b[0] = 0;
        assert_eq!(night_blob(&b, true, 1), None);
        let mut b = off();
        b.push(0);
        assert_eq!(night_blob(&b, true, 1), None);
        let mut b = off();
        b[14] |= 0x80;
        assert_eq!(night_blob(&b, true, 1), None);
        assert_eq!(night_blob(&[], true, 1), None);
    }

    #[test]
    fn launch_inputs_are_validated() {
        assert!(valid_aumid("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(!valid_aumid(""));
        assert!(!valid_aumid("a\"b"));
        assert!(!valid_aumid("a\\b"));
        assert!(!valid_aumid("a b"));
        assert!(!valid_aumid("a&b"));
        assert!(valid_page("network-wifi"));
        assert!(!valid_page("Network"));
        assert!(!valid_page("a:b"));
        assert!(!valid_page(""));
    }

    #[test]
    fn clip_counts_chars() {
        assert_eq!(clip(&"ñ".repeat(400)).chars().count(), 300);
    }

    /// Switches what `ALERO_LIVE` names (wifi, bt, night, bright) and puts it back, whatever happens.
    #[cfg(windows)]
    #[test]
    #[ignore = "changes this computer for a moment"]
    fn live_switch() {
        use std::time::Duration;
        let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
        let what = std::env::var("ALERO_LIVE").unwrap_or_default();
        struct Back<F: Fn()>(F);
        impl<F: Fn()> Drop for Back<F> {
            fn drop(&mut self) {
                (self.0)();
            }
        }
        let was = read();
        println!("before {was:?}");
        let flip = |get: fn(&PcState) -> Option<bool>, set: fn(bool) -> bool, hold: u64| {
            let Some(on) = get(&was) else { return println!("{what}: not here") };
            let _back = Back(|| println!("{what}: put back {}", set(on)));
            println!("{what}: set {} -> {}", !on, set(!on));
            wait(hold);
            println!("{what}: reads {:?}", get(&read()));
        };
        match what.as_str() {
            "wifi" => flip(|s| s.wifi, set_wifi, 1500),
            "bt" => flip(|s| s.bt, set_bt, 1500),
            "night" => flip(|s| s.night, set_night, std::env::var("ALERO_HOLD").ok().and_then(|h| h.parse().ok()).unwrap_or(4000)),
            "bright" => {
                let Some(v) = was.brightness else { return println!("no brightness") };
                let _back = Back(|| println!("put back {}", set_brightness(v)));
                let to = if v > 0.5 { v - 0.2 } else { v + 0.2 };
                println!("set {to} -> {}", set_brightness(to));
                wait(1500);
                println!("reads {:?}", read().brightness);
            }
            _ => {}
        }
        wait(2500);
        println!("after {:?}", read());
    }

    /// Reads only. `cargo test --locked -p pb-daemon winctl -- --ignored --nocapture --test-threads=1`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_reads() {
        use std::time::Instant;
        use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
        use windows::Win32::System::Threading::GetCurrentProcess;
        let mem = || {
            let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
            c.cb = std::mem::size_of_val(&c) as u32;
            let _ = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut _, c.cb) };
            c.PrivateUsage / 1024
        };
        let t = Instant::now();
        let s = read();
        println!("read {:?} in {} ms", s, t.elapsed().as_millis());
        let t = Instant::now();
        let (a, n) = notifications();
        println!("notifications {:?} x{} in {} ms", a, n.len(), t.elapsed().as_millis());
        for x in n.iter().take(5) {
            println!("  {} | {} | {} | {} | {}", x.id, x.aumid, x.app, x.title, x.time_ms);
        }
        // Twice: the first round pays for the one-off loading of the system libraries.
        for _ in 0..2 {
            let before = mem();
            let t = Instant::now();
            for _ in 0..50 {
                read();
            }
            println!("50x read: {} ms, private {} -> {} KB", t.elapsed().as_millis(), before, mem());
        }
        for _ in 0..2 {
            let before = mem();
            let t = Instant::now();
            for _ in 0..50 {
                notifications();
            }
            println!("50x notifications: {} ms, private {} -> {} KB", t.elapsed().as_millis(), before, mem());
        }
    }
}

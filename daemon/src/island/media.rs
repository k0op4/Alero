//! Which players reach the island: anything that plays something to listen to or watch, from any app or website
//! (Spotify, Sonora, a web player, YouTube…), except short-video feeds (TikTok, Reels, Shorts) and messaging or call
//! apps, whose voice notes and calls are not something to listen to.

/// Apps and sites whose sound is not for listening: short-video feeds, messaging and calls.
const NOT_FOR_LISTENING: &[&str] = &[
    "whatsapp", "tiktok", "musically", "com.ss.android.ugc", "douyin", "instagram", "facebook", "snapchat",
    "telegram", "signal", "messenger", "discord", "teams", "zoom", "skype", "slack",
];

fn not_for_listening(s: &str) -> bool {
    let s = s.to_lowercase();
    NOT_FOR_LISTENING.iter().any(|n| s.contains(n))
}

/// A short clip tagged as one in its title (YouTube Shorts, reels reposted elsewhere).
fn short_clip(title: &str) -> bool {
    let t = title.to_lowercase();
    t.split_whitespace().any(|w| ["#shorts", "#short", "#reels", "#reel", "#tiktok"].contains(&w))
}

/// A player (an app here, or the phone's package) whose sessions may show. Browsers too: on the computer their page
/// is checked by [`approved_pc`].
pub fn native_allowed(app: &str) -> bool {
    let a = app.trim();
    !a.is_empty() && !a.eq_ignore_ascii_case("unknown") && !not_for_listening(a)
}

/// The phone's session, which comes without its page: the app and the title decide.
pub fn phone_allowed(pkg: &str, title: &str) -> bool {
    native_allowed(pkg) && !short_clip(title)
}

fn browser_exe(app: &str) -> Option<&'static str> {
    [("chrome", "chrome.exe"), ("msedge", "msedge.exe"), ("microsoftedge", "msedge.exe"),
        ("firefox", "firefox.exe"), ("brave", "brave.exe"), ("vivaldi", "vivaldi.exe"), ("opera", "opera.exe")]
        .into_iter().find_map(|(id, exe)| app.contains(id).then_some(exe))
}

/// The page's site as a name ("YouTube"), or None for a short-video feed, a messaging site or a short's page.
fn url_site(url: &str) -> Option<String> {
    let u = url.to_ascii_lowercase();
    let rest = u.split_once("://").map_or(u.as_str(), |(_, r)| r);
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let host = host.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("").trim_end_matches('.');
    if not_for_listening(host) || ["/shorts/", "/reel/", "/reels/"].iter().any(|p| path.contains(p)) {
        return None;
    }
    let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("m.")).unwrap_or(host);
    Some(match host {
        "youtube.com" | "youtu.be" => "YouTube",
        "music.youtube.com" => "YouTube Music",
        "open.spotify.com" | "spotify.com" => "Spotify",
        "soundcloud.com" => "SoundCloud",
        "twitch.tv" => "Twitch",
        other => other,
    }.to_string())
}

/// For a browser caption that shows this session ("Song - YouTube - Google Chrome"), the site's part ("YouTube"),
/// or "" when the caption names no site (a web app's own window). None when the caption is another page.
fn caption_site(caption: &str, title: &str, artist: &str) -> Option<String> {
    let norm = caption.replace(['—', '–', '|'], " - ");
    let parts: Vec<&str> = norm.split(" - ").map(str::trim).filter(|p| !p.is_empty()).collect();
    let keys: Vec<String> = [title, artist].iter().map(|s| s.trim().to_lowercase()).filter(|s| s.chars().count() >= 3).collect();
    // The page's title can itself hold " - " (song - artist): the site follows the last part that is the session's.
    let last = (0..parts.len()).rev().find(|&i| {
        let p = parts[i].to_lowercase();
        let upto = parts[..=i].join(" - ").to_lowercase();
        keys.iter().any(|k| p == *k || p.starts_with(&format!("{k} ")) || p.ends_with(&format!(" {k}")) || (k.contains(" - ") && upto.ends_with(k.as_str())))
    })?;
    // Then the site, then the browser's own name (Edge adds "and 2 more pages" and the profile in between).
    let rest = &parts[last + 1..];
    let site = if rest.len() >= 2 { rest[0] } else { "" };
    let site = [" and ", " y "].iter().fold(site, |s, sep| s.split(sep).next().unwrap_or(s));
    Some(site.to_string())
}

/// Whether this computer's session shows, and with which site: None leaves it out; Some(site) shows it, `site`
/// being the website's name when a browser plays it ("" otherwise).
pub fn approved_pc(m: &crate::sys::Media) -> Option<String> {
    if !native_allowed(&m.app) || short_clip(&m.title) {
        return None;
    }
    // A messaging site playing a voice note names the session after itself ("(3) WhatsApp").
    if m.artist.trim().is_empty() && not_for_listening(&m.title) {
        return None;
    }
    let Some(exe) = browser_exe(&m.app.to_lowercase()) else { return Some(String::new()) };
    if !m.source_url.is_empty() {
        return url_site(&m.source_url);
    }
    match browser_window(exe, &m.title, &m.artist) {
        Some(site) if not_for_listening(&site) => None,
        Some(site) => Some(site),
        // The tab that plays is not the one on screen: nothing says it is a feed, so it shows.
        None => Some(String::new()),
    }
}

#[cfg(not(windows))]
fn browser_window(_exe: &str, _title: &str, _artist: &str) -> Option<String> { None }

/// The site part of the caption of `exe`'s visible window that shows this session.
#[cfg(windows)]
fn browser_window(exe: &str, title: &str, artist: &str) -> Option<String> {
    use std::collections::HashMap;
    use windows::core::{BOOL, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible};
    struct Search<'a> { exe: &'a str, title: &'a str, artist: &'a str, found: Option<String>, pids: HashMap<u32, bool> }
    unsafe extern "system" fn visit(hwnd: HWND, arg: LPARAM) -> BOOL {
        let s = &mut *(arg.0 as *mut Search<'_>);
        if !IsWindowVisible(hwnd).as_bool() { return BOOL(1); }
        let mut caption = [0u16; 2048];
        let n = GetWindowTextW(hwnd, &mut caption) as usize;
        if n == 0 { return BOOL(1); }
        let Some(site) = caption_site(&String::from_utf16_lossy(&caption[..n]), s.title, s.artist) else { return BOOL(1) };
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let owned = *s.pids.entry(pid).or_insert_with(|| {
            let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
            let mut path = [0u16; 4096];
            let mut n = path.len() as u32;
            let read = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut n).is_ok();
            let _ = CloseHandle(handle);
            read && String::from_utf16_lossy(&path[..n as usize]).rsplit('\\').next().is_some_and(|p| p.eq_ignore_ascii_case(s.exe))
        });
        if owned { s.found = Some(site); }
        BOOL((!owned) as i32)
    }
    let mut search = Search { exe, title, artist, found: None, pids: HashMap::new() };
    unsafe { let _ = EnumWindows(Some(visit), LPARAM(&mut search as *mut _ as isize)); }
    search.found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(app: &str, url: &str, title: &str, artist: &str) -> crate::sys::Media {
        crate::sys::Media { app: app.into(), source_url: url.into(), title: title.into(), artist: artist.into(), playing: true, position_ms: 0, duration_ms: 0, actions: 0, speed: 1.0 }
    }

    #[test]
    fn any_player_shows_but_feeds_and_messaging() {
        for app in ["Spotify.exe", "Sonora.exe", "Spotifast", "com.spotify.music", "com.google.android.youtube", "YouTube Music",
            "Chrome._crx_abcdef", "MSEdge", "com.android.chrome", "org.videolan.vlc", "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"] {
            assert!(native_allowed(app), "{app}");
        }
        for app in ["WhatsApp.exe", "com.whatsapp", "com.whatsapp.w4b", "com.zhiliaoapp.musically", "com.ss.android.ugc.trill",
            "TikTok", "com.instagram.android", "com.facebook.katana", "Discord", "Telegram Desktop", "unknown", ""] {
            assert!(!native_allowed(app), "{app}");
        }
    }

    #[test]
    fn shorts_are_left_out_by_their_tag() {
        assert!(short_clip("Funny cat #shorts"));
        assert!(short_clip("#Short trick"));
        assert!(!short_clip("Shorts - Song by Band"));
        assert!(!phone_allowed("com.google.android.youtube", "Wait for it #shorts"));
        assert!(phone_allowed("com.google.android.youtube", "Full concert"));
    }

    #[test]
    fn pages_name_their_site_and_feeds_are_left_out() {
        assert_eq!(url_site("https://www.youtube.com/watch?v=1").as_deref(), Some("YouTube"));
        assert_eq!(url_site("https://music.youtube.com/watch?v=1").as_deref(), Some("YouTube Music"));
        assert_eq!(url_site("https://sonora.example/app").as_deref(), Some("sonora.example"));
        for url in ["https://www.youtube.com/shorts/abc", "https://www.instagram.com/reel/x", "https://www.tiktok.com/@a/video/1",
            "https://web.whatsapp.com/", "https://m.facebook.com/reel/1"] {
            assert_eq!(url_site(url), None, "{url}");
        }
    }

    #[test]
    fn a_browser_caption_gives_the_site_of_the_playing_session() {
        assert_eq!(caption_site("My song - YouTube - Google Chrome", "My song", "Channel").as_deref(), Some("YouTube"));
        assert_eq!(caption_site("My song - Artist — Spotify — Mozilla Firefox", "My song", "Artist").as_deref(), Some("Spotify"));
        assert_eq!(caption_site("SomeChannel - Twitch - Microsoft Edge", "Live broadcast", "SomeChannel").as_deref(), Some("Twitch"));
        assert_eq!(caption_site("My song - YouTube and 2 more pages - Personal - Microsoft Edge", "My song", "").as_deref(), Some("YouTube"));
        assert_eq!(caption_site("My song - TikTok - Google Chrome", "My song", "").as_deref(), Some("TikTok"));
        assert_eq!(caption_site("Song - Live - YouTube - Google Chrome", "Song - Live", "").as_deref(), Some("YouTube"));
        assert_eq!(caption_site("Sonora", "My song", "Artist"), None);
        assert_eq!(caption_site("Inbox - Gmail - Google Chrome", "My song", "Artist"), None);
    }

    #[test]
    fn this_computers_sessions() {
        assert_eq!(approved_pc(&pc("Sonora.exe", "", "Song", "Artist")).as_deref(), Some(""));
        assert_eq!(approved_pc(&pc("WhatsApp.exe", "", "Voice note", "")), None);
        assert_eq!(approved_pc(&pc("firefox", "https://www.youtube.com/watch?v=1", "Video", "Channel")).as_deref(), Some("YouTube"));
        assert_eq!(approved_pc(&pc("firefox", "https://www.youtube.com/shorts/1", "Clip", "Channel")), None);
        assert_eq!(approved_pc(&pc("firefox", "", "(3) WhatsApp", "")), None);
        assert_eq!(approved_pc(&pc("Spotify.exe", "", "Trick #shorts", "A")), None);
    }
}

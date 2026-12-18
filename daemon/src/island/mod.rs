//! Alero Island: the overlay that drops from the top edge of the screen when the pointer goes there.
//!
//! `ui` is the whole behaviour and look, with no operating system in it; `run` is the loop; `win` and `x11` are the
//! platform windows. Settings come from `island.json` (written by the app's Ajustes), see `config`.

pub mod adb;
mod airdrop;
pub mod config;
pub mod fluent;
pub mod gfx;
pub mod link;
pub mod media;
pub mod model;
mod mosaic;
pub mod motion;
pub mod pc;
pub mod run;
pub mod stats;
pub mod tools;
pub mod ui;
pub mod winctl;

#[cfg(windows)]
mod win;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_os = "linux")]
mod x11;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;

use pb_core::engine::{Engine, PeerView};
use serde_json::{json, Value};

pub use run::Handle;
use run::{Ctx, Exec, Msg};
use ui::Cmd;

use crate::lang::t;

/// The engine side of the island's buttons.
struct EngineExec {
    engine: Arc<Engine>,
    show: Box<dyn Fn() + Send + Sync>,
    /// Hands a phone control to the app window (peer id, control), starting the window if none is open.
    app: Box<dyn Fn(&str, &str) + Send + Sync>,
}

impl EngineExec {
    fn send(&self, peer: &Option<String>, kind: &str, body: Value) -> Option<(bool, String, String)> {
        let Some(p) = peer else {
            return Some((false, t("Sin teléfono conectado", "No phone connected").into(), t("Conecta un teléfono para usar esto.", "Connect a phone to use this.").into()));
        };
        self.engine.send_message(p, kind, body).err().map(|e| (false, t("No se pudo enviar", "Could not send").into(), e))
    }
}

impl Exec for EngineExec {
    fn peers(&self) -> Vec<PeerView> {
        self.engine.peers()
    }

    fn source(&self, id: &str) -> Option<PathBuf> {
        self.engine.transfer_source(id)
    }

    fn copied(&self, seen: &mut u32) -> Option<String> {
        crate::platform::copied_text(seen)
    }

    fn run(&self, cmd: Cmd, ctx: &Ctx) -> Option<(bool, String, String)> {
        match cmd {
            Cmd::OpenApp => (self.show)(),
            Cmd::PcMedia(k) => {
                crate::sys::media_key(k);
            }
            Cmd::PhoneMedia(k) => return self.send(&ctx.phone, "pb.x.media.cmd", json!({"action": k})),
            Cmd::Respond { id, accept } => self.engine.respond_transfer(&id, accept),
            Cmd::Cancel(id) => self.engine.cancel_transfer(&id),
            Cmd::CallAction(a) => return self.send(&ctx.call_peer, "pb.x.call.cmd", json!({"action": a})),
            Cmd::Phone { what, body } => return self.send(&ctx.phone, &format!("pb.x.phone.{what}"), body),
            Cmd::CopyText(text) => crate::platform::set_clipboard(&text),
            Cmd::SendClipboard => {
                let text = crate::platform::get_clipboard();
                if text.is_empty() {
                    return Some((false, t("El portapapeles está vacío", "The clipboard is empty").into(), String::new()));
                }
                let text: String = text.chars().take(60000).collect();
                return self.send(&ctx.target, "pb.x.clip", json!({"text": text}));
            }
            Cmd::SendFiles(paths) => {
                let Some(peer) = &ctx.target else { return None };
                let mut failed: Option<(String, String)> = None;
                for p in paths {
                    if let Err(e) = self.engine.send_file(peer, &p, None) {
                        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let why = if p.is_dir() { t("Las carpetas no se pueden enviar todavía.", "Folders cannot be sent yet.").to_string() } else { e };
                        failed.get_or_insert((name, why));
                    }
                }
                return failed.map(|(name, why)| (false, name, why));
            }
            // A background question: if it fails, the phone's next change brings the state anyway.
            Cmd::AskMedia => {
                let _ = self.send(&ctx.phone, "pb.x.media.request", json!({}));
            }
            Cmd::App(what) => {
                let Some(p) = &ctx.phone else {
                    return Some((false, t("Sin teléfono conectado", "No phone connected").into(), String::new()));
                };
                (self.app)(p, what);
            }
            Cmd::PcSeek(ms) => {
                crate::sys::media_seek(ms);
            }
            Cmd::PhoneSeek(ms) => return self.send(&ctx.phone, "pb.x.media.cmd", json!({"action": "seek", "position": ms})),
            Cmd::PcVolume(v) => {
                crate::sys::set_volume(v);
            }
            // Without a phone: every paired one is looked for again, now.
            Cmd::Sync => {
                let mine: Vec<_> = self.engine.peers().into_iter().filter(|p| p.trusted).collect();
                if mine.is_empty() {
                    return Some((false, t("Ningún dispositivo vinculado", "No paired device").into(), t("Abre Alero para vincular uno", "Open Alero to pair one").into()));
                }
                let failed = mine.iter().filter(|p| p.state != pb_core::engine::PeerState::Connected).filter_map(|p| self.engine.connect(&p.id).err()).next();
                return Some(match failed {
                    Some(e) => (false, t("No se pudo sincronizar", "Could not sync").into(), e),
                    None => (true, t("Buscando tus dispositivos", "Looking for your devices").into(), t("Se conectarán en cuanto respondan", "They connect as soon as they answer").into()),
                });
            }
            Cmd::NotifRead { key, peer } => return self.send(&peer, "pb.x.notif.action", json!({"key": key, "action": "read"})),
            Cmd::NotifReply { key, peer, text } => {
                let request = format!("island-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
                return self.send(&peer, "pb.x.notif.reply", json!({"key": key, "text": text, "request": request}));
            }
            Cmd::OpenFile(p) => crate::platform::open_path(&p),
            Cmd::ShowFile(p) => crate::platform::show_in_folder(&p),
            Cmd::Discard(p) => {
                if let Err(e) = std::fs::remove_file(&p) {
                    return Some((false, t("No se pudo descartar", "Could not discard").into(), e.to_string()));
                }
                return Some((true, t("Archivo descartado", "File discarded").into(), t("Solo se borró la copia del ordenador", "Only the computer's copy was deleted").into()));
            }
            // run.rs carries these out itself.
            Cmd::Chime | Cmd::AskPc | Cmd::PcSet(..) | Cmd::PcBrightness(_) | Cmd::PcSettings(_) | Cmd::WinDismiss(_) | Cmd::WinClear | Cmd::WinCenter | Cmd::WinOpen(_) => {}
            Cmd::Beep | Cmd::Adb { .. } | Cmd::AskPcVolume | Cmd::PcMute { .. } | Cmd::PcPower(_) | Cmd::PcShot | Cmd::Lyrics { .. } | Cmd::SaveLyrics(_) | Cmd::Keyboard(_) | Cmd::Thumb { .. } | Cmd::BatchThumb { .. } => {}
        }
        None
    }
}

/// The channel the engine's events travel by. Make it before the engine starts, so nothing is lost.
pub fn channel() -> (Handle, Receiver<Msg>, Sender<Msg>) {
    run::channel()
}

/// Starts the island's thread. It idles (and costs next to nothing) while the island is turned off.
pub fn spawn(rx: Receiver<Msg>, tx: Sender<Msg>, data: PathBuf, engine: Arc<Engine>, show: Box<dyn Fn() + Send + Sync>, app: Box<dyn Fn(&str, &str) + Send + Sync>) {
    let exec = Box::new(EngineExec { engine, show, app });
    let _ = std::thread::Builder::new().name("island".into()).spawn(move || {
        let host: Option<Box<dyn run::Host>> = make_host();
        match host {
            Some(h) => run::run(h, rx, tx, data, exec),
            None => eprintln!("alero island: sin ventana disponible en este sistema"),
        }
    });
}

#[cfg(windows)]
fn make_host() -> Option<Box<dyn run::Host>> {
    win::WinHost::new().map(|h| Box::new(h) as Box<dyn run::Host>)
}

#[cfg(target_os = "linux")]
fn make_host() -> Option<Box<dyn run::Host>> {
    // A Wayland session gets the native layer-shell host (XWayland cannot see the pointer over Wayland windows);
    // where the compositor has no layer shell (GNOME) or on X11, the X11 one.
    wayland::WaylandHost::new().map(|h| Box::new(h) as Box<dyn run::Host>).or_else(|| x11::X11Host::new().map(|h| Box::new(h) as Box<dyn run::Host>))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn make_host() -> Option<Box<dyn run::Host>> {
    None
}

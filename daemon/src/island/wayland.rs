//! Alero Island's window on Wayland: a `wlr-layer-shell` surface anchored to the top edge (KWin, Sway, Hyprland, ...).
//!
//! A Wayland client cannot ask where the pointer is, only hear about it while it is over one of its own surfaces. So
//! the surface is never absent: at rest it is a transparent strip (SENSOR_W x SENSOR_H logical pixels) at the top of
//! the screen that only listens for the pointer; while the island is shown it grows to the whole canvas and takes the
//! mouse only where it is drawn. `cursor()` reports the pointer from those events (or a point far from the island
//! when it is elsewhere). Files dropped on it arrive through `wl_data_device`.
//! shortcut: no keyboard (typing a reply in the island needs xkbcommon), no global hotkey, and the surface lives on the
//! output the compositor picks, upgrade when someone asks for the island on a second screen under Wayland.

use std::io::Read;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_data_device, wl_data_device_manager, wl_data_offer, wl_output, wl_pointer, wl_region, wl_registry, wl_seat,
    wl_shm, wl_shm_pool, wl_surface,
};
use wayland_client::backend::WaylandError;
use wayland_client::{event_created_child, Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::wp::cursor_shape::v1::client::{wp_cursor_shape_device_v1, wp_cursor_shape_manager_v1};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

use super::run::{Host, HostEvent, Rect};
use super::ui::Drag;
use super::x11::{opaque_bounds, parse_uri_list, union, Bounds};

/// The resting strip that listens for the pointer, in logical pixels. Wider than the zone (220 by default) so a wider
/// zone setting still fits; thin so it takes next to no clicks from the window below.
const SENSOR_W: i32 = 640;
const SENSOR_H: i32 = 3;
const BTN_LEFT: u32 = 0x110;
const URI_LIST: &str = "text/uri-list";

/// One monitor as the compositor describes it.
struct Out {
    name: u32,
    wl: Option<wl_output::WlOutput>,
    geo: (i32, i32),
    /// Current mode in physical pixels.
    mode: (i32, i32),
    int_scale: i32,
    lpos: Option<(i32, i32)>,
    lsize: Option<(i32, i32)>,
}

impl Out {
    /// Physical pixels per logical pixel: the real (fractional) scale when xdg-output tells the logical size.
    fn scale(&self) -> f32 {
        match self.lsize {
            Some((lw, _)) if lw > 0 && self.mode.0 > 0 => (self.mode.0 as f32 / lw as f32).clamp(0.75, 4.0),
            _ => self.int_scale.max(1) as f32,
        }
    }
    fn pos(&self) -> (i32, i32) {
        self.lpos.unwrap_or(self.geo)
    }
    fn size_logical(&self) -> (i32, i32) {
        let s = self.int_scale.max(1);
        self.lsize.unwrap_or((self.mode.0 / s, self.mode.1 / s))
    }
    /// The monitor in physical pixels, the space the island works in.
    fn rect(&self) -> Rect {
        let s = self.scale();
        let ((x, y), (w, h)) = (self.pos(), self.size_logical());
        let p = |v: i32| (v as f32 * s).round() as i32;
        (p(x), p(y), p(x + w), p(y + h))
    }
}

/// A drag in progress over the surface.
struct Dnd {
    offer: wl_data_offer::WlDataOffer,
    accepts: bool,
    pos: (f64, f64),
}

#[derive(Default)]
struct OfferData(Mutex<Vec<String>>);

#[derive(Default)]
struct App {
    outs: Vec<Out>,
    entered: Option<wl_output::WlOutput>,
    configures: u32,
    closed: bool,
    shape_mgr: Option<wp_cursor_shape_manager_v1::WpCursorShapeManagerV1>,
    shape_dev: Option<wp_cursor_shape_device_v1::WpCursorShapeDeviceV1>,
    /// Pointer in the surface's logical pixels while it is over it.
    ptr: Option<(f64, f64)>,
    btn: bool,
    events: Vec<HostEvent>,
    frame_pending: bool,
    dnd: Option<Dnd>,
}

/// A shared-memory picture the compositor reads: ARGB8888, premultiplied.
struct Buf {
    wl: wl_buffer::WlBuffer,
    ptr: *mut u8,
    len: usize,
    w: u32,
    h: u32,
    busy: Arc<AtomicBool>,
    /// What this buffer has drawn: outside of it the pixels are transparent.
    last: Option<Bounds>,
}

impl Drop for Buf {
    fn drop(&mut self) {
        self.wl.destroy();
        unsafe { libc::munmap(self.ptr as *mut _, self.len) };
    }
}

fn make_buf(shm: &wl_shm::WlShm, qh: &QueueHandle<App>, w: u32, h: u32) -> Option<Buf> {
    let len = (w as usize) * (h as usize) * 4;
    let raw = unsafe { libc::memfd_create(c"alero-island".as_ptr(), libc::MFD_CLOEXEC) };
    if raw < 0 || len == 0 {
        return None;
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    if unsafe { libc::ftruncate(fd.as_raw_fd(), len as libc::off_t) } != 0 {
        return None;
    }
    let ptr = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd.as_raw_fd(), 0) };
    if ptr == libc::MAP_FAILED {
        return None;
    }
    let pool = shm.create_pool(fd.as_fd(), len as i32, qh, ());
    let busy = Arc::new(AtomicBool::new(false));
    let wl = pool.create_buffer(0, w as i32, h as i32, (w * 4) as i32, wl_shm::Format::Argb8888, qh, busy.clone());
    pool.destroy();
    Some(Buf { wl, ptr: ptr as *mut u8, len, w, h, busy, last: None })
}

pub struct WaylandHost {
    conn: Connection,
    queue: EventQueue<App>,
    qh: QueueHandle<App>,
    app: App,
    compositor: wl_compositor::WlCompositor,
    shm: wl_shm::WlShm,
    surface: wl_surface::WlSurface,
    layer: zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    viewport: wp_viewport::WpViewport,
    bufs: Vec<Buf>,
    /// One transparent pixel, stretched by the viewport to the resting strip.
    blank: Buf,
    next: usize,
    /// Surface size and its distance from the output's top-left corner, in logical pixels.
    size: (i32, i32),
    margin: (i32, i32),
    /// Is the surface the whole canvas (true) or the resting strip (false)?
    canvas: bool,
    /// Physical x of the canvas centre the last time it was shown: where the strip sits when it is hidden.
    centre: Option<i32>,
    /// The opaque part of the last frame, in buffer pixels.
    bounds: Option<Bounds>,
    dead: bool,
}

impl WaylandHost {
    pub fn new() -> Option<Self> {
        if !crate::linux::is_wayland() {
            return None;
        }
        let conn = Connection::connect_to_env().ok()?;
        let (globals, mut queue) = registry_queue_init::<App>(&conn).ok()?;
        let qh = queue.handle();
        let compositor: wl_compositor::WlCompositor = globals.bind(&qh, 4..=6, ()).ok()?;
        let shm: wl_shm::WlShm = globals.bind(&qh, 1..=1, ()).ok()?;
        // Without layer shell or a viewport (GNOME's Mutter has no layer shell) there is no island here.
        let layer_shell: zwlr_layer_shell_v1::ZwlrLayerShellV1 = globals.bind(&qh, 1..=4, ()).ok()?;
        let viewporter: wp_viewporter::WpViewporter = globals.bind(&qh, 1..=1, ()).ok()?;
        let mut app = App::default();
        app.shape_mgr = globals.bind(&qh, 1..=2, ()).ok();
        let xdg_mgr: Option<zxdg_output_manager_v1::ZxdgOutputManagerV1> = globals.bind(&qh, 1..=3, ()).ok();
        for g in globals.contents().clone_list() {
            if g.interface == "wl_output" {
                let wl: wl_output::WlOutput = globals.registry().bind(g.name, g.version.min(4), &qh, g.name);
                app.outs.push(Out { name: g.name, wl: Some(wl), geo: (0, 0), mode: (0, 0), int_scale: 1, lpos: None, lsize: None });
            }
        }
        let seat: Option<wl_seat::WlSeat> = globals.bind(&qh, 1..=7, ()).ok();
        // Kept alive by the connection; its events are the drops.
        let _device = seat.as_ref().and_then(|s| globals.bind::<wl_data_device_manager::WlDataDeviceManager, _, _>(&qh, 1..=3, ()).ok().map(|m| m.get_data_device(s, &qh, ())));
        queue.roundtrip(&mut app).ok()?;
        if let Some(m) = &xdg_mgr {
            for o in &app.outs {
                if let Some(wl) = &o.wl {
                    m.get_xdg_output(wl, &qh, o.name);
                }
            }
            queue.roundtrip(&mut app).ok()?;
        }
        if app.outs.is_empty() {
            return None;
        }

        let surface = compositor.create_surface(&qh, ());
        let viewport = viewporter.get_viewport(&surface, &qh, ());
        let layer = layer_shell.get_layer_surface(&surface, None, zwlr_layer_shell_v1::Layer::Top, "alero-island".into(), &qh, ());
        layer.set_anchor(zwlr_layer_surface_v1::Anchor::Top | zwlr_layer_surface_v1::Anchor::Left);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(zwlr_layer_surface_v1::KeyboardInteractivity::None);
        let first = &app.outs[0];
        let left = (first.size_logical().0 - SENSOR_W) / 2;
        layer.set_size(SENSOR_W as u32, SENSOR_H as u32);
        layer.set_margin(0, 0, 0, left.max(0));
        surface.commit();
        let t = Instant::now();
        while app.configures == 0 && t.elapsed() < Duration::from_secs(2) {
            queue.roundtrip(&mut app).ok()?;
        }
        if app.configures == 0 {
            return None;
        }
        let blank = make_buf(&shm, &qh, 1, 1)?;
        let mut host = Self {
            conn, queue, qh, app, compositor, shm, surface, layer, viewport, bufs: Vec::new(), blank, next: 0,
            size: (SENSOR_W, SENSOR_H), margin: (left.max(0), 0), canvas: false, centre: None, bounds: None, dead: false,
        };
        host.attach_strip();
        Some(host)
    }

    /// The monitor the surface is on (the first until the compositor says which).
    fn out(&self) -> Option<&Out> {
        self.app.entered.as_ref().and_then(|e| self.app.outs.iter().find(|o| o.wl.as_ref() == Some(e))).or(self.app.outs.first())
    }

    /// Waits up to `ms` for the compositor and handles what came.
    fn wait(&mut self, ms: u64) {
        if self.dead {
            std::thread::sleep(Duration::from_millis(ms.min(20)));
            return;
        }
        let _ = self.conn.flush();
        if let Some(guard) = self.queue.prepare_read() {
            let mut fd = libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
            let n = unsafe { libc::poll(&mut fd, 1, ms.min(i32::MAX as u64) as i32) };
            if n > 0 {
                match guard.read() {
                    Err(WaylandError::Io(e)) if e.kind() != std::io::ErrorKind::WouldBlock => self.dead = true,
                    Err(WaylandError::Protocol(_)) => self.dead = true,
                    _ => {}
                }
            }
        }
        if self.queue.dispatch_pending(&mut self.app).is_err() || self.app.closed {
            self.dead = true;
        }
        if self.dead {
            eprintln!("alero island: la conexión con Wayland se cerró");
        }
    }

    /// Moves/resizes the surface; a new size waits for the compositor's answer before the next picture.
    fn relayout(&mut self, size: (i32, i32), margin: (i32, i32)) {
        if size == self.size && margin == self.margin {
            return;
        }
        let before = self.app.configures;
        if size != self.size {
            self.layer.set_size(size.0 as u32, size.1 as u32);
        }
        if margin != self.margin {
            self.layer.set_margin(margin.1, 0, 0, margin.0);
        }
        let resized = size != self.size;
        self.size = size;
        self.margin = margin;
        // The input region is in the surface's own coordinates: renewed with the size, or the pointer sitting on the
        // top edge would be left outside the old one and the compositor would send "leave".
        let rects = self.input_rects();
        self.set_region(&rects);
        self.surface.commit();
        if resized {
            let t = Instant::now();
            while self.app.configures == before && t.elapsed() < Duration::from_millis(80) && !self.dead {
                self.wait(10);
            }
        }
    }

    fn set_region(&self, rects: &[(i32, i32, i32, i32)]) {
        let region = self.compositor.create_region(&self.qh, ());
        for &(x, y, w, h) in rects {
            region.add(x, y, w.max(1), h.max(1));
        }
        self.surface.set_input_region(Some(&region));
        region.destroy();
    }

    /// The part of the canvas that takes the mouse: what is drawn and the resting strip. Always, never click-through
    /// while the pointer is elsewhere (the X11 and Windows hosts poll the pointer, here it only reaches us over our own
    /// surface, so the island must already be under it before it asks for the mouse).
    fn input_rects(&self) -> Vec<(i32, i32, i32, i32)> {
        let s = self.out().map_or(1.0, Out::scale);
        let strip_w = SENSOR_W.min(self.size.0);
        let strip = ((self.size.0 - strip_w) / 2, 0, strip_w, SENSOR_H);
        match self.bounds {
            Some((x0, y0, x1, y1)) => {
                let (lx0, ly0) = ((x0 as f32 / s).floor() as i32, (y0 as f32 / s).floor() as i32);
                let (lx1, ly1) = ((x1 as f32 / s).ceil() as i32, (y1 as f32 / s).ceil() as i32);
                vec![(lx0, ly0, lx1 - lx0, ly1 - ly0), strip]
            }
            None => vec![strip],
        }
    }

    /// Shows the resting strip: a transparent pixel stretched over it, listening for the pointer.
    fn attach_strip(&mut self) {
        let s = self.out().map_or(1.0, Out::scale);
        let (olx, _) = self.out().map_or((0, 0), Out::pos);
        let out_w = self.out().map_or(1920, |o| o.size_logical().0);
        let centre = self.centre.map_or(out_w / 2, |c| (c as f32 / s).round() as i32 - olx);
        self.canvas = false;
        self.bounds = None;
        self.relayout((SENSOR_W, SENSOR_H), ((centre - SENSOR_W / 2).clamp(0, (out_w - SENSOR_W).max(0)), 0));
        self.surface.attach(Some(&self.blank.wl), 0, 0);
        self.viewport.set_destination(SENSOR_W, SENSOR_H);
        self.surface.damage_buffer(0, 0, 1, 1);
        self.set_region(&[(0, 0, SENSOR_W, SENSOR_H)]);
        self.surface.commit();
        let _ = self.conn.flush();
    }
}

impl Host for WaylandHost {
    fn monitors(&mut self) -> Vec<Rect> {
        let v: Vec<Rect> = self.app.outs.iter().map(Out::rect).collect();
        if v.is_empty() { crate::sys::monitors() } else { v }
    }

    fn cursor(&mut self) -> Option<(i32, i32, bool)> {
        let o = self.out()?;
        let (s, (olx, oly)) = (o.scale() as f64, o.pos());
        let at = |(px, py): (f64, f64)| ((((olx + self.margin.0) as f64 + px) * s).round() as i32, (((oly + self.margin.1) as f64 + py) * s).round() as i32);
        if let Some(d) = &self.app.dnd {
            let (x, y) = at(d.pos);
            return Some((x, y, true));
        }
        if let Some(p) = self.app.ptr {
            let (x, y) = at(p);
            return Some((x, y, self.app.btn));
        }
        // Elsewhere: a point far below the top edge, which lets the island sleep longer between looks.
        let r = o.rect();
        Some(((r.0 + r.2) / 2, r.3 - 1, false))
    }

    fn dpi(&mut self, mon: Rect) -> f32 {
        self.app.outs.iter().find(|o| o.rect() == mon).or(self.app.outs.first()).map_or(1.0, Out::scale)
    }

    fn fullscreen(&mut self, _mon: Rect) -> bool {
        // The surface is on the compositor's "top" layer: a fullscreen window covers it by itself.
        false
    }

    fn moving_window(&mut self) -> bool {
        // A window being dragged holds the pointer: this surface never sees it.
        false
    }

    fn reduce_motion(&mut self) -> bool {
        false
    }

    fn hotkey(&mut self, _spec: &str) {}

    fn present(&mut self, frame: Option<(&[u8], u32, u32, i32, i32)>) {
        if self.dead {
            return;
        }
        let Some(((rgba, w, h, x, y), bounds)) = frame.and_then(|f| opaque_bounds(f.0, f.1, f.2).map(|b| (f, b))) else {
            if self.canvas {
                self.attach_strip();
            }
            return;
        };
        let _ = self.queue.dispatch_pending(&mut self.app);
        let (s, (olx, oly)) = self.out().map_or((1.0, (0, 0)), |o| (o.scale(), o.pos()));
        let size = ((w as f32 / s).round() as i32, (h as f32 / s).round() as i32);
        let margin = (((x as f32 / s).round() as i32 - olx).max(0), ((y as f32 / s).round() as i32 - oly).max(0));
        self.centre = Some(x + w as i32 / 2);
        self.relayout(size, margin);
        self.canvas = true;
        if self.bufs.first().is_none_or(|b| b.w != w || b.h != h) {
            self.bufs = (0..2).filter_map(|_| make_buf(&self.shm, &self.qh, w, h)).collect();
        }
        if self.bufs.len() < 2 {
            return;
        }
        // Two pictures take turns: the compositor may still be reading the one it was given last.
        let Some(i) = (0..2).map(|k| (self.next + k) % 2).find(|&i| !self.bufs[i].busy.load(Ordering::Acquire)) else { return };
        self.next = (i + 1) % 2;
        let other_last = self.bufs[1 - i].last;
        let b = &mut self.bufs[i];
        // Only what changed since this picture was last drawn: its old part and the new one (the rest is transparent).
        let (x0, y0, x1, y1) = b.last.map_or(bounds, |l| union(l, bounds));
        let dst = unsafe { std::slice::from_raw_parts_mut(b.ptr, b.len) };
        for row in y0..y1 {
            let a = ((row * w + x0) * 4) as usize;
            let z = ((row * w + x1) * 4) as usize;
            for (d, p) in dst[a..z].chunks_exact_mut(4).zip(rgba[a..z].chunks_exact(4)) {
                // RGBA to the compositor's BGRA, both premultiplied.
                d.copy_from_slice(&[p[2], p[1], p[0], p[3]]);
            }
        }
        b.last = Some(bounds);
        b.busy.store(true, Ordering::Release);
        let (dx0, dy0, dx1, dy1) = other_last.map_or((x0, y0, x1, y1), |o| union(union(o, bounds), (x0, y0, x1, y1)));
        self.surface.attach(Some(&b.wl), 0, 0);
        self.surface.damage_buffer(dx0 as i32, dy0 as i32, (dx1 - dx0) as i32, (dy1 - dy0) as i32);
        self.viewport.set_destination(size.0, size.1);
        self.bounds = Some(bounds);
        let rects = self.input_rects();
        self.set_region(&rects);
        if !self.app.frame_pending {
            self.surface.frame(&self.qh, ());
            self.app.frame_pending = true;
        }
        self.surface.commit();
        let _ = self.conn.flush();
    }

    fn pump(&mut self, ms: u32) -> Vec<HostEvent> {
        let start = Instant::now();
        loop {
            let left = (ms as u64).saturating_sub(start.elapsed().as_millis() as u64);
            self.wait(left);
            if !self.app.events.is_empty() || left == 0 || start.elapsed().as_millis() as u64 >= ms as u64 {
                break;
            }
        }
        std::mem::take(&mut self.app.events)
    }

    fn vsync(&mut self) {
        let t = Instant::now();
        while self.app.frame_pending && t.elapsed() < Duration::from_millis(30) && !self.dead {
            self.wait(10);
        }
        if self.dead {
            std::thread::sleep(Duration::from_millis(8));
        }
    }

    fn beep(&mut self) {}

    fn trim(&mut self) {
        if !self.canvas {
            self.bufs.clear();
        }
    }
}

// ---------------------------------------------------------------------------------------------------- protocol events

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for App {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

macro_rules! ignore {
    ($($t:ty),* $(,)?) => { $(
        impl Dispatch<$t, ()> for App {
            fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )* };
}
ignore!(
    wl_compositor::WlCompositor,
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_region::WlRegion,
    zwlr_layer_shell_v1::ZwlrLayerShellV1,
    wp_viewporter::WpViewporter,
    wp_viewport::WpViewport,
    zxdg_output_manager_v1::ZxdgOutputManagerV1,
    wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
    wl_data_device_manager::WlDataDeviceManager,
);

impl Dispatch<wl_buffer::WlBuffer, Arc<AtomicBool>> for App {
    fn event(_: &mut Self, _: &wl_buffer::WlBuffer, e: wl_buffer::Event, busy: &Arc<AtomicBool>, _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = e {
            busy.store(false, Ordering::Release);
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for App {
    fn event(app: &mut Self, _: &wl_callback::WlCallback, _: wl_callback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        app.frame_pending = false;
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for App {
    fn event(app: &mut Self, _: &wl_surface::WlSurface, e: wl_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_surface::Event::Enter { output } = e {
            app.entered = Some(output);
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for App {
    fn event(app: &mut Self, layer: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, e: zwlr_layer_surface_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                layer.ack_configure(serial);
                app.configures += 1;
            }
            zwlr_layer_surface_v1::Event::Closed => app.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, u32> for App {
    fn event(app: &mut Self, _: &wl_output::WlOutput, e: wl_output::Event, name: &u32, _: &Connection, _: &QueueHandle<Self>) {
        let Some(o) = app.outs.iter_mut().find(|o| o.name == *name) else { return };
        match e {
            wl_output::Event::Geometry { x, y, .. } => o.geo = (x, y),
            wl_output::Event::Mode { flags: WEnum::Value(f), width, height, .. } if f.contains(wl_output::Mode::Current) => o.mode = (width, height),
            wl_output::Event::Scale { factor } => o.int_scale = factor,
            _ => {}
        }
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, u32> for App {
    fn event(app: &mut Self, _: &zxdg_output_v1::ZxdgOutputV1, e: zxdg_output_v1::Event, name: &u32, _: &Connection, _: &QueueHandle<Self>) {
        let Some(o) = app.outs.iter_mut().find(|o| o.name == *name) else { return };
        match e {
            zxdg_output_v1::Event::LogicalPosition { x, y } => o.lpos = Some((x, y)),
            zxdg_output_v1::Event::LogicalSize { width, height } => o.lsize = Some((width, height)),
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for App {
    fn event(app: &mut Self, seat: &wl_seat::WlSeat, e: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = e {
            if c.contains(wl_seat::Capability::Pointer) && app.shape_dev.is_none() {
                let pointer = seat.get_pointer(qh, ());
                app.shape_dev = app.shape_mgr.as_ref().map(|m| m.get_pointer(&pointer, qh, ()));
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for App {
    fn event(app: &mut Self, _: &wl_pointer::WlPointer, e: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            wl_pointer::Event::Enter { serial, surface_x, surface_y, .. } => {
                app.ptr = Some((surface_x, surface_y));
                // Without a cursor image of our own the pointer would vanish over the strip.
                if let Some(d) = &app.shape_dev {
                    d.set_shape(serial, wp_cursor_shape_device_v1::Shape::Default);
                }
            }
            wl_pointer::Event::Leave { .. } => {
                app.ptr = None;
                app.btn = false;
            }
            wl_pointer::Event::Motion { surface_x, surface_y, .. } => app.ptr = Some((surface_x, surface_y)),
            wl_pointer::Event::Button { button, state, .. } if button == BTN_LEFT => app.btn = matches!(state, WEnum::Value(wl_pointer::ButtonState::Pressed)),
            // 15 units a notch; the island counts notches, positive away from the user.
            wl_pointer::Event::Axis { axis: WEnum::Value(wl_pointer::Axis::VerticalScroll), value, .. } => app.events.push(HostEvent::Wheel(-(value as f32) / 15.0)),
            _ => {}
        }
    }
}

impl Dispatch<wl_data_offer::WlDataOffer, OfferData> for App {
    fn event(_: &mut Self, _: &wl_data_offer::WlDataOffer, e: wl_data_offer::Event, data: &OfferData, _: &Connection, _: &QueueHandle<Self>) {
        if let wl_data_offer::Event::Offer { mime_type } = e {
            data.0.lock().unwrap().push(mime_type);
        }
    }
}

/// Reads the dropped list from the source's end of a pipe (up to 2 s).
fn read_pipe(fd: OwnedFd) -> String {
    let mut file = std::fs::File::from(fd);
    let (mut out, mut buf) = (Vec::new(), [0u8; 4096]);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        let mut p = libc::pollfd { fd: file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut p, 1, 200) } <= 0 {
            continue;
        }
        match file.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Dispatch<wl_data_device::WlDataDevice, ()> for App {
    fn event(app: &mut Self, _: &wl_data_device::WlDataDevice, e: wl_data_device::Event, _: &(), conn: &Connection, _: &QueueHandle<Self>) {
        match e {
            wl_data_device::Event::Enter { serial, x, y, id: Some(offer), .. } => {
                let accepts = offer.data::<OfferData>().is_some_and(|d| d.0.lock().unwrap().iter().any(|m| m == URI_LIST));
                if accepts {
                    offer.accept(serial, Some(URI_LIST.to_string()));
                    if offer.version() >= 3 {
                        offer.set_actions(wl_data_device_manager::DndAction::Copy, wl_data_device_manager::DndAction::Copy);
                    }
                    app.events.push(HostEvent::Drag(Drag::Enter));
                }
                app.dnd = Some(Dnd { offer, accepts, pos: (x, y) });
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                if let Some(d) = app.dnd.as_mut() {
                    d.pos = (x, y);
                    if d.accepts {
                        app.events.push(HostEvent::Drag(Drag::Over));
                    }
                }
            }
            wl_data_device::Event::Leave => {
                if let Some(d) = app.dnd.take() {
                    if d.accepts {
                        app.events.push(HostEvent::Drag(Drag::Leave));
                    }
                    d.offer.destroy();
                }
            }
            wl_data_device::Event::Drop => {
                let Some(d) = app.dnd.take() else { return };
                if !d.accepts {
                    d.offer.destroy();
                    return;
                }
                let mut fds = [0i32; 2];
                if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
                    d.offer.destroy();
                    return;
                }
                let (rd, wr) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
                d.offer.receive(URI_LIST.to_string(), wr.as_fd());
                drop(wr);
                let _ = conn.flush();
                let files = parse_uri_list(&read_pipe(rd));
                if d.offer.version() >= 3 {
                    d.offer.finish();
                }
                d.offer.destroy();
                app.events.push(HostEvent::Drag(Drag::Leave));
                if !files.is_empty() {
                    app.events.push(HostEvent::Drop(files));
                }
            }
            _ => {}
        }
    }

    event_created_child!(App, wl_data_device::WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, OfferData::default()),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(mode: (i32, i32), int_scale: i32, lsize: Option<(i32, i32)>) -> Out {
        Out { name: 1, wl: None, geo: (0, 0), mode, int_scale, lpos: Some((0, 0)), lsize }
    }

    #[test]
    fn fractional_scale_comes_from_the_logical_size() {
        let o = out((3200, 1800), 2, Some((1730, 973)));
        assert!((o.scale() - 1.85).abs() < 0.01);
        assert_eq!(o.rect(), (0, 0, 3200, 1800));
        // Without xdg-output only the integer scale is known.
        assert_eq!(out((1920, 1080), 1, None).scale(), 1.0);
        assert_eq!(out((3840, 2160), 2, None).size_logical(), (1920, 1080));
    }
}

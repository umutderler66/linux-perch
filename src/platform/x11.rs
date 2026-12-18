//! Native X11 backend using `x11rb` (XRandR, EWMH, ARGB visual, MIT-SHM, XShape click-through, override_redirect overlays).

use std::ffi::c_void;
use std::fs::File;
use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::time::{Duration, Instant};

use x11rb::CURRENT_TIME;
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::randr;
use x11rb::protocol::render::{self, PictType};
use x11rb::protocol::shape::{self, SK, SO};
use x11rb::protocol::shm;
use x11rb::protocol::xproto::{
    self, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ClipOrdering, ColormapAlloc,
    ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, ImageFormat,
    InputFocus, NotifyDetail, NotifyMode, PropMode, Rectangle, StackMode, Visibility, VisualClass,
    Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::config::DockEdge;
use crate::geometry::{RectF, RectI, below_top_bar};
use crate::panels::Key;
use crate::platform::{
    DesktopWindowState, DockSurfaceSpec, MonitorInfo, PlatformHost, PlatformInput, WindowAction,
    WindowRole, shutdown_requested, sleep_frame_budget,
};

const RAISE_COOLDOWN: Duration = Duration::from_millis(250);
const WM_FALLBACK_POLL_INTERVAL: Duration = Duration::from_millis(1500);
const WM_EVENT_POLL_MIN_GAP: Duration = Duration::from_millis(50);

pub struct X11RunOptions {
    pub island_size_px: (u16, u16),
    pub island_reserve_px: u32,
    pub dock: Option<DockSurfaceSpec>,
    pub smoke_exit_ms: Option<u64>,
}

struct X11Atoms {
    wm_window_type: u32,
    wm_window_type_dock: u32,
    wm_state: u32,
    wm_state_above: u32,
    wm_state_sticky: u32,
    wm_state_skip_taskbar: u32,
    wm_state_skip_pager: u32,
    wm_state_fullscreen: u32,
    wm_state_max_vert: u32,
    wm_state_max_horz: u32,
    wm_state_hidden: u32,
    wm_change_state: u32,
    icccm_wm_state: u32,
    active_window: u32,
    client_list: u32,
    supporting_wm_check: u32,
    wm_close_window: u32,
    net_workarea: u32,
    net_current_desktop: u32,
    resource_manager: u32,
    wm_class: u32,
    wm_window_type_desktop: u32,
    wm_window_type_notification: u32,
}

impl X11Atoms {
    fn intern(conn: &RustConnection) -> Result<Self, String> {
        let send = |name: &[u8]| {
            conn.intern_atom(false, name)
                .map_err(|e| format!("intern atom: {e}"))
        };
        // Pipeline all intern_atom requests into a single round-trip.
        let c_wm_window_type = send(b"_NET_WM_WINDOW_TYPE")?;
        let c_wm_window_type_dock = send(b"_NET_WM_WINDOW_TYPE_DOCK")?;
        let c_wm_state = send(b"_NET_WM_STATE")?;
        let c_wm_state_above = send(b"_NET_WM_STATE_ABOVE")?;
        let c_wm_state_sticky = send(b"_NET_WM_STATE_STICKY")?;
        let c_wm_state_skip_taskbar = send(b"_NET_WM_STATE_SKIP_TASKBAR")?;
        let c_wm_state_skip_pager = send(b"_NET_WM_STATE_SKIP_PAGER")?;
        let c_wm_state_fullscreen = send(b"_NET_WM_STATE_FULLSCREEN")?;
        let c_wm_state_max_vert = send(b"_NET_WM_STATE_MAXIMIZED_VERT")?;
        let c_wm_state_max_horz = send(b"_NET_WM_STATE_MAXIMIZED_HORZ")?;
        let c_wm_state_hidden = send(b"_NET_WM_STATE_HIDDEN")?;
        let c_wm_change_state = send(b"WM_CHANGE_STATE")?;
        let c_icccm_wm_state = send(b"WM_STATE")?;
        let c_active_window = send(b"_NET_ACTIVE_WINDOW")?;
        let c_client_list = send(b"_NET_CLIENT_LIST")?;
        let c_supporting_wm_check = send(b"_NET_SUPPORTING_WM_CHECK")?;
        let c_wm_close_window = send(b"_NET_CLOSE_WINDOW")?;
        let c_net_workarea = send(b"_NET_WORKAREA")?;
        let c_net_current_desktop = send(b"_NET_CURRENT_DESKTOP")?;
        let c_wm_window_type_desktop = send(b"_NET_WM_WINDOW_TYPE_DESKTOP")?;
        let c_wm_window_type_notification = send(b"_NET_WM_WINDOW_TYPE_NOTIFICATION")?;

        let read = |c: x11rb::cookie::Cookie<'_, RustConnection, xproto::InternAtomReply>| {
            c.reply()
                .map(|r| r.atom)
                .map_err(|e| format!("intern reply: {e}"))
        };

        Ok(Self {
            wm_window_type: read(c_wm_window_type)?,
            wm_window_type_dock: read(c_wm_window_type_dock)?,
            wm_state: read(c_wm_state)?,
            wm_state_above: read(c_wm_state_above)?,
            wm_state_sticky: read(c_wm_state_sticky)?,
            wm_state_skip_taskbar: read(c_wm_state_skip_taskbar)?,
            wm_state_skip_pager: read(c_wm_state_skip_pager)?,
            wm_state_fullscreen: read(c_wm_state_fullscreen)?,
            wm_state_max_vert: read(c_wm_state_max_vert)?,
            wm_state_max_horz: read(c_wm_state_max_horz)?,
            wm_state_hidden: read(c_wm_state_hidden)?,
            wm_change_state: read(c_wm_change_state)?,
            icccm_wm_state: read(c_icccm_wm_state)?,
            active_window: read(c_active_window)?,
            client_list: read(c_client_list)?,
            supporting_wm_check: read(c_supporting_wm_check)?,
            wm_close_window: read(c_wm_close_window)?,
            net_workarea: read(c_net_workarea)?,
            net_current_desktop: read(c_net_current_desktop)?,
            resource_manager: AtomEnum::RESOURCE_MANAGER.into(),
            wm_class: AtomEnum::WM_CLASS.into(),
            wm_window_type_desktop: read(c_wm_window_type_desktop)?,
            wm_window_type_notification: read(c_wm_window_type_notification)?,
        })
    }
}

struct ShmBuffer {
    seg: shm::Seg,
    ptr: *mut u8,
    len: usize,
}

impl ShmBuffer {
    fn new(conn: &RustConnection, byte_len: usize) -> Option<Self> {
        if byte_len == 0 {
            return None;
        }
        unsafe extern "C" {
            fn memfd_create(name: *const std::ffi::c_char, flags: u32) -> i32;
            fn mmap(
                addr: *mut c_void,
                length: usize,
                prot: i32,
                flags: i32,
                fd: i32,
                offset: i64,
            ) -> *mut c_void;
            fn munmap(addr: *mut c_void, length: usize) -> i32;
        }
        const MFD_CLOEXEC: u32 = 1;
        const PROT_READ: i32 = 1;
        const PROT_WRITE: i32 = 2;
        const MAP_SHARED: i32 = 1;
        let map_failed = usize::MAX as *mut c_void;

        // SAFETY: Passing a static NUL-terminated C string literal to `memfd_create`.
        let fd = unsafe { memfd_create(c"linux-perch-x11".as_ptr(), MFD_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        // SAFETY: `fd` is a freshly created owned file descriptor.
        let file = unsafe { File::from_raw_fd(fd) };
        if file.set_len(byte_len as u64).is_err() {
            return None;
        }
        // SAFETY: `file` is valid and sized to `byte_len`; `MAP_SHARED` mapping is unmapped in `Drop` or on error below.
        let ptr = unsafe {
            mmap(
                std::ptr::null_mut(),
                byte_len,
                PROT_READ | PROT_WRITE,
                MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if ptr == map_failed || ptr.is_null() {
            return None;
        }

        let seg = match conn.generate_id() {
            Ok(id) => id,
            Err(_) => {
                // SAFETY: `ptr` was returned by `mmap` with `byte_len`.
                unsafe {
                    let _ = munmap(ptr, byte_len);
                }
                return None;
            }
        };

        let owned_fd = OwnedFd::from(file);
        if shm::attach_fd(conn, seg, owned_fd, true)
            .ok()
            .and_then(|cookie| cookie.check().ok())
            .is_none()
        {
            // SAFETY: `ptr` was returned by `mmap` with `byte_len`.
            unsafe {
                let _ = munmap(ptr, byte_len);
            }
            return None;
        }

        Some(Self {
            seg,
            ptr: ptr.cast::<u8>(),
            len: byte_len,
        })
    }

    #[inline]
    fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: `self.ptr` points to a valid `MAP_SHARED` allocation of `self.len` bytes owned exclusively for writing between syncs.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }

    fn detach_and_drop(self, conn: &RustConnection) {
        let _ = shm::detach(conn, self.seg);
        drop(self);
    }
}

impl Drop for ShmBuffer {
    fn drop(&mut self) {
        unsafe extern "C" {
            fn munmap(addr: *mut c_void, length: usize) -> i32;
        }
        if !self.ptr.is_null() && self.len > 0 {
            // SAFETY: `self.ptr` and `self.len` come from a successful `mmap` in `ShmBuffer::new`.
            unsafe {
                let _ = munmap(self.ptr.cast(), self.len);
            }
        }
    }
}

fn probe_mit_shm(conn: &RustConnection) -> bool {
    shm::query_version(conn)
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some_and(|r| r.major_version > 1 || (r.major_version == 1 && r.minor_version >= 2))
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

fn wait_fd_readable(fd: RawFd, timeout_ms: i32) {
    unsafe extern "C" {
        fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
    }
    const POLLIN: i16 = 0x0001;
    let mut pfd = PollFd {
        fd,
        events: POLLIN,
        revents: 0,
    };
    // SAFETY: `pfd` is a valid stack pointer to one `PollFd` entry for the duration of `poll`.
    unsafe {
        let _ = poll(&mut pfd, 1, timeout_ms.max(0));
    }
}

struct X11Window {
    win: Window,
    gc: u32,
    depth: u8,
    x: i16,
    y: i16,
    width: u16,
    height: u16,
    mapped: bool,
    last_input_rect: Option<Option<Rectangle>>,
    last_bounding_hash: Option<u64>,
    last_painted_bottom: u16,
    last_raise: Instant,
    shm: Option<ShmBuffer>,
    shm_enabled: bool,
}

impl X11Window {
    fn ensure_shm(&mut self, conn: &RustConnection, min_bytes: usize) -> Option<&mut ShmBuffer> {
        if !self.shm_enabled {
            return None;
        }
        let need_alloc = self.shm.as_ref().is_none_or(|b| b.len < min_bytes);
        if need_alloc {
            if let Some(old) = self.shm.take() {
                old.detach_and_drop(conn);
            }
            let target = min_bytes.max(usize::from(self.width) * usize::from(self.height) * 4);
            match ShmBuffer::new(conn, target) {
                Some(buf) => self.shm = Some(buf),
                None => {
                    self.shm_enabled = false;
                    return None;
                }
            }
        }
        self.shm.as_mut()
    }

    fn destroy(mut self, conn: &RustConnection) {
        if let Some(shm) = self.shm.take() {
            shm.detach_and_drop(conn);
        }
        let _ = conn.unmap_window(self.win);
        let _ = conn.destroy_window(self.win);
    }
}

pub fn run(host: &mut dyn PlatformHost, opts: X11RunOptions) -> Result<(), String> {
    let (conn, screen_num) =
        RustConnection::connect(None).map_err(|e| format!("x11 connect: {e}"))?;
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    let atoms = X11Atoms::intern(&conn)?;

    let monitor = detect_primary_monitor(&conn, screen, &atoms);
    host.handle_input(PlatformInput::MonitorChanged(monitor.clone()));

    let has_ewmh_wm = conn
        .get_property(
            false,
            root,
            atoms.supporting_wm_check,
            AtomEnum::WINDOW,
            0,
            1,
        )
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some_and(|r| !r.value.is_empty());

    let composited = conn
        .intern_atom(false, format!("_NET_WM_CM_S{screen_num}").as_bytes())
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| conn.get_selection_owner(r.atom).ok())
        .and_then(|c| c.reply().ok())
        .is_some_and(|r| r.owner != 0);

    let shm_available = probe_mit_shm(&conn);
    let (depth, visual_id, colormap) = choose_argb_or_root_visual(&conn, screen)?;

    // Subscribe to root property changes so we react immediately to _NET_WORKAREA (top bar),
    // _NET_ACTIVE_WINDOW, and _NET_CLIENT_LIST updates.
    let _ = conn.change_window_attributes(
        root,
        &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    );

    let mut workarea = read_workarea(&conn, root, &atoms);
    let scale = monitor.scale;
    let island_w = ((f32::from(opts.island_size_px.0) * scale).round() as u16).max(520);
    let island_h = ((f32::from(opts.island_size_px.1) * scale).round() as u16).max(260);
    let island_x = (monitor.rect.left + (monitor.rect.width() - i32::from(island_w)) / 2) as i16;
    let island_y = compute_island_y(monitor.rect, workarea);

    // Always use override_redirect=true so EWMH WMs (GNOME Mutter, KWin, Openbox) never
    // displace or decorate our overlays, while positioning cleanly below any native top bar
    // detected via _NET_WORKAREA so GNOME Shell's COW input region never swallows hover/clicks.
    let mut island_win = create_overlay_window(
        &conn,
        root,
        depth,
        visual_id,
        colormap,
        island_x,
        island_y,
        island_w,
        island_h,
        true,
        shm_available,
        &atoms,
    )?;

    conn.map_window(island_win.win)
        .map_err(|e| format!("map island: {e}"))?;
    maybe_raise_window(&conn, &mut island_win, true);
    island_win.mapped = true;

    let mut last_dock_spec = opts.dock.clone().or_else(|| host.dock_spec());
    let mut dock_win: Option<X11Window> = None;
    if let Some(spec) = &last_dock_spec {
        let mut w = create_dock_window(
            &conn,
            root,
            depth,
            visual_id,
            colormap,
            &monitor,
            workarea,
            spec,
            shm_available,
            &atoms,
        )?;
        if host.dock_visible() {
            conn.map_window(w.win)
                .map_err(|e| format!("map dock: {e}"))?;
            maybe_raise_window(&conn, &mut w, true);
            w.mapped = true;
        }
        dock_win = Some(w);
    }

    conn.flush().map_err(|e| format!("x11 flush: {e}"))?;
    log::info!(
        "X11 backend initialized: monitor {}x{}, island_y={}, scale={:.2}, depth={}, visual=0x{:x}, ewmh_wm={}, composited={}, shm={}, dock={}",
        monitor.rect.width(),
        monitor.rect.height(),
        island_y,
        monitor.scale,
        depth,
        visual_id,
        has_ewmh_wm,
        composited,
        island_win.shm_enabled,
        dock_win.is_some()
    );

    // Initial render
    let use_bounding_shape = !composited || depth != 32;
    let mut had_kb_focus = false;
    let mut prev_focus: Option<Window> = None;
    let mut prev_hidden_fullscreen = host.is_island_hidden_fullscreen();
    let kb_want = draw_island(
        &conn,
        &mut island_win,
        host,
        monitor.scale,
        use_bounding_shape,
    )?;
    sync_keyboard_focus(
        &conn,
        island_win.win,
        kb_want,
        &mut had_kb_focus,
        &mut prev_focus,
    );
    if let Some(dw) = &mut dock_win
        && dw.mapped
    {
        draw_dock(&conn, dw, host, monitor.scale, use_bounding_shape)?;
    }
    let _ = conn.sync();

    let start = Instant::now();
    let mut last_tick = start;
    let mut last_wm_poll = start - Duration::from_secs(5);
    let mut wm_poll_requested = false;
    let mut wm_poll_after: Option<Instant> = None;
    let mut last_desktop_state = DesktopWindowState::default();
    let mut keymap = load_keymap(&conn);
    let x11_fd = conn.stream().as_raw_fd();

    loop {
        let frame_start = Instant::now();
        if shutdown_requested() || host.should_quit() {
            break;
        }
        if let Some(ms) = opts.smoke_exit_ms
            && start.elapsed() >= Duration::from_millis(ms)
        {
            log::info!("X11 smoke test timer ({ms} ms) completed cleanly");
            break;
        }

        let mut force_redraw_island = false;
        let mut force_redraw_dock = false;
        let mut clicked_island = false;
        let mut workarea_dirty = false;
        let mut motion_island: Option<(f32, f32)> = None;
        let mut motion_dock: Option<(f32, f32)> = None;

        while let Ok(Some(ev)) = conn.poll_for_event() {
            match &ev {
                Event::MappingNotify(_) => {
                    keymap = load_keymap(&conn);
                }
                Event::PropertyNotify(p) if p.window == root => {
                    if p.atom == atoms.net_workarea || p.atom == atoms.net_current_desktop {
                        workarea_dirty = true;
                    } else if p.atom == atoms.active_window || p.atom == atoms.client_list {
                        wm_poll_requested = true;
                    }
                    continue;
                }
                Event::VisibilityNotify(vis) => {
                    if vis.state != Visibility::UNOBSCURED {
                        if vis.window == island_win.win && !host.is_island_hidden_fullscreen() {
                            maybe_raise_window(&conn, &mut island_win, false);
                        } else if let Some(dw) = &mut dock_win
                            && dw.win == vis.window
                            && dw.mapped
                        {
                            maybe_raise_window(&conn, dw, false);
                        }
                    }
                    continue;
                }
                Event::MotionNotify(m) => {
                    if m.event == island_win.win {
                        motion_island =
                            Some((f32::from(m.event_x) / scale, f32::from(m.event_y) / scale));
                    } else if dock_win.as_ref().is_some_and(|d| d.win == m.event) {
                        motion_dock =
                            Some((f32::from(m.event_x) / scale, f32::from(m.event_y) / scale));
                    }
                    continue;
                }
                Event::EnterNotify(e) => {
                    if is_spurious_crossing(e.mode, e.detail) {
                        continue;
                    }
                }
                Event::LeaveNotify(e) => {
                    if is_spurious_crossing(e.mode, e.detail) {
                        continue;
                    }
                    // Clear any coalesced prior motion so PointerMove never fires after PointerLeave.
                    if e.event == island_win.win {
                        motion_island = None;
                    } else if dock_win.as_ref().is_some_and(|d| d.win == e.event) {
                        motion_dock = None;
                    }
                }
                Event::Expose(exp) if exp.count == 0 => {
                    if exp.window == island_win.win {
                        island_win.last_painted_bottom = island_win.height;
                        force_redraw_island = true;
                    } else if let Some(dw) = &mut dock_win
                        && dw.win == exp.window
                    {
                        dw.last_painted_bottom = dw.height;
                        force_redraw_dock = true;
                    }
                    continue;
                }
                Event::ButtonPress(b) => {
                    if b.event == island_win.win {
                        if let Some((x, y)) = motion_island.take() {
                            host.handle_input(PlatformInput::PointerMove {
                                role: WindowRole::Island,
                                x,
                                y,
                            });
                        }
                        if b.detail == 1 {
                            clicked_island = true;
                        }
                        if !host.is_island_hidden_fullscreen() {
                            maybe_raise_window(&conn, &mut island_win, false);
                        }
                    } else if let Some(dw) = &mut dock_win
                        && dw.win == b.event
                    {
                        if let Some((x, y)) = motion_dock.take() {
                            host.handle_input(PlatformInput::PointerMove {
                                role: WindowRole::Dock,
                                x,
                                y,
                            });
                        }
                        maybe_raise_window(&conn, dw, false);
                    }
                }
                Event::ButtonRelease(b) => {
                    if b.event == island_win.win {
                        if let Some((x, y)) = motion_island.take() {
                            host.handle_input(PlatformInput::PointerMove {
                                role: WindowRole::Island,
                                x,
                                y,
                            });
                        }
                    } else if dock_win.as_ref().is_some_and(|d| d.win == b.event)
                        && let Some((x, y)) = motion_dock.take()
                    {
                        host.handle_input(PlatformInput::PointerMove {
                            role: WindowRole::Dock,
                            x,
                            y,
                        });
                    }
                }
                _ => {}
            }
            handle_x11_event(&ev, &island_win, dock_win.as_ref(), scale, &keymap, host);
        }

        if let Some((x, y)) = motion_island {
            host.handle_input(PlatformInput::PointerMove {
                role: WindowRole::Island,
                x,
                y,
            });
        }
        if let Some((x, y)) = motion_dock {
            host.handle_input(PlatformInput::PointerMove {
                role: WindowRole::Dock,
                x,
                y,
            });
        }

        let mut synced_x11 = false;
        if workarea_dirty {
            synced_x11 = true;
            workarea = read_workarea(&conn, root, &atoms);
            let next_y = compute_island_y(monitor.rect, workarea);
            if next_y != island_win.y {
                let _ = conn.configure_window(
                    island_win.win,
                    &ConfigureWindowAux::new().y(i32::from(next_y)),
                );
                island_win.y = next_y;
                log::info!("Repositioned X11 island to y={next_y} after workarea change");
            }
        }

        let due_fallback = last_wm_poll.elapsed() >= WM_FALLBACK_POLL_INTERVAL;
        let due_event = wm_poll_requested && last_wm_poll.elapsed() >= WM_EVENT_POLL_MIN_GAP;
        let due_followup = wm_poll_after.is_some_and(|t| Instant::now() >= t);
        if due_fallback || due_event || due_followup {
            wm_poll_requested = false;
            if due_followup {
                wm_poll_after = None;
            }
            last_wm_poll = Instant::now();
            synced_x11 = true;
            let ws = poll_desktop_windows(
                &conn,
                root,
                &atoms,
                island_win.win,
                dock_win.as_ref().map(|d| d.win),
            );
            if ws != last_desktop_state {
                last_desktop_state = ws.clone();
                host.handle_input(PlatformInput::DesktopState(ws));
            }
        }

        if let Some(action) = host.take_pending_window_action() {
            synced_x11 = true;
            match action {
                WindowAction::Activate(target_cls) => {
                    activate_window_by_class(
                        &conn,
                        root,
                        &atoms,
                        &target_cls,
                        island_win.win,
                        dock_win.as_ref().map(|d| d.win),
                    );
                }
                WindowAction::Minimize(target_cls) => {
                    minimize_window_by_class(
                        &conn,
                        root,
                        &atoms,
                        &target_cls,
                        island_win.win,
                        dock_win.as_ref().map(|d| d.win),
                    );
                }
                WindowAction::Close(target_cls) => {
                    close_window_by_class(
                        &conn,
                        root,
                        &atoms,
                        &target_cls,
                        island_win.win,
                        dock_win.as_ref().map(|d| d.win),
                    );
                }
            }
            wm_poll_after = Some(Instant::now() + Duration::from_millis(100));
        }

        let dt = (frame_start - last_tick).as_secs_f32().clamp(0.001, 0.1);
        last_tick = frame_start;
        let _ = host.tick(dt);

        // Sync monitor if dock spec changed dynamically (enabled/disabled/edge/width)
        let cur_dock_spec = host.dock_spec();
        if cur_dock_spec != last_dock_spec {
            last_dock_spec = cur_dock_spec.clone();
            match &cur_dock_spec {
                None => {
                    if let Some(old) = dock_win.take() {
                        old.destroy(&conn);
                    }
                }
                Some(spec) => {
                    if let Some(dw) = &mut dock_win {
                        let (dx, dy, dw_px, dh_px) =
                            compute_dock_geometry(&monitor, workarea, spec, monitor.scale);
                        if (dw.x, dw.y, dw.width, dw.height) != (dx, dy, dw_px, dh_px) {
                            let _ = conn.configure_window(
                                dw.win,
                                &ConfigureWindowAux::new()
                                    .x(i32::from(dx))
                                    .y(i32::from(dy))
                                    .width(u32::from(dw_px))
                                    .height(u32::from(dh_px)),
                            );
                            dw.x = dx;
                            dw.y = dy;
                            dw.width = dw_px;
                            dw.height = dh_px;
                            dw.last_input_rect = None;
                            dw.last_bounding_hash = None;
                            dw.last_painted_bottom = dh_px;
                            force_redraw_dock = true;
                        }
                    } else if let Ok(mut w) = create_dock_window(
                        &conn,
                        root,
                        depth,
                        visual_id,
                        colormap,
                        &monitor,
                        workarea,
                        spec,
                        shm_available,
                        &atoms,
                    ) {
                        if host.dock_visible() {
                            let _ = conn.map_window(w.win);
                            maybe_raise_window(&conn, &mut w, true);
                            w.mapped = true;
                        }
                        force_redraw_dock = true;
                        dock_win = Some(w);
                    }
                }
            }
        }

        // Handle dock map/unmap visibility (fullscreen / hide on maximize)
        let want_dock_vis = dock_win.is_some() && host.dock_visible();
        if let Some(dw) = &mut dock_win
            && dw.mapped != want_dock_vis
        {
            if want_dock_vis {
                let _ = conn.map_window(dw.win);
                maybe_raise_window(&conn, dw, true);
                dw.last_painted_bottom = dw.height;
                force_redraw_dock = true;
            } else {
                let _ = conn.unmap_window(dw.win);
            }
            dw.mapped = want_dock_vis;
        }

        let hidden_fullscreen = host.is_island_hidden_fullscreen();
        if prev_hidden_fullscreen && !hidden_fullscreen {
            maybe_raise_window(&conn, &mut island_win, true);
        }
        prev_hidden_fullscreen = hidden_fullscreen;

        let mut did_draw = false;
        if force_redraw_island || host.island_needs_redraw() {
            let want_kb = draw_island(
                &conn,
                &mut island_win,
                host,
                monitor.scale,
                use_bounding_shape,
            )?;
            did_draw = true;
            if clicked_island && want_kb {
                had_kb_focus = false; // Force re-grant focus on click
            }
            sync_keyboard_focus(
                &conn,
                island_win.win,
                want_kb,
                &mut had_kb_focus,
                &mut prev_focus,
            );
        } else if clicked_island && had_kb_focus {
            let _ = conn.set_input_focus(InputFocus::POINTER_ROOT, island_win.win, CURRENT_TIME);
        }

        if let Some(dw) = &mut dock_win
            && dw.mapped
            && (force_redraw_dock || host.dock_needs_redraw())
        {
            draw_dock(&conn, dw, host, monitor.scale, use_bounding_shape)?;
            did_draw = true;
        }

        let _ = monitor.name.len();
        if did_draw {
            // Keep X11 request queue synced so SHM buffers are never overwritten in-flight
            // and 60fps animations never pile up frames faster than Xorg can consume them.
            let _ = conn.sync();
            sleep_frame_budget(frame_start.elapsed(), 60);
        } else {
            let _ = conn.flush();
            // When idle, wait on the X11 socket with a short timeout so pointer/key events wake
            // immediately (<1ms) while keeping idle CPU near zero.
            if !synced_x11 {
                let wait_ms = if opts.smoke_exit_ms.is_some() { 16 } else { 25 };
                wait_fd_readable(x11_fd, wait_ms);
            } else {
                sleep_frame_budget(frame_start.elapsed(), 60);
            }
        }
    }

    if let Some(prev) = prev_focus
        && prev != island_win.win
    {
        let _ = conn.set_input_focus(InputFocus::POINTER_ROOT, prev, CURRENT_TIME);
    }
    island_win.destroy(&conn);
    if let Some(dw) = dock_win {
        dw.destroy(&conn);
    }
    let _ = conn.flush();

    Ok(())
}

fn sync_keyboard_focus(
    conn: &RustConnection,
    island_win: Window,
    want_kb: bool,
    had_kb_focus: &mut bool,
    prev_focus: &mut Option<Window>,
) {
    if want_kb == *had_kb_focus {
        return;
    }
    *had_kb_focus = want_kb;
    if want_kb {
        if let Ok(cookie) = conn.get_input_focus()
            && let Ok(reply) = cookie.reply()
            && reply.focus > 1
            && reply.focus != island_win
        {
            *prev_focus = Some(reply.focus);
        }
        let _ = conn.set_input_focus(InputFocus::POINTER_ROOT, island_win, CURRENT_TIME);
    } else if let Some(prev) = prev_focus.take() {
        let _ = conn.set_input_focus(InputFocus::POINTER_ROOT, prev, CURRENT_TIME);
    }
}

fn raise_window(conn: &RustConnection, win: Window) {
    let _ = conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
}

fn maybe_raise_window(conn: &RustConnection, win: &mut X11Window, force: bool) {
    if !force && win.last_raise.elapsed() < RAISE_COOLDOWN {
        return;
    }
    win.last_raise = Instant::now();
    raise_window(conn, win.win);
}

fn read_workarea(conn: &RustConnection, root: Window, atoms: &X11Atoms) -> Option<RectI> {
    let desk_cookie = conn
        .get_property(
            false,
            root,
            atoms.net_current_desktop,
            AtomEnum::CARDINAL,
            0,
            1,
        )
        .ok();
    let wa_cookie = conn
        .get_property(false, root, atoms.net_workarea, AtomEnum::CARDINAL, 0, 64)
        .ok()?;
    let desktop = desk_cookie
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut it| it.next()))
        .unwrap_or(0) as usize;
    let reply = wa_cookie.reply().ok()?;
    let vals: Vec<u32> = reply.value32()?.collect();
    if vals.len() < 4 {
        return None;
    }
    let base = if desktop * 4 + 3 < vals.len() {
        desktop * 4
    } else {
        0
    };
    let x = vals[base] as i32;
    let y = vals[base + 1] as i32;
    let w = vals[base + 2] as i32;
    let h = vals[base + 3] as i32;
    if w <= 0 || h <= 0 {
        return None;
    }
    Some(RectI {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    })
}

/// Computes the vertical X11 coordinate for the island, placing it flush beneath any native
/// desktop top bar (e.g. Ubuntu GNOME top bar) reported via `_NET_WORKAREA`.
pub fn compute_island_y(monitor: RectI, workarea: Option<RectI>) -> i16 {
    if let Some(work) = workarea
        && work.width() > 0
        && work.height() > 0
        && work.right > monitor.left
        && work.left < monitor.right
    {
        return below_top_bar(monitor, work, 0).top as i16;
    }
    monitor.top as i16
}

#[allow(clippy::too_many_arguments)]
fn create_dock_window(
    conn: &RustConnection,
    root: Window,
    depth: u8,
    visual_id: u32,
    colormap: u32,
    monitor: &MonitorInfo,
    workarea: Option<RectI>,
    spec: &DockSurfaceSpec,
    shm_available: bool,
    atoms: &X11Atoms,
) -> Result<X11Window, String> {
    let (dx, dy, dw, dh) = compute_dock_geometry(monitor, workarea, spec, monitor.scale);
    create_overlay_window(
        conn,
        root,
        depth,
        visual_id,
        colormap,
        dx,
        dy,
        dw,
        dh,
        true,
        shm_available,
        atoms,
    )
}

fn compute_dock_geometry(
    monitor: &MonitorInfo,
    workarea: Option<RectI>,
    spec: &DockSurfaceSpec,
    scale: f32,
) -> (i16, i16, u16, u16) {
    let margin = if spec.floating {
        (10.0 * scale).round() as i32
    } else {
        0
    };
    let dw = ((spec.width_dip * scale).ceil() as u16).max(60);
    let dh = ((spec.height_dip * scale).ceil() as u16).max(40);
    let top_edge = i32::from(compute_island_y(monitor.rect, workarea));
    let (dx, dy) = match spec.edge {
        DockEdge::Bottom => (
            monitor.rect.left + (monitor.rect.width() - i32::from(dw)) / 2,
            monitor.rect.bottom - i32::from(dh) - margin,
        ),
        DockEdge::Top => (
            monitor.rect.left + (monitor.rect.width() - i32::from(dw)) / 2,
            top_edge + margin,
        ),
        DockEdge::Left => (
            monitor.rect.left + margin,
            monitor.rect.top + (monitor.rect.height() - i32::from(dh)) / 2,
        ),
        DockEdge::Right => (
            monitor.rect.right - i32::from(dw) - margin,
            monitor.rect.top + (monitor.rect.height() - i32::from(dh)) / 2,
        ),
    };
    (dx as i16, dy as i16, dw, dh)
}

fn detect_x11_scale(conn: &RustConnection, root: Window, atoms: &X11Atoms) -> f32 {
    if let Ok(v) = std::env::var("GDK_SCALE")
        && let Ok(s) = v.trim().parse::<f32>()
        && (1.0..=3.0).contains(&s)
    {
        return s;
    }
    if let Ok(v) = std::env::var("QT_SCALE_FACTOR")
        && let Ok(s) = v.trim().parse::<f32>()
        && (1.0..=3.0).contains(&s)
    {
        return s;
    }
    if let Ok(cookie) = conn.get_property(
        false,
        root,
        atoms.resource_manager,
        AtomEnum::STRING,
        0,
        4096,
    ) && let Ok(reply) = cookie.reply()
    {
        let txt = String::from_utf8_lossy(&reply.value);
        for line in txt.lines() {
            if let Some(rest) = line.strip_prefix("Xft.dpi:")
                && let Ok(dpi) = rest.trim().parse::<f32>()
                && dpi >= 96.0
            {
                let factor = (dpi / 96.0).clamp(1.0, 2.5);
                return if factor < 1.15 { 1.0 } else { factor };
            }
        }
    }
    1.0
}

fn detect_primary_monitor(
    conn: &RustConnection,
    screen: &xproto::Screen,
    atoms: &X11Atoms,
) -> MonitorInfo {
    let scale = detect_x11_scale(conn, screen.root, atoms);
    if let Ok(cookie) = randr::get_monitors(conn, screen.root, true)
        && let Ok(reply) = cookie.reply()
        && let Some(m) = reply
            .monitors
            .iter()
            .find(|m| m.primary)
            .or_else(|| reply.monitors.first())
    {
        return MonitorInfo {
            name: format!("xrandr-{}", m.name),
            rect: RectI {
                left: i32::from(m.x),
                top: i32::from(m.y),
                right: i32::from(m.x) + i32::from(m.width),
                bottom: i32::from(m.y) + i32::from(m.height),
            },
            scale,
        };
    }

    MonitorInfo {
        name: "x11-root".to_string(),
        rect: RectI {
            left: 0,
            top: 0,
            right: i32::from(screen.width_in_pixels),
            bottom: i32::from(screen.height_in_pixels),
        },
        scale,
    }
}

fn choose_argb_or_root_visual(
    conn: &RustConnection,
    screen: &xproto::Screen,
) -> Result<(u8, u32, u32), String> {
    let alpha_visuals: Vec<u32> = render::query_pict_formats(conn)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|pf| {
            let alpha_fmts: Vec<u32> = pf
                .formats
                .iter()
                .filter(|f| {
                    f.depth == 32 && f.type_ == PictType::DIRECT && f.direct.alpha_mask != 0
                })
                .map(|f| f.id)
                .collect();
            pf.screens
                .iter()
                .flat_map(|s| s.depths.iter())
                .filter(|d| d.depth == 32)
                .flat_map(|d| d.visuals.iter())
                .filter(|pv| alpha_fmts.contains(&pv.format))
                .map(|pv| pv.visual)
                .collect()
        })
        .unwrap_or_default();

    let mut fallback_32: Option<u32> = None;
    for d in &screen.allowed_depths {
        if d.depth == 32 {
            for v in &d.visuals {
                if v.class == VisualClass::TRUE_COLOR {
                    if fallback_32.is_none() {
                        fallback_32 = Some(v.visual_id);
                    }
                    if alpha_visuals.is_empty() || alpha_visuals.contains(&v.visual_id) {
                        let cmap = conn
                            .generate_id()
                            .map_err(|e| format!("generate colormap id: {e}"))?;
                        conn.create_colormap(ColormapAlloc::NONE, cmap, screen.root, v.visual_id)
                            .map_err(|e| format!("create colormap: {e}"))?;
                        return Ok((32, v.visual_id, cmap));
                    }
                }
            }
        }
    }
    if let Some(vid) = fallback_32 {
        let cmap = conn
            .generate_id()
            .map_err(|e| format!("generate colormap id: {e}"))?;
        conn.create_colormap(ColormapAlloc::NONE, cmap, screen.root, vid)
            .map_err(|e| format!("create colormap: {e}"))?;
        return Ok((32, vid, cmap));
    }
    Ok((
        screen.root_depth,
        screen.root_visual,
        screen.default_colormap,
    ))
}

#[allow(clippy::too_many_arguments)]
fn create_overlay_window(
    conn: &RustConnection,
    root: Window,
    depth: u8,
    visual_id: u32,
    colormap: u32,
    x: i16,
    y: i16,
    w: u16,
    h: u16,
    override_redirect: bool,
    shm_available: bool,
    atoms: &X11Atoms,
) -> Result<X11Window, String> {
    let win = conn.generate_id().map_err(|e| format!("gen win id: {e}"))?;
    let events = EventMask::EXPOSURE
        | EventMask::VISIBILITY_CHANGE
        | EventMask::POINTER_MOTION
        | EventMask::ENTER_WINDOW
        | EventMask::LEAVE_WINDOW
        | EventMask::BUTTON_PRESS
        | EventMask::BUTTON_RELEASE
        | EventMask::KEY_PRESS;
    let aux = CreateWindowAux::new()
        .background_pixel(0)
        .border_pixel(0)
        .override_redirect(u32::from(override_redirect))
        .event_mask(events)
        .colormap(colormap);

    conn.create_window(
        depth,
        win,
        root,
        x,
        y,
        w,
        h,
        0,
        WindowClass::INPUT_OUTPUT,
        visual_id,
        &aux,
    )
    .map_err(|e| format!("create_window: {e}"))?;

    let gc = conn.generate_id().map_err(|e| format!("gen gc id: {e}"))?;
    conn.create_gc(gc, win, &CreateGCAux::new())
        .map_err(|e| format!("create_gc: {e}"))?;

    let _ = conn.change_property32(
        PropMode::REPLACE,
        win,
        atoms.wm_window_type,
        AtomEnum::ATOM,
        &[atoms.wm_window_type_dock],
    );
    let _ = conn.change_property32(
        PropMode::REPLACE,
        win,
        atoms.wm_state,
        AtomEnum::ATOM,
        &[
            atoms.wm_state_above,
            atoms.wm_state_sticky,
            atoms.wm_state_skip_taskbar,
            atoms.wm_state_skip_pager,
        ],
    );
    let _ =
        conn.change_window_attributes(win, &ChangeWindowAttributesAux::new().event_mask(events));

    let init_shm = if shm_available {
        ShmBuffer::new(conn, usize::from(w) * usize::from(h) * 4)
    } else {
        None
    };
    let shm_enabled = init_shm.is_some();

    Ok(X11Window {
        win,
        gc,
        depth,
        x,
        y,
        width: w,
        height: h,
        mapped: false,
        last_input_rect: None,
        last_bounding_hash: None,
        last_painted_bottom: h,
        last_raise: Instant::now() - Duration::from_secs(10),
        shm: init_shm,
        shm_enabled,
    })
}

/// Converts a logical DIP input rect to an integer X11 `Rectangle` clamped to window bounds,
/// enforcing a minimum vertical hit target so the overlay never shrinks into an unclickable sliver.
pub fn rect_f_to_x11_input_rect(
    rect: Option<RectF>,
    win_w: u16,
    win_h: u16,
    scale: f32,
    min_h_dip: f32,
) -> Option<Rectangle> {
    if win_w == 0 || win_h == 0 {
        return None;
    }
    rect.map(|r| {
        let x = (r.x * scale)
            .floor()
            .clamp(0.0, f32::from(win_w.saturating_sub(1))) as i16;
        let y = (r.y * scale)
            .floor()
            .clamp(0.0, f32::from(win_h.saturating_sub(1))) as i16;
        let max_w = win_w.saturating_sub(x as u16).max(1);
        let max_h = win_h.saturating_sub(y as u16).max(1);
        let min_h_px = (min_h_dip * scale).ceil().max(1.0) as u16;
        let width = ((r.w * scale).ceil() as u16).clamp(1, max_w);
        let height = ((r.h * scale).ceil() as u16).max(min_h_px).clamp(1, max_h);
        Rectangle {
            x,
            y,
            width,
            height,
        }
    })
}

fn x11_rect_eq(a: Option<Rectangle>, b: Option<Rectangle>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            a.x == b.x && a.y == b.y && a.width == b.width && a.height == b.height
        }
        (None, None) => true,
        _ => false,
    }
}

fn apply_input_shape(
    conn: &RustConnection,
    win: &mut X11Window,
    rect: Option<RectF>,
    scale: f32,
    min_h_dip: f32,
) {
    let next = rect_f_to_x11_input_rect(rect, win.width, win.height, scale, min_h_dip);
    if let Some(prev) = win.last_input_rect
        && x11_rect_eq(prev, next)
    {
        return;
    }
    win.last_input_rect = Some(next);
    let rects: &[Rectangle] = match &next {
        Some(r) => std::slice::from_ref(r),
        None => &[],
    };
    let _ = shape::rectangles(
        conn,
        SO::SET,
        SK::INPUT,
        ClipOrdering::UNSORTED,
        win.win,
        0,
        0,
        rects,
    );
}

pub fn compute_bounding_rects(
    bgra: &[u8],
    draw_w: u16,
    draw_h: u16,
    stride_px: u16,
) -> (Vec<Rectangle>, u64) {
    let w = usize::from(draw_w);
    let stride = usize::from(stride_px).max(w);
    if w == 0 || draw_h == 0 || stride == 0 {
        return (Vec::new(), 0xcbf2_9ce4_8422_2325);
    }
    let avail_rows = bgra.len() / (stride * 4);
    let h = usize::from(draw_h).min(avail_rows);

    let mut rects: Vec<Rectangle> = Vec::with_capacity(32);
    let mut prev_row: Vec<(i16, u16, usize)> = Vec::new();
    let mut curr_row: Vec<(i16, u16, usize)> = Vec::new();

    for y in 0..h {
        curr_row.clear();
        let row_base = y * stride * 4;
        let mut x = 0usize;
        while x < w {
            while x < w && bgra[row_base + x * 4 + 3] <= 8 {
                x += 1;
            }
            if x >= w {
                break;
            }
            let start = x;
            while x < w && bgra[row_base + x * 4 + 3] > 8 {
                x += 1;
            }
            let rx = start as i16;
            let rw = (x - start) as u16;
            if let Some(&(_, _, idx)) = prev_row.iter().find(|&&(px, pw, _)| px == rx && pw == rw) {
                rects[idx].height = rects[idx].height.saturating_add(1);
                curr_row.push((rx, rw, idx));
            } else {
                let idx = rects.len();
                rects.push(Rectangle {
                    x: rx,
                    y: y as i16,
                    width: rw,
                    height: 1,
                });
                curr_row.push((rx, rw, idx));
            }
        }
        std::mem::swap(&mut prev_row, &mut curr_row);
    }

    let mut hash = 0xcbf2_9ce4_8422_2325_u64 ^ (rects.len() as u64);
    for r in &rects {
        let packed = (u64::from(r.x as u16) << 48)
            | (u64::from(r.y as u16) << 32)
            | (u64::from(r.width) << 16)
            | u64::from(r.height);
        hash ^= packed;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    (rects, hash)
}

fn apply_bounding_shape(
    conn: &RustConnection,
    win: &mut X11Window,
    bgra: &[u8],
    w: u16,
    active_h: u16,
) {
    let draw_w = w.min(win.width);
    let draw_h = active_h.min(win.height);
    let (rects, hash) = compute_bounding_rects(bgra, draw_w, draw_h, w);
    if win.last_bounding_hash == Some(hash) {
        return;
    }
    win.last_bounding_hash = Some(hash);
    let _ = shape::rectangles(
        conn,
        SO::SET,
        SK::BOUNDING,
        ClipOrdering::UNSORTED,
        win.win,
        0,
        0,
        &rects,
    );
}

/// Finds the lowest non-transparent row (`1..=h`, or `0` if completely transparent) in premultiplied BGRA.
pub fn find_active_bottom(bgra: &[u8], w: u16, h: u16) -> u16 {
    let row_bytes = usize::from(w) * 4;
    if row_bytes == 0 || h == 0 {
        return 0;
    }
    let avail_rows = (bgra.len() / row_bytes).min(usize::from(h));
    for y in (0..avail_rows).rev() {
        let row = &bgra[y * row_bytes..(y + 1) * row_bytes];
        let (chunks, rem) = row.as_chunks::<8>();
        if chunks.iter().any(|&c| u64::from_ne_bytes(c) != 0) || rem.iter().any(|&b| b != 0) {
            return (y + 1) as u16;
        }
    }
    0
}

fn draw_island(
    conn: &RustConnection,
    win: &mut X11Window,
    host: &mut dyn PlatformHost,
    scale: f32,
    use_bounding_shape: bool,
) -> Result<bool, String> {
    let (w, h, input_rect, want_kb, bgra) = host.render_island(scale);
    if w == 0 || h == 0 {
        return Ok(want_kb);
    }
    let w16 = w as u16;
    let h16 = h as u16;
    let cur_bottom = find_active_bottom(&bgra, w16, h16.min(win.height));
    if use_bounding_shape {
        apply_bounding_shape(conn, win, &bgra, w16, cur_bottom);
    }
    let min_h_dip = if host.is_island_hidden_fullscreen() {
        6.0
    } else {
        24.0
    };
    apply_input_shape(conn, win, input_rect, scale, min_h_dip);
    put_bgra_image(conn, win, w16, h16, cur_bottom, &bgra)?;
    Ok(want_kb)
}

fn draw_dock(
    conn: &RustConnection,
    win: &mut X11Window,
    host: &mut dyn PlatformHost,
    scale: f32,
    use_bounding_shape: bool,
) -> Result<(), String> {
    let Some((w, h, input_rect, bgra)) = host.render_dock(scale) else {
        return Ok(());
    };
    if w == 0 || h == 0 {
        return Ok(());
    }
    let w16 = w as u16;
    let h16 = h as u16;
    let cur_bottom = find_active_bottom(&bgra, w16, h16.min(win.height));
    if use_bounding_shape {
        apply_bounding_shape(conn, win, &bgra, w16, cur_bottom);
    }
    apply_input_shape(conn, win, input_rect, scale, 1.0);
    put_bgra_image(conn, win, w16, h16, cur_bottom, &bgra)
}

fn composite_24bit_bgra(src: &[u8], dst: &mut [u8]) {
    for (px, out) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0.iter_mut())
    {
        let a = u16::from(px[3]);
        let inv = 255 - a;
        let bg = [30u16, 26, 40];
        out[0] = (u16::from(px[0]) + (bg[0] * inv + 127) / 255).min(255) as u8;
        out[1] = (u16::from(px[1]) + (bg[1] * inv + 127) / 255).min(255) as u8;
        out[2] = (u16::from(px[2]) + (bg[2] * inv + 127) / 255).min(255) as u8;
        out[3] = 255;
    }
}

fn put_bgra_image(
    conn: &RustConnection,
    win: &mut X11Window,
    w: u16,
    h: u16,
    cur_bottom: u16,
    bgra: &[u8],
) -> Result<(), String> {
    let draw_w = w.min(win.width);
    let draw_h = h.min(win.height);
    if draw_w == 0 || draw_h == 0 {
        return Ok(());
    }
    // Upload only rows 0..upload_h where upload_h covers both the current frame's painted height
    // and any taller rows painted on the previous frame (clearing them cleanly to transparent).
    let clamped_cur = cur_bottom.min(draw_h);
    let upload_h = clamped_cur.max(win.last_painted_bottom).min(draw_h);
    win.last_painted_bottom = clamped_cur;
    if upload_h == 0 {
        return Ok(());
    }

    let row_bytes = usize::from(w) * 4;
    let upload_bytes = (usize::from(upload_h) * row_bytes).min(bgra.len());
    if upload_bytes == 0 {
        return Ok(());
    }
    let src_band = &bgra[..upload_bytes];
    let depth = win.depth;
    let drawable = win.win;
    let gc = win.gc;

    // Fast path: zero-socket-copy MIT-SHM upload of the dirty vertical band.
    if let Some(shm_buf) = win.ensure_shm(conn, upload_bytes) {
        let dst = &mut shm_buf.as_mut_slice()[..upload_bytes];
        if depth == 32 {
            dst.copy_from_slice(src_band);
        } else {
            composite_24bit_bgra(src_band, dst);
        }
        let seg = shm_buf.seg;
        shm::put_image(
            conn,
            drawable,
            gc,
            w,
            upload_h,
            0,
            0,
            draw_w,
            upload_h,
            0,
            0,
            depth,
            ImageFormat::Z_PIXMAP.into(),
            false,
            seg,
            0,
        )
        .map_err(|e| format!("x11 shm::put_image: {e}"))?;
        return Ok(());
    }

    // Fallback: dirty-band row strips over socket so we never exceed X11 max_request_length.
    let mut upload_buf: Vec<u8>;
    let payload: &[u8] = if depth == 32 {
        src_band
    } else {
        upload_buf = vec![0u8; upload_bytes];
        composite_24bit_bgra(src_band, &mut upload_buf);
        &upload_buf
    };

    let max_rows = (65536 / row_bytes.max(1)).max(1).min(usize::from(upload_h));
    let mut y = 0usize;
    while y < usize::from(upload_h) {
        let rows = (usize::from(upload_h) - y).min(max_rows);
        let start = y * row_bytes;
        let end = (start + rows * row_bytes).min(payload.len());
        if start >= end {
            break;
        }
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            drawable,
            gc,
            w,
            rows as u16,
            0,
            y as i16,
            0,
            depth,
            &payload[start..end],
        )
        .map_err(|e| format!("x11 put_image: {e}"))?;
        y += rows;
    }
    Ok(())
}

/// Returns true for grab/ungrab/inferior crossing events that must NOT drop hover or cancel clicks.
pub fn is_spurious_crossing(mode: NotifyMode, detail: NotifyDetail) -> bool {
    matches!(mode, NotifyMode::GRAB | NotifyMode::UNGRAB) || detail == NotifyDetail::INFERIOR
}

fn point_inside_rect(r: Rectangle, x: i16, y: i16) -> bool {
    let rx = i32::from(r.x);
    let ry = i32::from(r.y);
    let px = i32::from(x);
    let py = i32::from(y);
    px >= rx && px < rx + i32::from(r.width) && py >= ry && py < ry + i32::from(r.height)
}

fn handle_x11_event(
    ev: &Event,
    island: &X11Window,
    dock: Option<&X11Window>,
    scale: f32,
    keymap: &(u8, u8, Vec<u32>),
    host: &mut dyn PlatformHost,
) {
    let window_for = |w: Window| -> Option<(WindowRole, &X11Window)> {
        if w == island.win {
            Some((WindowRole::Island, island))
        } else if let Some(d) = dock
            && d.win == w
        {
            Some((WindowRole::Dock, d))
        } else {
            None
        }
    };

    match ev {
        Event::EnterNotify(e) => {
            if is_spurious_crossing(e.mode, e.detail) {
                return;
            }
            if let Some((role, _)) = window_for(e.event) {
                host.handle_input(PlatformInput::PointerEnter {
                    role,
                    x: f32::from(e.event_x) / scale,
                    y: f32::from(e.event_y) / scale,
                });
            }
        }
        Event::LeaveNotify(e) => {
            if is_spurious_crossing(e.mode, e.detail) {
                return;
            }
            if let Some((role, _)) = window_for(e.event) {
                host.handle_input(PlatformInput::PointerLeave { role });
            }
        }
        Event::MotionNotify(e) => {
            if let Some((role, _)) = window_for(e.event) {
                host.handle_input(PlatformInput::PointerMove {
                    role,
                    x: f32::from(e.event_x) / scale,
                    y: f32::from(e.event_y) / scale,
                });
            }
        }
        Event::ButtonPress(e) => {
            if let Some((role, _)) = window_for(e.event) {
                match e.detail {
                    4 => host.handle_input(PlatformInput::Scroll {
                        role,
                        delta_y: -36.0,
                    }),
                    5 => host.handle_input(PlatformInput::Scroll {
                        role,
                        delta_y: 36.0,
                    }),
                    btn => host.handle_input(PlatformInput::ButtonPress {
                        role,
                        x: f32::from(e.event_x) / scale,
                        y: f32::from(e.event_y) / scale,
                        button: u32::from(btn),
                    }),
                }
            }
        }
        Event::ButtonRelease(e) => {
            if let Some((role, win)) = window_for(e.event)
                && e.detail != 4
                && e.detail != 5
            {
                host.handle_input(PlatformInput::ButtonRelease {
                    role,
                    x: f32::from(e.event_x) / scale,
                    y: f32::from(e.event_y) / scale,
                    button: u32::from(e.detail),
                });
                // Since UNGRAB LeaveNotify is ignored, cleanly emit PointerLeave if a drag ended outside.
                if let Some(Some(rect)) = win.last_input_rect
                    && !point_inside_rect(rect, e.event_x, e.event_y)
                {
                    host.handle_input(PlatformInput::PointerLeave { role });
                }
            }
        }
        Event::KeyPress(e) => {
            if let Some(input) = decode_x11_key(keymap, e.detail, u16::from(e.state)) {
                host.handle_input(input);
            }
        }
        _ => {}
    }
}

fn load_keymap(conn: &RustConnection) -> (u8, u8, Vec<u32>) {
    let min = conn.setup().min_keycode;
    let max = conn.setup().max_keycode;
    let count = max.saturating_sub(min).saturating_add(1);
    if let Ok(cookie) = conn.get_keyboard_mapping(min, count)
        && let Ok(reply) = cookie.reply()
    {
        return (min, reply.keysyms_per_keycode, reply.keysyms);
    }
    (min, 0, Vec::new())
}

pub fn decode_x11_key(
    keymap: &(u8, u8, Vec<u32>),
    keycode: u8,
    state: u16,
) -> Option<PlatformInput> {
    let (min, per, syms) = keymap;
    if *per == 0 || keycode < *min {
        return None;
    }
    let shift = (state & 1) != 0;
    let caps = (state & 2) != 0;
    let ctrl = (state & 4) != 0;
    let num_lock = (state & 0x10) != 0;
    let mode_switch = (state & 0x80) != 0;
    let xkb_group = usize::from((state >> 13) & 3);
    let per_u = usize::from(*per);
    let base = usize::from(keycode - *min) * per_u;
    let sym_at = |c: usize| -> Option<u32> {
        (c < per_u)
            .then(|| syms.get(base + c).copied())
            .flatten()
            .filter(|&s| s != 0)
    };

    if ctrl && let Some(base_sym) = sym_at(0) {
        match base_sym {
            0x0076 | 0x0056 => return Some(PlatformInput::Key(Key::Paste)),
            0x0063 | 0x0043 => return Some(PlatformInput::Key(Key::Copy)),
            0x0061 | 0x0041 => return Some(PlatformInput::Key(Key::SelectAll)),
            _ => {}
        }
    }

    let is_keypad = |s: u32| (0xFF80..=0xFFBD).contains(&s);
    let k0 = sym_at(xkb_group * 2).or_else(|| sym_at(0));
    let k1 = sym_at(xkb_group * 2 + 1).or_else(|| sym_at(1));
    if k0.is_some_and(is_keypad) || k1.is_some_and(is_keypad) {
        let use_num_col = num_lock ^ shift;
        let sym = if use_num_col {
            k1.filter(|&s| is_keypad(s) || keysym_to_char(s).is_some())
                .or(k0)
        } else {
            k0.or(k1)
        }?;
        return keysym_to_input(sym);
    }

    let mut sym = if mode_switch {
        sym_at(4 + usize::from(shift))
            .or_else(|| sym_at(2 + usize::from(shift)))
            .or_else(|| if shift { sym_at(1) } else { None })
            .or_else(|| sym_at(0))?
    } else {
        let col = xkb_group * 2 + usize::from(shift);
        sym_at(col)
            .or_else(|| if shift { sym_at(1) } else { None })
            .or_else(|| sym_at(0))?
    };

    // If CapsLock is active without Shift and X11 keysym entry didn't pick uppercase, toggle case for Latin letters.
    if caps
        && !shift
        && !mode_switch
        && xkb_group == 0
        && let Some(up) = sym_at(1)
        && keysym_is_letter(sym)
    {
        sym = up;
    }

    keysym_to_input(sym)
}

fn keysym_is_letter(sym: u32) -> bool {
    matches!(
        sym,
        0x0061..=0x007A
            | 0x00E0..=0x00F6
            | 0x00F8..=0x00FE
            | 0x01B1..=0x01BF
            | 0x02B1..=0x02BF
    )
}

pub fn keysym_to_input(sym: u32) -> Option<PlatformInput> {
    match sym {
        0xFF08 => Some(PlatformInput::Key(Key::Backspace)),
        0xFFFF | 0xFF9F => Some(PlatformInput::Key(Key::Delete)),
        0xFF0D | 0xFF8D => Some(PlatformInput::Key(Key::Enter)),
        0xFF1B => Some(PlatformInput::Key(Key::Escape)),
        0xFF51 | 0xFF96 => Some(PlatformInput::Key(Key::Left)),
        0xFF52 | 0xFF97 => Some(PlatformInput::Key(Key::Up)),
        0xFF53 | 0xFF98 => Some(PlatformInput::Key(Key::Right)),
        0xFF54 | 0xFF99 => Some(PlatformInput::Key(Key::Down)),
        0xFF50 | 0xFF95 => Some(PlatformInput::Key(Key::Home)),
        0xFF57 | 0xFF9C => Some(PlatformInput::Key(Key::End)),
        0xFF09 => Some(PlatformInput::Key(Key::Tab)),
        _ => keysym_to_char(sym).map(PlatformInput::Char),
    }
}

pub fn keysym_to_char(sym: u32) -> Option<char> {
    match sym {
        // ASCII + Latin-1 printable
        0x0020..=0x007E | 0x00A0..=0x00FF => char::from_u32(sym),
        0x20AC => Some('€'),
        // Numeric keypad
        0xFF80 => Some(' '),
        0xFFAA => Some('*'),
        0xFFAB => Some('+'),
        0xFFAC => Some(','),
        0xFFAD => Some('-'),
        0xFFAE => Some('.'),
        0xFFAF => Some('/'),
        0xFFB0..=0xFFB9 => char::from_u32(b'0' as u32 + (sym - 0xFFB0)),
        0xFFBD => Some('='),
        // Turkish X11 keysyms (ISO-8859-9 / Latin-5 / Latin-3)
        0x01AA => Some('Ş'),
        0x01BA => Some('ş'),
        0x02A9 => Some('İ'),
        0x02AB => Some('Ğ'),
        0x02B9 => Some('ı'),
        0x02BB => Some('ğ'),
        // Direct Unicode keysyms (0x01000000 + codepoint)
        0x0100_0000..=0x0110_FFFF => char::from_u32(sym - 0x0100_0000),
        _ => None,
    }
}

struct WindowMeta {
    win: Window,
    in_client_list: bool,
    is_taskbar: bool,
    is_hidden: bool,
    is_fullscreen: bool,
    is_maximized: bool,
    wm_class_raw: Vec<u8>,
    wm_class_primary: Option<String>,
}

fn parse_wm_class_primary(raw: &[u8]) -> Option<String> {
    let last = raw.rsplit(|&b| b == 0).find(|s| !s.is_empty())?;
    let s = String::from_utf8_lossy(last).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

/// Scores how well a raw `WM_CLASS` property (`instance\0class\0`) matches `target`:
/// `2` = exact case-insensitive match on instance or class, `1` = substring match, `0` = no match.
pub fn wm_class_match_score(raw_wm_class: &[u8], target: &str) -> u8 {
    let target_low = target.trim().to_ascii_lowercase();
    if target_low.is_empty() {
        return 0;
    }
    let mut best = 0u8;
    for part in raw_wm_class.split(|&b| b == 0).filter(|s| !s.is_empty()) {
        let p = String::from_utf8_lossy(part).trim().to_ascii_lowercase();
        if p.is_empty() {
            continue;
        }
        if p == target_low {
            return 2;
        }
        if p.contains(&target_low) || target_low.contains(&p) {
            best = best.max(1);
        }
    }
    best
}

/// Queries `_NET_ACTIVE_WINDOW`, `_NET_CLIENT_LIST`, and all per-window properties in 2 pipelined
/// X11 round-trips instead of `3 * N` serial blocking calls. Disappeared windows are safely skipped.
fn query_desktop_windows_pipelined(
    conn: &RustConnection,
    root: Window,
    atoms: &X11Atoms,
    own_island: Window,
    own_dock: Option<Window>,
) -> (Option<Window>, Vec<WindowMeta>) {
    // Round-trip 1: pipeline root active window + client list requests.
    let active_cookie = conn
        .get_property(false, root, atoms.active_window, AtomEnum::WINDOW, 0, 1)
        .ok();
    let list_cookie = conn
        .get_property(false, root, atoms.client_list, AtomEnum::WINDOW, 0, 128)
        .ok();

    let active_win = active_cookie
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut it| it.next()))
        .filter(|&w| w != 0 && w != own_island && Some(w) != own_dock);

    let mut targets: Vec<(Window, bool)> = Vec::new();
    if let Some(reply) = list_cookie.and_then(|c| c.reply().ok())
        && let Some(iter) = reply.value32()
    {
        for w in iter {
            if w != 0
                && w != own_island
                && Some(w) != own_dock
                && !targets.iter().any(|&(tw, _)| tw == w)
            {
                targets.push((w, true));
            }
        }
    }
    if let Some(aw) = active_win
        && !targets.iter().any(|&(tw, _)| tw == aw)
    {
        targets.push((aw, false));
    }

    if targets.is_empty() {
        return (active_win, Vec::new());
    }

    // Round-trip 2: send all per-window get_property requests before reading any replies.
    let mut pending = Vec::with_capacity(targets.len());
    for &(w, in_client_list) in &targets {
        let c_type = conn
            .get_property(false, w, atoms.wm_window_type, AtomEnum::ATOM, 0, 16)
            .ok();
        let c_state = conn
            .get_property(false, w, atoms.wm_state, AtomEnum::ATOM, 0, 16)
            .ok();
        let c_class = conn
            .get_property(false, w, atoms.wm_class, AtomEnum::STRING, 0, 64)
            .ok();
        let c_icccm = conn
            .get_property(false, w, atoms.icccm_wm_state, AtomEnum::ANY, 0, 2)
            .ok();
        pending.push((w, in_client_list, c_type, c_state, c_class, c_icccm));
    }

    let mut metas = Vec::with_capacity(pending.len());
    for (win, in_client_list, c_type, c_state, c_class, c_icccm) in pending {
        let Some(class_reply) = c_class.and_then(|c| c.reply().ok()) else {
            // Window disappeared or inaccessible; drain remaining cookies cleanly without failing.
            let _ = c_type.and_then(|c| c.reply().ok());
            let _ = c_state.and_then(|c| c.reply().ok());
            let _ = c_icccm.and_then(|c| c.reply().ok());
            continue;
        };
        let wtypes: Vec<u32> = c_type
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|it| it.collect()))
            .unwrap_or_default();
        let wm_state: Vec<u32> = c_state
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|it| it.collect()))
            .unwrap_or_default();
        let icccm_state = c_icccm
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().and_then(|mut it| it.next()));

        let is_taskbar = !wtypes.contains(&atoms.wm_window_type_desktop)
            && !wtypes.contains(&atoms.wm_window_type_dock)
            && !wtypes.contains(&atoms.wm_window_type_notification)
            && !wm_state.contains(&atoms.wm_state_skip_taskbar);
        let is_hidden = wm_state.contains(&atoms.wm_state_hidden) || icccm_state == Some(3);
        let is_fullscreen = wm_state.contains(&atoms.wm_state_fullscreen);
        let is_maximized = wm_state.contains(&atoms.wm_state_max_vert)
            && wm_state.contains(&atoms.wm_state_max_horz);
        let wm_class_primary = parse_wm_class_primary(&class_reply.value);

        metas.push(WindowMeta {
            win,
            in_client_list,
            is_taskbar,
            is_hidden,
            is_fullscreen,
            is_maximized,
            wm_class_raw: class_reply.value,
            wm_class_primary,
        });
    }

    (active_win, metas)
}

fn activate_window_by_class(
    conn: &RustConnection,
    root: Window,
    atoms: &X11Atoms,
    target_class: &str,
    own_island: Window,
    own_dock: Option<Window>,
) {
    let (_, metas) = query_desktop_windows_pipelined(conn, root, atoms, own_island, own_dock);
    let mut best: Option<(u8, bool, Window)> = None;
    for m in &metas {
        if !m.is_taskbar {
            continue;
        }
        let score = wm_class_match_score(&m.wm_class_raw, target_class);
        if score == 0 {
            continue;
        }
        let better = match best {
            None => true,
            Some((best_score, best_hidden, _)) => {
                score > best_score || (score == best_score && (m.is_hidden || !best_hidden))
            }
        };
        if better {
            best = Some((score, m.is_hidden, m.win));
        }
    }

    if let Some((_, is_hidden, w)) = best {
        if is_hidden {
            let _ = conn.map_window(w);
        }
        // Source indication 2 = pager/dock/panel (honored without focus-stealing suppression).
        let ev = ClientMessageEvent::new(32, w, atoms.active_window, [2, CURRENT_TIME, 0, 0, 0]);
        let _ = conn.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        );
        raise_window(conn, w);
        let _ = conn.flush();
    }
}

fn minimize_window_by_class(
    conn: &RustConnection,
    root: Window,
    atoms: &X11Atoms,
    target_class: &str,
    own_island: Window,
    own_dock: Option<Window>,
) {
    let (active_win, metas) =
        query_desktop_windows_pipelined(conn, root, atoms, own_island, own_dock);
    let mut best: Option<(bool, u8, Window)> = None;
    for m in &metas {
        if !m.is_taskbar || m.is_hidden {
            continue;
        }
        let score = wm_class_match_score(&m.wm_class_raw, target_class);
        if score == 0 {
            continue;
        }
        let is_active = Some(m.win) == active_win;
        let better = match best {
            None => true,
            Some((best_active, best_score, _)) => {
                (is_active && !best_active) || (is_active == best_active && score >= best_score)
            }
        };
        if better {
            best = Some((is_active, score, m.win));
        }
    }

    if let Some((_, _, w)) = best {
        // ICCCM 4.1.4 XIconifyWindow wire protocol: WM_CHANGE_STATE with IconicState (3).
        let ev = ClientMessageEvent::new(32, w, atoms.wm_change_state, [3, 0, 0, 0, 0]);
        let _ = conn.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        );
        let _ = conn.flush();
    }
}

fn close_window_by_class(
    conn: &RustConnection,
    root: Window,
    atoms: &X11Atoms,
    target_class: &str,
    own_island: Window,
    own_dock: Option<Window>,
) {
    let (active_win, metas) =
        query_desktop_windows_pipelined(conn, root, atoms, own_island, own_dock);
    let mut best: Option<(bool, bool, u8, Window)> = None;
    for m in &metas {
        if !m.is_taskbar {
            continue;
        }
        let score = wm_class_match_score(&m.wm_class_raw, target_class);
        if score == 0 {
            continue;
        }
        let is_active = Some(m.win) == active_win;
        let visible = !m.is_hidden;
        let better = match best {
            None => true,
            Some((b_act, b_vis, b_score, _)) => {
                (is_active, visible, score) > (b_act, b_vis, b_score)
            }
        };
        if better {
            best = Some((is_active, visible, score, m.win));
        }
    }

    if let Some((_, _, _, w)) = best {
        // EWMH _NET_CLOSE_WINDOW with source indication 2 (pager/dock).
        let ev = ClientMessageEvent::new(32, w, atoms.wm_close_window, [CURRENT_TIME, 2, 0, 0, 0]);
        let _ = conn.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            ev,
        );
        let _ = conn.flush();
    }
}

fn poll_desktop_windows(
    conn: &RustConnection,
    root: Window,
    atoms: &X11Atoms,
    own_island: Window,
    own_dock: Option<Window>,
) -> DesktopWindowState {
    let mut state = DesktopWindowState::default();
    let (active_win, metas) =
        query_desktop_windows_pipelined(conn, root, atoms, own_island, own_dock);

    for m in &metas {
        if !m.is_taskbar {
            continue;
        }
        if Some(m.win) == active_win && !m.is_hidden {
            state.active_app = m.wm_class_primary.clone();
            state.has_fullscreen = m.is_fullscreen;
            state.has_maximized = m.is_maximized;
        }
        if m.in_client_list
            && let Some(ref cls) = m.wm_class_primary
            && !state.running_classes.contains(cls)
        {
            state.running_classes.push(cls.clone());
        }
    }

    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_turkish_and_unicode_keysyms() {
        assert_eq!(keysym_to_char(0x02BB), Some('ğ'));
        assert_eq!(keysym_to_char(0x02AB), Some('Ğ'));
        assert_eq!(keysym_to_char(0x02B9), Some('ı'));
        assert_eq!(keysym_to_char(0x02A9), Some('İ'));
        assert_eq!(keysym_to_char(0x01BA), Some('ş'));
        assert_eq!(keysym_to_char(0x01AA), Some('Ş'));
        assert_eq!(keysym_to_char(0x00E7), Some('ç'));
        assert_eq!(keysym_to_char(0x00F6), Some('ö'));
        assert_eq!(keysym_to_char(0x00FC), Some('ü'));
        assert_eq!(keysym_to_char(0x20AC), Some('€'));
        assert_eq!(keysym_to_char(0x0100_20AC), Some('€'));
        assert_eq!(keysym_to_char(0xFFB7), Some('7'));
        assert_eq!(keysym_to_char(0xFFAA), Some('*'));
        assert_eq!(keysym_to_char(0xFF80), Some(' '));
        assert_eq!(keysym_to_char(0xFFBD), Some('='));

        let map = (10u8, 2u8, vec![0x0076, 0x0056]);
        assert!(matches!(
            decode_x11_key(&map, 10, 4),
            Some(PlatformInput::Key(Key::Paste))
        ));
    }

    #[test]
    fn decodes_numpad_numlock_and_altgr_bounds_safely() {
        // Keycode 79: col0=KP_Home (0xFF95), col1=KP_7 (0xFFB7)
        // Keycode 80: col0=KP_Multiply (0xFFAA), col1=0
        let map = (79u8, 4u8, vec![0xFF95, 0xFFB7, 0, 0, 0xFFAA, 0, 0, 0]);
        // NumLock OFF -> Home
        assert!(matches!(
            decode_x11_key(&map, 79, 0),
            Some(PlatformInput::Key(Key::Home))
        ));
        // NumLock ON (0x10) -> '7'
        assert!(matches!(
            decode_x11_key(&map, 79, 0x10),
            Some(PlatformInput::Char('7'))
        ));
        // NumLock ON + Shift -> Home
        assert!(matches!(
            decode_x11_key(&map, 79, 0x11),
            Some(PlatformInput::Key(Key::Home))
        ));
        // NumLock OFF + Shift -> '7'
        assert!(matches!(
            decode_x11_key(&map, 79, 0x01),
            Some(PlatformInput::Char('7'))
        ));
        // NumLock ON on KP_Multiply -> '*'
        assert!(matches!(
            decode_x11_key(&map, 80, 0x10),
            Some(PlatformInput::Char('*'))
        ));

        // AltGr (Mod5 = 0x80) and bounds check: keycode 10 has per=4, next keycode 11 starts at idx 4.
        let tr_map = (
            10u8,
            4u8,
            vec![
                0x0065, 0x0045, 0x20AC, 0x0000, 0x0071, 0x0051, 0x0040, 0x0000,
            ],
        );
        assert!(matches!(
            decode_x11_key(&tr_map, 10, 0x80),
            Some(PlatformInput::Char('€'))
        ));
        // High xkb_group should not overflow into keycode 11's '@' symbol
        assert!(matches!(
            decode_x11_key(&tr_map, 10, 1 << 13),
            Some(PlatformInput::Char('€'))
        ));
        assert!(matches!(
            decode_x11_key(&tr_map, 10, 2 << 13),
            Some(PlatformInput::Char('e'))
        ));

        // 6-column Turkish Q XKB map: ['q','Q','q','Q','@',0] with AltGr (0x80) -> '@'
        let tr_6col = (24u8, 6u8, vec![0x0071, 0x0051, 0x0071, 0x0051, 0x0040, 0]);
        assert!(matches!(
            decode_x11_key(&tr_6col, 24, 0x80),
            Some(PlatformInput::Char('@'))
        ));

        // Turkish kpdl(comma): [KP_Delete (0xFF9F), comma (0x002C)] with NumLock -> ','
        let kpdl_map = (91u8, 2u8, vec![0xFF9F, 0x002C]);
        assert!(matches!(
            decode_x11_key(&kpdl_map, 91, 0x10),
            Some(PlatformInput::Char(','))
        ));
        assert!(matches!(
            decode_x11_key(&kpdl_map, 91, 0),
            Some(PlatformInput::Key(Key::Delete))
        ));
    }

    #[test]
    fn bounding_rects_merges_vertical_spans_and_clips_transparent_margin() {
        // 6x5 image with transparent margin and 2x3 opaque rectangle at x=2..4, y=1..4
        let w = 6u16;
        let h = 5u16;
        let mut bgra = vec![0u8; usize::from(w) * usize::from(h) * 4];
        for y in 1..4 {
            for x in 2..4 {
                let i = (y * usize::from(w) + x) * 4;
                bgra[i + 3] = 255;
            }
        }
        let (rects, hash) = compute_bounding_rects(&bgra, w, h, w);
        assert_eq!(rects.len(), 1);
        assert_eq!(rects[0].x, 2);
        assert_eq!(rects[0].y, 1);
        assert_eq!(rects[0].width, 2);
        assert_eq!(rects[0].height, 3);
        assert_ne!(hash, 0);
    }

    #[test]
    fn compute_island_y_respects_gnome_top_bar_workarea() {
        let mon = RectI {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        // GNOME 28px top bar -> workarea starts at y=28
        let wa_bar = RectI {
            left: 0,
            top: 28,
            right: 1920,
            bottom: 1080,
        };
        assert_eq!(compute_island_y(mon, Some(wa_bar)), 28);
        // No top bar -> y=0
        assert_eq!(compute_island_y(mon, Some(mon)), 0);
        assert_eq!(compute_island_y(mon, None), 0);
        // Non-overlapping monitor workarea ignored
        let other = RectI {
            left: 1920,
            top: 32,
            right: 3840,
            bottom: 1080,
        };
        assert_eq!(compute_island_y(mon, Some(other)), 0);
    }

    #[test]
    fn find_active_bottom_detects_lowest_non_zero_row() {
        let w = 10u16;
        let h = 20u16;
        let mut bgra = vec![0u8; usize::from(w) * usize::from(h) * 4];
        assert_eq!(find_active_bottom(&bgra, w, h), 0);
        // Paint a single pixel on row 7
        bgra[(7 * usize::from(w) + 3) * 4 + 3] = 200;
        assert_eq!(find_active_bottom(&bgra, w, h), 8);
        // Clear row 7 -> returns 0 again
        bgra[(7 * usize::from(w) + 3) * 4 + 3] = 0;
        assert_eq!(find_active_bottom(&bgra, w, h), 0);
    }

    #[test]
    fn input_rect_conversion_quantizes_and_prevents_unclickable_sliver() {
        let a = rect_f_to_x11_input_rect(
            Some(RectF::new(100.1, 0.0, 200.2, 5.0)),
            600,
            300,
            1.0,
            24.0,
        );
        let b = rect_f_to_x11_input_rect(
            Some(RectF::new(100.4, 0.0, 200.8, 5.0)),
            600,
            300,
            1.0,
            24.0,
        );
        assert!(x11_rect_eq(
            a,
            Some(Rectangle {
                x: 100,
                y: 0,
                width: 201,
                height: 24,
            })
        ));
        assert!(x11_rect_eq(a, b));
        assert!(rect_f_to_x11_input_rect(None, 600, 300, 1.0, 24.0).is_none());
    }

    #[test]
    fn crossing_filter_ignores_grab_ungrab_and_inferior() {
        assert!(is_spurious_crossing(
            NotifyMode::GRAB,
            NotifyDetail::NONLINEAR
        ));
        assert!(is_spurious_crossing(
            NotifyMode::UNGRAB,
            NotifyDetail::ANCESTOR
        ));
        assert!(is_spurious_crossing(
            NotifyMode::NORMAL,
            NotifyDetail::INFERIOR
        ));
        assert!(!is_spurious_crossing(
            NotifyMode::NORMAL,
            NotifyDetail::NONLINEAR
        ));
    }

    #[test]
    fn wm_class_matching_prefers_exact_over_substring() {
        let raw = b"Navigator\0firefox\0";
        assert_eq!(wm_class_match_score(raw, "firefox"), 2);
        assert_eq!(wm_class_match_score(raw, "Navigator"), 2);
        assert_eq!(wm_class_match_score(raw, "fire"), 1);
        assert_eq!(wm_class_match_score(raw, "chromium"), 0);
    }
}

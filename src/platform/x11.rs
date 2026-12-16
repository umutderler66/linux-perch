//! Native X11 backend using `x11rb` (XRandR, EWMH, ARGB visual, XShape click-through).

use std::time::{Duration, Instant};

use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::randr;
use x11rb::protocol::shape::{self, SK, SO};
use x11rb::protocol::xproto::{
    self, AtomEnum, BackPixmap, ChangeWindowAttributesAux, ClipOrdering, ColormapAlloc,
    ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, ImageFormat, PropMode, Rectangle,
    VisualClass, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::config::DockEdge;
use crate::geometry::{RectF, RectI};
use crate::panels::Key;
use crate::platform::{
    DesktopWindowState, DockSurfaceSpec, MonitorInfo, PlatformHost, PlatformInput, WindowRole,
    sleep_frame_budget,
};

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
    wm_strut_partial: u32,
    active_window: u32,
    client_list: u32,
    supporting_wm_check: u32,
    wm_class: u32,
}

impl X11Atoms {
    fn intern(conn: &RustConnection) -> Result<Self, String> {
        let get = |name: &[u8]| -> Result<u32, String> {
            conn.intern_atom(false, name)
                .map_err(|e| format!("intern atom: {e}"))?
                .reply()
                .map(|r| r.atom)
                .map_err(|e| format!("intern reply: {e}"))
        };
        Ok(Self {
            wm_window_type: get(b"_NET_WM_WINDOW_TYPE")?,
            wm_window_type_dock: get(b"_NET_WM_WINDOW_TYPE_DOCK")?,
            wm_state: get(b"_NET_WM_STATE")?,
            wm_state_above: get(b"_NET_WM_STATE_ABOVE")?,
            wm_state_sticky: get(b"_NET_WM_STATE_STICKY")?,
            wm_state_skip_taskbar: get(b"_NET_WM_STATE_SKIP_TASKBAR")?,
            wm_state_skip_pager: get(b"_NET_WM_STATE_SKIP_PAGER")?,
            wm_state_fullscreen: get(b"_NET_WM_STATE_FULLSCREEN")?,
            wm_state_max_vert: get(b"_NET_WM_STATE_MAXIMIZED_VERT")?,
            wm_state_max_horz: get(b"_NET_WM_STATE_MAXIMIZED_HORZ")?,
            wm_strut_partial: get(b"_NET_WM_STRUT_PARTIAL")?,
            active_window: get(b"_NET_ACTIVE_WINDOW")?,
            client_list: get(b"_NET_CLIENT_LIST")?,
            supporting_wm_check: get(b"_NET_SUPPORTING_WM_CHECK")?,
            wm_class: AtomEnum::WM_CLASS.into(),
        })
    }
}

struct X11Window {
    win: Window,
    gc: u32,
    depth: u8,
    width: u16,
    height: u16,
    last_input_rect: Option<RectF>,
}

pub fn run(host: &mut dyn PlatformHost, opts: X11RunOptions) -> Result<(), String> {
    let (conn, screen_num) =
        RustConnection::connect(None).map_err(|e| format!("x11 connect: {e}"))?;
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    let atoms = X11Atoms::intern(&conn)?;

    let monitor = detect_primary_monitor(&conn, screen);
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

    let (depth, visual_id, colormap) = choose_argb_or_root_visual(&conn, screen)?;

    let island_w = opts.island_size_px.0.max(520);
    let island_h = opts.island_size_px.1.max(260);
    let island_x = (monitor.rect.left + (monitor.rect.width() - i32::from(island_w)) / 2) as i16;
    let island_y = monitor.rect.top as i16;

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
        !has_ewmh_wm,
        &atoms,
    )?;

    if opts.island_reserve_px > 0 && has_ewmh_wm {
        set_top_strut(
            &conn,
            island_win.win,
            &atoms,
            opts.island_reserve_px,
            monitor.rect.left as u32,
            (monitor.rect.right - 1).max(0) as u32,
        );
    }
    conn.map_window(island_win.win)
        .map_err(|e| format!("map island: {e}"))?;

    let mut dock_win = if let Some(spec) = &opts.dock {
        let dw = (spec.width_dip.ceil() as u16).max(120);
        let dh = (spec.height_dip.ceil() as u16).max(40);
        let (dx, dy) = match spec.edge {
            DockEdge::Bottom => (
                monitor.rect.left + (monitor.rect.width() - i32::from(dw)) / 2,
                monitor.rect.bottom - i32::from(dh) - 10,
            ),
            DockEdge::Top => (
                monitor.rect.left + (monitor.rect.width() - i32::from(dw)) / 2,
                monitor.rect.top + 10,
            ),
            DockEdge::Left => (
                monitor.rect.left + 10,
                monitor.rect.top + (monitor.rect.height() - i32::from(dh)) / 2,
            ),
            DockEdge::Right => (
                monitor.rect.right - i32::from(dw) - 10,
                monitor.rect.top + (monitor.rect.height() - i32::from(dh)) / 2,
            ),
        };
        let w = create_overlay_window(
            &conn,
            root,
            depth,
            visual_id,
            colormap,
            dx as i16,
            dy as i16,
            dw,
            dh,
            !has_ewmh_wm,
            &atoms,
        )?;
        conn.map_window(w.win)
            .map_err(|e| format!("map dock: {e}"))?;
        Some(w)
    } else {
        None
    };

    conn.flush().map_err(|e| format!("x11 flush: {e}"))?;
    log::info!(
        "X11 backend initialized: monitor {}x{}, depth={}, ewmh_wm={}, dock={}",
        monitor.rect.width(),
        monitor.rect.height(),
        depth,
        has_ewmh_wm,
        dock_win.is_some()
    );

    // Initial render
    draw_island(&conn, &mut island_win, host, monitor.scale)?;
    if let Some(dw) = &mut dock_win {
        draw_dock(&conn, dw, host, monitor.scale)?;
    }

    let start = Instant::now();
    let mut last_tick = start;
    let mut last_wm_poll = start - Duration::from_secs(5);
    let keymap = load_keymap(&conn);

    loop {
        let frame_start = Instant::now();
        if host.should_quit() {
            break;
        }
        if let Some(ms) = opts.smoke_exit_ms
            && start.elapsed() >= Duration::from_millis(ms)
        {
            log::info!("X11 smoke test timer ({ms} ms) completed cleanly");
            break;
        }

        while let Ok(Some(ev)) = conn.poll_for_event() {
            handle_x11_event(
                &ev,
                &island_win,
                dock_win.as_ref(),
                monitor.scale,
                &keymap,
                host,
            );
        }

        if last_wm_poll.elapsed() >= Duration::from_millis(500) {
            last_wm_poll = Instant::now();
            let ws = poll_desktop_windows(
                &conn,
                root,
                &atoms,
                island_win.win,
                dock_win.as_ref().map(|d| d.win),
            );
            host.handle_input(PlatformInput::DesktopState(ws));
        }

        let dt = (frame_start - last_tick).as_secs_f32().clamp(0.001, 0.1);
        last_tick = frame_start;
        let changed = host.tick(dt);

        if changed || host.island_needs_redraw() {
            draw_island(&conn, &mut island_win, host, monitor.scale)?;
        }
        if let Some(dw) = &mut dock_win
            && (changed || host.dock_needs_redraw())
        {
            draw_dock(&conn, dw, host, monitor.scale)?;
        }

        let _ = conn.flush();
        sleep_frame_budget(frame_start.elapsed(), 60);
    }

    Ok(())
}

fn detect_primary_monitor(conn: &RustConnection, screen: &xproto::Screen) -> MonitorInfo {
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
            scale: 1.0,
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
        scale: 1.0,
    }
}

fn choose_argb_or_root_visual(
    conn: &RustConnection,
    screen: &xproto::Screen,
) -> Result<(u8, u32, u32), String> {
    for d in &screen.allowed_depths {
        if d.depth == 32 {
            for v in &d.visuals {
                if v.class == VisualClass::TRUE_COLOR {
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
    atoms: &X11Atoms,
) -> Result<X11Window, String> {
    let win = conn.generate_id().map_err(|e| format!("gen win id: {e}"))?;
    let events = EventMask::EXPOSURE
        | EventMask::POINTER_MOTION
        | EventMask::ENTER_WINDOW
        | EventMask::LEAVE_WINDOW
        | EventMask::BUTTON_PRESS
        | EventMask::BUTTON_RELEASE
        | EventMask::KEY_PRESS;
    let aux = CreateWindowAux::new()
        .background_pixmap(BackPixmap::NONE)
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

    Ok(X11Window {
        win,
        gc,
        depth,
        width: w,
        height: h,
        last_input_rect: None,
    })
}

fn set_top_strut(
    conn: &RustConnection,
    win: Window,
    atoms: &X11Atoms,
    top_h: u32,
    start_x: u32,
    end_x: u32,
) {
    let strut = [0, 0, top_h, 0, 0, 0, 0, 0, start_x, end_x, 0, 0];
    let _ = conn.change_property32(
        PropMode::REPLACE,
        win,
        atoms.wm_strut_partial,
        AtomEnum::CARDINAL,
        &strut,
    );
}

fn apply_input_shape(conn: &RustConnection, win: &mut X11Window, rect: Option<RectF>, scale: f32) {
    if rect == win.last_input_rect {
        return;
    }
    win.last_input_rect = rect;
    let rects: Vec<Rectangle> = match rect {
        Some(r) => vec![Rectangle {
            x: (r.x * scale).floor() as i16,
            y: (r.y * scale).floor() as i16,
            width: ((r.w * scale).ceil() as u16).max(1),
            height: ((r.h * scale).ceil() as u16).max(1),
        }],
        None => Vec::new(),
    };
    let _ = shape::rectangles(
        conn,
        SO::SET,
        SK::INPUT,
        ClipOrdering::UNSORTED,
        win.win,
        0,
        0,
        &rects,
    );
}

fn draw_island(
    conn: &RustConnection,
    win: &mut X11Window,
    host: &mut dyn PlatformHost,
    scale: f32,
) -> Result<(), String> {
    let (w, h, input_rect, _kb, bgra) = host.render_island(scale);
    if w == 0 || h == 0 {
        return Ok(());
    }
    apply_input_shape(conn, win, input_rect, scale);
    put_bgra_image(conn, win, w as u16, h as u16, &bgra)
}

fn draw_dock(
    conn: &RustConnection,
    win: &mut X11Window,
    host: &mut dyn PlatformHost,
    scale: f32,
) -> Result<(), String> {
    let Some((w, h, input_rect, bgra)) = host.render_dock(scale) else {
        return Ok(());
    };
    if w == 0 || h == 0 {
        return Ok(());
    }
    apply_input_shape(conn, win, input_rect, scale);
    put_bgra_image(conn, win, w as u16, h as u16, &bgra)
}

fn put_bgra_image(
    conn: &RustConnection,
    win: &X11Window,
    w: u16,
    h: u16,
    bgra: &[u8],
) -> Result<(), String> {
    let draw_w = w.min(win.width);
    let draw_h = h.min(win.height);
    if draw_w == 0 || draw_h == 0 {
        return Ok(());
    }
    // For 24-bit Xvfb / non-composited X11 visuals, composite onto dark neutral backdrop so text/cards remain crisp.
    let upload_buf: Vec<u8>;
    let payload: &[u8] = if win.depth == 32 {
        bgra
    } else {
        upload_buf = bgra
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|px| {
                let a = u16::from(px[3]);
                let inv = 255 - a;
                let bg = [30u16, 26, 40];
                [
                    (u16::from(px[0]) + (bg[0] * inv + 127) / 255).min(255) as u8,
                    (u16::from(px[1]) + (bg[1] * inv + 127) / 255).min(255) as u8,
                    (u16::from(px[2]) + (bg[2] * inv + 127) / 255).min(255) as u8,
                    255,
                ]
            })
            .collect();
        &upload_buf
    };

    // Send in row strips so we never exceed X11 max_request_length
    let row_bytes = usize::from(w) * 4;
    let max_rows = (65536 / row_bytes.max(1)).max(1).min(usize::from(draw_h));
    let mut y = 0usize;
    while y < usize::from(draw_h) {
        let rows = (usize::from(draw_h) - y).min(max_rows);
        let start = y * row_bytes;
        let end = (start + rows * row_bytes).min(payload.len());
        if start >= end {
            break;
        }
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            win.win,
            win.gc,
            w,
            rows as u16,
            0,
            y as i16,
            0,
            win.depth,
            &payload[start..end],
        )
        .map_err(|e| format!("x11 put_image: {e}"))?;
        y += rows;
    }
    Ok(())
}

fn handle_x11_event(
    ev: &Event,
    island: &X11Window,
    dock: Option<&X11Window>,
    scale: f32,
    keymap: &(u8, u8, Vec<u32>),
    host: &mut dyn PlatformHost,
) {
    let role_for = |w: Window| -> Option<WindowRole> {
        if w == island.win {
            Some(WindowRole::Island)
        } else if dock.is_some_and(|d| d.win == w) {
            Some(WindowRole::Dock)
        } else {
            None
        }
    };

    match ev {
        Event::EnterNotify(e) => {
            if let Some(role) = role_for(e.event) {
                host.handle_input(PlatformInput::PointerEnter {
                    role,
                    x: f32::from(e.event_x) / scale,
                    y: f32::from(e.event_y) / scale,
                });
            }
        }
        Event::LeaveNotify(e) => {
            if let Some(role) = role_for(e.event) {
                host.handle_input(PlatformInput::PointerLeave { role });
            }
        }
        Event::MotionNotify(e) => {
            if let Some(role) = role_for(e.event) {
                host.handle_input(PlatformInput::PointerMove {
                    role,
                    x: f32::from(e.event_x) / scale,
                    y: f32::from(e.event_y) / scale,
                });
            }
        }
        Event::ButtonPress(e) => {
            if let Some(role) = role_for(e.event) {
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
            if let Some(role) = role_for(e.event)
                && e.detail != 4
                && e.detail != 5
            {
                host.handle_input(PlatformInput::ButtonRelease {
                    role,
                    x: f32::from(e.event_x) / scale,
                    y: f32::from(e.event_y) / scale,
                    button: u32::from(e.detail),
                });
            }
        }
        Event::KeyPress(e) => {
            let shift = (u16::from(e.state) & 1) != 0;
            if let Some(input) = decode_x11_key(keymap, e.detail, shift) {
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

fn decode_x11_key(keymap: &(u8, u8, Vec<u32>), keycode: u8, shift: bool) -> Option<PlatformInput> {
    let (min, per, syms) = keymap;
    if *per == 0 || keycode < *min {
        return None;
    }
    let base = usize::from(keycode - *min) * usize::from(*per);
    let idx = if shift && *per > 1 { base + 1 } else { base };
    let sym = *syms.get(idx).or_else(|| syms.get(base))?;
    match sym {
        0xFF08 => Some(PlatformInput::Key(Key::Backspace)),
        0xFFFF => Some(PlatformInput::Key(Key::Delete)),
        0xFF0D | 0xFF8D => Some(PlatformInput::Key(Key::Enter)),
        0xFF1B => Some(PlatformInput::Key(Key::Escape)),
        0xFF51 => Some(PlatformInput::Key(Key::Left)),
        0xFF52 => Some(PlatformInput::Key(Key::Up)),
        0xFF53 => Some(PlatformInput::Key(Key::Right)),
        0xFF54 => Some(PlatformInput::Key(Key::Down)),
        0xFF50 => Some(PlatformInput::Key(Key::Home)),
        0xFF57 => Some(PlatformInput::Key(Key::End)),
        0xFF09 => Some(PlatformInput::Key(Key::Tab)),
        0x0020..=0x007E => char::from_u32(sym).map(PlatformInput::Char),
        _ => None,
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

    let active_win = conn
        .get_property(false, root, atoms.active_window, AtomEnum::WINDOW, 0, 1)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().and_then(|mut it| it.next()));

    if let Some(aw) = active_win
        && aw != 0
        && aw != own_island
        && Some(aw) != own_dock
    {
        state.active_app = read_wm_class(conn, aw, atoms);
        let st = read_wm_state(conn, aw, atoms);
        state.has_fullscreen = st.contains(&atoms.wm_state_fullscreen);
        state.has_maximized =
            st.contains(&atoms.wm_state_max_vert) && st.contains(&atoms.wm_state_max_horz);
    }

    if let Ok(c) = conn.get_property(false, root, atoms.client_list, AtomEnum::WINDOW, 0, 128)
        && let Ok(reply) = c.reply()
        && let Some(iter) = reply.value32()
    {
        for w in iter {
            if w == own_island || Some(w) == own_dock {
                continue;
            }
            if let Some(cls) = read_wm_class(conn, w, atoms)
                && !state.running_classes.contains(&cls)
            {
                state.running_classes.push(cls);
            }
        }
    }

    state
}

fn read_wm_class(conn: &RustConnection, win: Window, atoms: &X11Atoms) -> Option<String> {
    let reply = conn
        .get_property(false, win, atoms.wm_class, AtomEnum::STRING, 0, 64)
        .ok()?
        .reply()
        .ok()?;
    let parts: Vec<&[u8]> = reply
        .value
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .collect();
    let last = parts.last()?;
    let s = String::from_utf8_lossy(last).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn read_wm_state(conn: &RustConnection, win: Window, atoms: &X11Atoms) -> Vec<u32> {
    conn.get_property(false, win, atoms.wm_state, AtomEnum::ATOM, 0, 32)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().map(|it| it.collect()))
        .unwrap_or_default()
}

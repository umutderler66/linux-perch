//! Native X11 backend using `x11rb` (XRandR, EWMH, ARGB visual, XShape click-through, override_redirect overlays).

use std::time::{Duration, Instant};

use x11rb::CURRENT_TIME;
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::randr;
use x11rb::protocol::render::{self, PictType};
use x11rb::protocol::shape::{self, SK, SO};
use x11rb::protocol::xproto::{
    self, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ClipOrdering, ColormapAlloc,
    ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, ImageFormat,
    InputFocus, PropMode, Rectangle, StackMode, VisualClass, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::config::DockEdge;
use crate::geometry::{RectF, RectI};
use crate::panels::Key;
use crate::platform::{
    DesktopWindowState, DockSurfaceSpec, MonitorInfo, PlatformHost, PlatformInput, WindowRole,
    shutdown_requested, sleep_frame_budget,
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
    active_window: u32,
    client_list: u32,
    supporting_wm_check: u32,
    resource_manager: u32,
    wm_class: u32,
    wm_window_type_desktop: u32,
    wm_window_type_notification: u32,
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
            active_window: get(b"_NET_ACTIVE_WINDOW")?,
            client_list: get(b"_NET_CLIENT_LIST")?,
            supporting_wm_check: get(b"_NET_SUPPORTING_WM_CHECK")?,
            resource_manager: AtomEnum::RESOURCE_MANAGER.into(),
            wm_class: AtomEnum::WM_CLASS.into(),
            wm_window_type_desktop: get(b"_NET_WM_WINDOW_TYPE_DESKTOP")?,
            wm_window_type_notification: get(b"_NET_WM_WINDOW_TYPE_NOTIFICATION")?,
        })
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
    last_input_rect: Option<RectF>,
    last_bounding_hash: Option<u64>,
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

    let (depth, visual_id, colormap) = choose_argb_or_root_visual(&conn, screen)?;

    let scale = monitor.scale;
    let island_w = ((f32::from(opts.island_size_px.0) * scale).round() as u16).max(520);
    let island_h = ((f32::from(opts.island_size_px.1) * scale).round() as u16).max(260);
    let island_x = (monitor.rect.left + (monitor.rect.width() - i32::from(island_w)) / 2) as i16;
    let island_y = monitor.rect.top as i16;

    // Always use override_redirect=true so EWMH WMs (GNOME Mutter, KWin, Openbox) never
    // displace, clip, or shove our overlays inside _NET_WORKAREA.
    let mut island_win = create_overlay_window(
        &conn, root, depth, visual_id, colormap, island_x, island_y, island_w, island_h, true,
        &atoms,
    )?;

    conn.map_window(island_win.win)
        .map_err(|e| format!("map island: {e}"))?;
    raise_window(&conn, island_win.win);
    island_win.mapped = true;

    let mut last_dock_spec = opts.dock.clone().or_else(|| host.dock_spec());
    let mut dock_win: Option<X11Window> = None;
    if let Some(spec) = &last_dock_spec {
        let mut w = create_dock_window(
            &conn, root, depth, visual_id, colormap, &monitor, spec, &atoms,
        )?;
        if host.dock_visible() {
            conn.map_window(w.win)
                .map_err(|e| format!("map dock: {e}"))?;
            raise_window(&conn, w.win);
            w.mapped = true;
        }
        dock_win = Some(w);
    }

    conn.flush().map_err(|e| format!("x11 flush: {e}"))?;
    log::info!(
        "X11 backend initialized: monitor {}x{}, scale={:.2}, depth={}, visual=0x{:x}, ewmh_wm={}, composited={}, dock={}",
        monitor.rect.width(),
        monitor.rect.height(),
        monitor.scale,
        depth,
        visual_id,
        has_ewmh_wm,
        composited,
        dock_win.is_some()
    );

    // Initial render
    let use_bounding_shape = !composited || depth != 32;
    let mut had_kb_focus = false;
    let mut prev_focus: Option<Window> = None;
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
    let _ = conn.flush();

    let start = Instant::now();
    let mut last_tick = start;
    let mut last_wm_poll = start - Duration::from_secs(5);
    let mut last_desktop_state = DesktopWindowState::default();
    let mut keymap = load_keymap(&conn);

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
        let mut motion_island: Option<(f32, f32)> = None;
        let mut motion_dock: Option<(f32, f32)> = None;

        while let Ok(Some(ev)) = conn.poll_for_event() {
            match &ev {
                Event::MappingNotify(_) => {
                    keymap = load_keymap(&conn);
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
                Event::Expose(exp) if exp.count == 0 => {
                    if exp.window == island_win.win {
                        force_redraw_island = true;
                    } else if dock_win.as_ref().is_some_and(|d| d.win == exp.window) {
                        force_redraw_dock = true;
                    }
                }
                Event::ButtonPress(b) if b.event == island_win.win && b.detail == 1 => {
                    clicked_island = true;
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

        if last_wm_poll.elapsed() >= Duration::from_millis(750) {
            last_wm_poll = Instant::now();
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

        if let Some(target_cls) = host.take_pending_activate() {
            activate_window_by_class(
                &conn,
                root,
                &atoms,
                &target_cls,
                island_win.win,
                dock_win.as_ref().map(|d| d.win),
            );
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
                        let _ = conn.unmap_window(old.win);
                        let _ = conn.destroy_window(old.win);
                    }
                }
                Some(spec) => {
                    if let Some(dw) = &mut dock_win {
                        let (dx, dy, dw_px, dh_px) =
                            compute_dock_geometry(&monitor, spec, monitor.scale);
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
                            force_redraw_dock = true;
                        }
                    } else if let Ok(mut w) = create_dock_window(
                        &conn, root, depth, visual_id, colormap, &monitor, spec, &atoms,
                    ) {
                        if host.dock_visible() {
                            let _ = conn.map_window(w.win);
                            raise_window(&conn, w.win);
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
                raise_window(&conn, dw.win);
                force_redraw_dock = true;
            } else {
                let _ = conn.unmap_window(dw.win);
            }
            dw.mapped = want_dock_vis;
        }

        if force_redraw_island || host.island_needs_redraw() {
            let want_kb = draw_island(
                &conn,
                &mut island_win,
                host,
                monitor.scale,
                use_bounding_shape,
            )?;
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
            if !host.is_island_hidden_fullscreen() {
                raise_window(&conn, island_win.win);
            }
        } else if clicked_island && had_kb_focus {
            let _ = conn.set_input_focus(InputFocus::POINTER_ROOT, island_win.win, CURRENT_TIME);
        }

        if let Some(dw) = &mut dock_win
            && dw.mapped
            && (force_redraw_dock || host.dock_needs_redraw())
        {
            draw_dock(&conn, dw, host, monitor.scale, use_bounding_shape)?;
        }

        let _ = monitor.name.len();
        let _ = conn.flush();
        sleep_frame_budget(frame_start.elapsed(), 60);
    }

    if let Some(prev) = prev_focus
        && prev != island_win.win
    {
        let _ = conn.set_input_focus(InputFocus::POINTER_ROOT, prev, CURRENT_TIME);
    }
    let _ = conn.unmap_window(island_win.win);
    let _ = conn.destroy_window(island_win.win);
    if let Some(dw) = dock_win {
        let _ = conn.unmap_window(dw.win);
        let _ = conn.destroy_window(dw.win);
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

#[allow(clippy::too_many_arguments)]
fn create_dock_window(
    conn: &RustConnection,
    root: Window,
    depth: u8,
    visual_id: u32,
    colormap: u32,
    monitor: &MonitorInfo,
    spec: &DockSurfaceSpec,
    atoms: &X11Atoms,
) -> Result<X11Window, String> {
    let (dx, dy, dw, dh) = compute_dock_geometry(monitor, spec, monitor.scale);
    create_overlay_window(
        conn, root, depth, visual_id, colormap, dx, dy, dw, dh, true, atoms,
    )
}

fn compute_dock_geometry(
    monitor: &MonitorInfo,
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
    let (dx, dy) = match spec.edge {
        DockEdge::Bottom => (
            monitor.rect.left + (monitor.rect.width() - i32::from(dw)) / 2,
            monitor.rect.bottom - i32::from(dh) - margin,
        ),
        DockEdge::Top => (
            monitor.rect.left + (monitor.rect.width() - i32::from(dw)) / 2,
            monitor.rect.top + margin,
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
    })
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

fn apply_bounding_shape(conn: &RustConnection, win: &mut X11Window, bgra: &[u8], w: u16, h: u16) {
    let draw_w = w.min(win.width);
    let draw_h = h.min(win.height);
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
    if use_bounding_shape {
        apply_bounding_shape(conn, win, &bgra, w as u16, h as u16);
    }
    apply_input_shape(conn, win, input_rect, scale);
    put_bgra_image(conn, win, w as u16, h as u16, &bgra)?;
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
    if use_bounding_shape {
        apply_bounding_shape(conn, win, &bgra, w as u16, h as u16);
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

fn activate_window_by_class(
    conn: &RustConnection,
    root: Window,
    atoms: &X11Atoms,
    target_class: &str,
    own_island: Window,
    own_dock: Option<Window>,
) {
    let target_low = target_class.to_ascii_lowercase();
    let Ok(c) = conn.get_property(false, root, atoms.client_list, AtomEnum::WINDOW, 0, 128) else {
        return;
    };
    let Ok(reply) = c.reply() else {
        return;
    };
    let Some(iter) = reply.value32() else {
        return;
    };
    for w in iter {
        if w == own_island || Some(w) == own_dock {
            continue;
        }
        if let Some(cls) = read_wm_class(conn, w, atoms)
            && cls.to_ascii_lowercase().contains(&target_low)
        {
            let ev =
                ClientMessageEvent::new(32, w, atoms.active_window, [1, CURRENT_TIME, 0, 0, 0]);
            let _ = conn.send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                ev,
            );
            raise_window(conn, w);
            let _ = conn.flush();
            break;
        }
    }
}

fn is_taskbar_window(conn: &RustConnection, win: Window, atoms: &X11Atoms) -> bool {
    let wtypes = read_atom_list(conn, win, atoms.wm_window_type);
    if wtypes.contains(&atoms.wm_window_type_desktop)
        || wtypes.contains(&atoms.wm_window_type_dock)
        || wtypes.contains(&atoms.wm_window_type_notification)
    {
        return false;
    }
    let st = read_atom_list(conn, win, atoms.wm_state);
    !st.contains(&atoms.wm_state_skip_taskbar)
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
        && is_taskbar_window(conn, aw, atoms)
    {
        state.active_app = read_wm_class(conn, aw, atoms);
        let st = read_atom_list(conn, aw, atoms.wm_state);
        state.has_fullscreen = st.contains(&atoms.wm_state_fullscreen);
        state.has_maximized =
            st.contains(&atoms.wm_state_max_vert) && st.contains(&atoms.wm_state_max_horz);
    }

    if let Ok(c) = conn.get_property(false, root, atoms.client_list, AtomEnum::WINDOW, 0, 128)
        && let Ok(reply) = c.reply()
        && let Some(iter) = reply.value32()
    {
        for w in iter {
            if w == own_island || Some(w) == own_dock || !is_taskbar_window(conn, w, atoms) {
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

fn read_atom_list(conn: &RustConnection, win: Window, prop: u32) -> Vec<u32> {
    conn.get_property(false, win, prop, AtomEnum::ATOM, 0, 32)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|r| r.value32().map(|it| it.collect()))
        .unwrap_or_default()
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
}

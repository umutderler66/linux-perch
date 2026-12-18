//! Native Wayland backend using `smithay-client-toolkit` (wlr-layer-shell + calloop).

use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::data_device_manager::DataDeviceManagerState;
use smithay_client_toolkit::data_device_manager::data_device::{DataDevice, DataDeviceHandler};
use smithay_client_toolkit::data_device_manager::data_offer::{DataOfferHandler, DragOffer};
use smithay_client_toolkit::data_device_manager::data_source::DataSourceHandler;
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle, PostAction, ping};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::wl_data_device::WlDataDevice;
use smithay_client_toolkit::reexports::client::protocol::wl_data_device_manager::DndAction;
use smithay_client_toolkit::reexports::client::protocol::wl_data_source::WlDataSource;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface,
};
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers};
use smithay_client_toolkit::seat::pointer::{
    BTN_LEFT, BTN_MIDDLE, BTN_RIGHT, PointerEvent, PointerEventKind, PointerHandler,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_data_device, delegate_keyboard, delegate_layer, delegate_output,
    delegate_pointer, delegate_registry, delegate_seat, delegate_shm, registry_handlers,
};

use crate::config::DockEdge;
use crate::geometry::RectF;
use crate::panels::Key;
use crate::platform::desktop::parse_uri_list;
use crate::platform::{
    DockSurfaceSpec, PlatformHost, PlatformInput, WindowRole, shutdown_requested,
};

pub struct WaylandRunOptions {
    pub island_size_dip: (u32, u32),
    pub island_reserve_dip: i32,
    pub dock: Option<DockSurfaceSpec>,
    pub smoke_exit_ms: Option<u64>,
}

pub type WakeCallback = Arc<dyn Fn() + Send + Sync>;

pub fn make_waker() -> Result<(WakeCallback, ping::PingSource), String> {
    let (pinger, source) = ping::make_ping().map_err(|e| format!("calloop ping: {e}"))?;
    let wake = Arc::new(move || {
        pinger.ping();
    });
    Ok((wake, source))
}

fn create_dock_slot(
    compositor: &CompositorState,
    layer_shell: &LayerShell,
    shm: &Shm,
    qh: &QueueHandle<WaylandState>,
    spec: &DockSurfaceSpec,
) -> SurfaceSlot {
    let surf = compositor.create_surface(qh);
    let layer =
        layer_shell.create_layer_surface(qh, surf, Layer::Top, Some("linux-perch-dock"), None);
    configure_dock_layer(&layer, spec);
    layer.commit();
    SurfaceSlot {
        layer,
        pool: SlotPool::new(1024 * 512 * 4, shm).expect("dock shm pool"),
        width_dip: (spec.width_dip.ceil() as u32).max(60),
        height_dip: (spec.height_dip.ceil() as u32).max(40),
        scale: 1,
        configured: false,
        last_input_rect: None,
    }
}

fn configure_dock_layer(layer: &LayerSurface, spec: &DockSurfaceSpec) {
    let anchor = match spec.edge {
        DockEdge::Bottom => Anchor::BOTTOM,
        DockEdge::Top => Anchor::TOP,
        DockEdge::Left => Anchor::LEFT,
        DockEdge::Right => Anchor::RIGHT,
    };
    layer.set_anchor(anchor);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer.set_size(
        (spec.width_dip.ceil() as u32).max(60),
        (spec.height_dip.ceil() as u32).max(40),
    );
    if spec.floating {
        match spec.edge {
            DockEdge::Bottom => layer.set_margin(0, 0, 10, 0),
            DockEdge::Top => layer.set_margin(10, 0, 0, 0),
            DockEdge::Left => layer.set_margin(0, 0, 0, 10),
            DockEdge::Right => layer.set_margin(0, 10, 0, 0),
        }
    } else {
        layer.set_margin(0, 0, 0, 0);
    }
    if spec.reserve_space {
        let zone = match spec.edge {
            DockEdge::Bottom | DockEdge::Top => spec.height_dip.ceil() as i32,
            DockEdge::Left | DockEdge::Right => spec.width_dip.ceil() as i32,
        };
        layer.set_exclusive_zone(zone);
    } else {
        layer.set_exclusive_zone(0);
    }
}

pub fn run(
    host: Box<dyn PlatformHost>,
    opts: WaylandRunOptions,
    wake_source: Option<ping::PingSource>,
) -> Result<(), (String, Box<dyn PlatformHost>)> {
    let conn = match Connection::connect_to_env() {
        Ok(c) => c,
        Err(e) => return Err((format!("wayland connect: {e}"), host)),
    };
    let (globals, event_queue) = match registry_queue_init(&conn) {
        Ok(pair) => pair,
        Err(e) => return Err((format!("wayland registry: {e}"), host)),
    };
    let qh = event_queue.handle();

    let compositor = match CompositorState::bind(&globals, &qh) {
        Ok(c) => c,
        Err(e) => return Err((format!("wl_compositor: {e}"), host)),
    };
    let layer_shell = match LayerShell::bind(&globals, &qh) {
        Ok(l) => l,
        Err(e) => {
            return Err((
                format!("zwlr_layer_shell_v1 unavailable on this compositor: {e}"),
                host,
            ));
        }
    };
    let shm = match Shm::bind(&globals, &qh) {
        Ok(s) => s,
        Err(e) => return Err((format!("wl_shm: {e}"), host)),
    };
    let data_device_manager = DataDeviceManagerState::bind(&globals, &qh).ok();

    let mut event_loop: EventLoop<WaylandState> = match EventLoop::try_new() {
        Ok(el) => el,
        Err(e) => return Err((format!("calloop init: {e}"), host)),
    };
    let loop_handle = event_loop.handle();
    if let Err(e) = WaylandSource::new(conn.clone(), event_queue).insert(loop_handle.clone()) {
        return Err((format!("wayland source: {e}"), host));
    }

    if let Some(src) = wake_source {
        let _ = loop_handle.insert_source(src, |_, _, _| {});
    }

    let timer = Timer::from_duration(Duration::from_millis(16));
    let _ = loop_handle.insert_source(timer, |_, _, state| {
        state.on_tick();
        TimeoutAction::ToDuration(Duration::from_millis(16))
    });

    if let Some(ms) = opts.smoke_exit_ms {
        let exit_timer = Timer::from_duration(Duration::from_millis(ms));
        let _ = loop_handle.insert_source(exit_timer, |_, _, state| {
            state.exit = true;
            TimeoutAction::Drop
        });
    }

    let island_surf = compositor.create_surface(&qh);
    let island_layer = layer_shell.create_layer_surface(
        &qh,
        island_surf,
        Layer::Overlay,
        Some("linux-perch-island"),
        None,
    );
    island_layer.set_anchor(Anchor::TOP);
    island_layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    island_layer.set_size(
        opts.island_size_dip.0.max(520),
        opts.island_size_dip.1.max(260),
    );
    island_layer.set_exclusive_zone(opts.island_reserve_dip);
    island_layer.commit();

    let init_dock_spec = opts.dock.clone().or_else(|| host.dock_spec());
    let dock_layer = init_dock_spec
        .as_ref()
        .map(|spec| create_dock_slot(&compositor, &layer_shell, &shm, &qh, spec));

    let island_slot = SurfaceSlot {
        layer: island_layer,
        pool: SlotPool::new(1024 * 640 * 4, &shm).expect("island shm pool"),
        width_dip: opts.island_size_dip.0.max(520),
        height_dip: opts.island_size_dip.1.max(260),
        scale: 1,
        configured: false,
        last_input_rect: None,
    };

    let mut state = WaylandState {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        shm,
        qh,
        data_device_manager,
        loop_handle,
        island: island_slot,
        dock: dock_layer,
        last_dock_spec: init_dock_spec,
        seats: Vec::new(),
        dnd_offers: Vec::new(),
        host,
        last_tick: Instant::now(),
        last_kb_focus: false,
        ctrl_held: false,
        exit: false,
    };

    loop {
        if state.exit || shutdown_requested() || state.host.should_quit() {
            break;
        }
        if let Err(e) = event_loop.dispatch(Some(Duration::from_millis(32)), &mut state) {
            state.host.on_shutdown();
            return Err((format!("wayland dispatch: {e}"), state.host));
        }
        let _ = conn.flush();
    }

    state.host.on_shutdown();
    Ok(())
}

struct SurfaceSlot {
    layer: LayerSurface,
    pool: SlotPool,
    width_dip: u32,
    height_dip: u32,
    scale: i32,
    configured: bool,
    last_input_rect: Option<RectF>,
}

struct SeatBundle {
    seat: wl_seat::WlSeat,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    data_device: Option<DataDevice>,
}

struct WaylandState {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    qh: QueueHandle<WaylandState>,
    data_device_manager: Option<DataDeviceManagerState>,
    loop_handle: LoopHandle<'static, WaylandState>,
    island: SurfaceSlot,
    dock: Option<SurfaceSlot>,
    last_dock_spec: Option<DockSurfaceSpec>,
    seats: Vec<SeatBundle>,
    dnd_offers: Vec<(DragOffer, Vec<u8>)>,
    host: Box<dyn PlatformHost>,
    last_tick: Instant,
    last_kb_focus: bool,
    ctrl_held: bool,
    exit: bool,
}

impl WaylandState {
    fn on_tick(&mut self) {
        if shutdown_requested() || self.host.should_quit() {
            self.exit = true;
            return;
        }
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32().clamp(0.001, 0.1);
        self.last_tick = now;

        let _ = self.host.tick(dt);
        let _ = self.host.take_pending_window_action();

        // Sync dynamic dock creation / removal / resize from Settings
        let cur_spec = self.host.dock_spec();
        if cur_spec != self.last_dock_spec {
            self.last_dock_spec = cur_spec.clone();
            match &cur_spec {
                None => {
                    self.dock = None;
                }
                Some(spec) => {
                    if let Some(dock) = &mut self.dock {
                        configure_dock_layer(&dock.layer, spec);
                        dock.width_dip = (spec.width_dip.ceil() as u32).max(60);
                        dock.height_dip = (spec.height_dip.ceil() as u32).max(40);
                        dock.last_input_rect = None;
                        dock.layer.commit();
                    } else {
                        self.dock = Some(create_dock_slot(
                            &self.compositor,
                            &self.layer_shell,
                            &self.shm,
                            &self.qh,
                            spec,
                        ));
                    }
                }
            }
        }

        if self.island.configured && self.host.island_needs_redraw() {
            self.draw_island();
        }
        if let Some(dock) = &self.dock
            && dock.configured
            && self.host.dock_needs_redraw()
        {
            self.draw_dock();
        }
        if self.host.should_quit() {
            self.exit = true;
        }
    }

    fn draw_island(&mut self) {
        let scale = self.island.scale.max(1) as f32;
        let (w_px, h_px, input_rect, want_kb, bgra) = self.host.render_island(scale);
        if w_px == 0 || h_px == 0 {
            return;
        }

        if want_kb != self.last_kb_focus {
            self.last_kb_focus = want_kb;
            self.island.layer.set_keyboard_interactivity(if want_kb {
                KeyboardInteractivity::OnDemand
            } else {
                KeyboardInteractivity::None
            });
        }

        if input_rect != self.island.last_input_rect {
            self.island.last_input_rect = input_rect;
            if let Ok(region) = Region::new(&self.compositor) {
                if let Some(r) = input_rect {
                    region.add(
                        r.x.floor() as i32,
                        r.y.floor() as i32,
                        (r.w.ceil() as i32).max(1),
                        (r.h.ceil() as i32).max(1),
                    );
                }
                self.island
                    .layer
                    .wl_surface()
                    .set_input_region(Some(region.wl_region()));
            }
        }

        let stride = (w_px * 4) as i32;
        if let Ok((buffer, canvas)) = self.island.pool.create_buffer(
            w_px as i32,
            h_px as i32,
            stride,
            wl_shm::Format::Argb8888,
        ) {
            let n = canvas.len().min(bgra.len());
            canvas[..n].copy_from_slice(&bgra[..n]);
            let surf = self.island.layer.wl_surface();
            surf.set_buffer_scale(self.island.scale.max(1));
            surf.damage_buffer(0, 0, w_px as i32, h_px as i32);
            let _ = buffer.attach_to(surf);
            self.island.layer.commit();
        }
    }

    fn draw_dock(&mut self) {
        let Some(dock) = &mut self.dock else {
            return;
        };
        let scale = dock.scale.max(1) as f32;
        let Some((w_px, h_px, input_rect, bgra)) = self.host.render_dock(scale) else {
            return;
        };
        if w_px == 0 || h_px == 0 {
            return;
        }
        if input_rect != dock.last_input_rect {
            dock.last_input_rect = input_rect;
            if let Ok(region) = Region::new(&self.compositor) {
                if let Some(r) = input_rect {
                    region.add(
                        r.x.floor() as i32,
                        r.y.floor() as i32,
                        (r.w.ceil() as i32).max(1),
                        (r.h.ceil() as i32).max(1),
                    );
                }
                dock.layer
                    .wl_surface()
                    .set_input_region(Some(region.wl_region()));
            }
        }
        let stride = (w_px * 4) as i32;
        if let Ok((buffer, canvas)) =
            dock.pool
                .create_buffer(w_px as i32, h_px as i32, stride, wl_shm::Format::Argb8888)
        {
            let n = canvas.len().min(bgra.len());
            canvas[..n].copy_from_slice(&bgra[..n]);
            let surf = dock.layer.wl_surface();
            surf.set_buffer_scale(dock.scale.max(1));
            surf.damage_buffer(0, 0, w_px as i32, h_px as i32);
            let _ = buffer.attach_to(surf);
            dock.layer.commit();
        }
    }

    fn role_for_surface(&self, surface: &wl_surface::WlSurface) -> Option<WindowRole> {
        if self.island.layer.wl_surface() == surface {
            return Some(WindowRole::Island);
        }
        if let Some(dock) = &self.dock
            && dock.layer.wl_surface() == surface
        {
            return Some(WindowRole::Dock);
        }
        None
    }
}

impl CompositorHandler for WaylandState {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        if self.island.layer.wl_surface() == surface {
            self.island.scale = new_factor.max(1);
            self.draw_island();
        } else if let Some(dock) = &mut self.dock
            && dock.layer.wl_surface() == surface
        {
            dock.scale = new_factor.max(1);
            self.draw_dock();
        }
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
        if self.island.layer.wl_surface() == surface {
            if self.host.island_needs_redraw() {
                self.draw_island();
            }
        } else if let Some(dock) = &self.dock
            && dock.layer.wl_surface() == surface
            && self.host.dock_needs_redraw()
        {
            self.draw_dock();
        }
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for WaylandState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for WaylandState {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if &self.island.layer == layer {
            self.exit = true;
        }
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        if &self.island.layer == layer {
            if configure.new_size.0 > 0 {
                self.island.width_dip = configure.new_size.0;
            }
            if configure.new_size.1 > 0 {
                self.island.height_dip = configure.new_size.1;
            }
            self.island.configured = true;
            self.draw_island();
        } else if let Some(dock) = &mut self.dock
            && &dock.layer == layer
        {
            if configure.new_size.0 > 0 {
                dock.width_dip = configure.new_size.0;
            }
            if configure.new_size.1 > 0 {
                dock.height_dip = configure.new_size.1;
            }
            dock.configured = true;
            self.draw_dock();
        }
    }
}

impl SeatHandler for WaylandState {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        let data_device = self
            .data_device_manager
            .as_ref()
            .map(|ddm| ddm.get_data_device(qh, &seat));
        self.seats.push(SeatBundle {
            seat,
            pointer: None,
            keyboard: None,
            data_device,
        });
    }

    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        let Some(bundle) = self.seats.iter_mut().find(|s| s.seat == seat) else {
            return;
        };
        if capability == Capability::Keyboard && bundle.keyboard.is_none() {
            bundle.keyboard = self.seat_state.get_keyboard(qh, &seat, None).ok();
        }
        if capability == Capability::Pointer && bundle.pointer.is_none() {
            bundle.pointer = self.seat_state.get_pointer(qh, &seat).ok();
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if let Some(bundle) = self.seats.iter_mut().find(|s| s.seat == seat) {
            if capability == Capability::Keyboard
                && let Some(kb) = bundle.keyboard.take()
            {
                kb.release();
            }
            if capability == Capability::Pointer
                && let Some(ptr) = bundle.pointer.take()
            {
                ptr.release();
            }
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.seats.retain(|s| s.seat != seat);
    }
}

impl KeyboardHandler for WaylandState {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        if self.ctrl_held {
            match event.keysym {
                Keysym::v | Keysym::V => {
                    self.host.handle_input(PlatformInput::Key(Key::Paste));
                    return;
                }
                Keysym::c | Keysym::C => {
                    self.host.handle_input(PlatformInput::Key(Key::Copy));
                    return;
                }
                Keysym::a | Keysym::A => {
                    self.host.handle_input(PlatformInput::Key(Key::SelectAll));
                    return;
                }
                _ => {}
            }
        }
        let mapped = match event.keysym {
            Keysym::BackSpace => Some(Key::Backspace),
            Keysym::Delete => Some(Key::Delete),
            Keysym::Return | Keysym::KP_Enter => Some(Key::Enter),
            Keysym::Escape => Some(Key::Escape),
            Keysym::Left => Some(Key::Left),
            Keysym::Right => Some(Key::Right),
            Keysym::Up => Some(Key::Up),
            Keysym::Down => Some(Key::Down),
            Keysym::Home => Some(Key::Home),
            Keysym::End => Some(Key::End),
            Keysym::Tab => Some(Key::Tab),
            _ => None,
        };
        if let Some(k) = mapped {
            self.host.handle_input(PlatformInput::Key(k));
        } else if let Some(txt) = event.utf8 {
            for ch in txt.chars() {
                self.host.handle_input(PlatformInput::Char(ch));
            }
        }
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: u32,
    ) {
        self.ctrl_held = modifiers.ctrl;
    }
}

impl PointerHandler for WaylandState {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        use PointerEventKind::*;
        for ev in events {
            let Some(role) = self.role_for_surface(&ev.surface) else {
                continue;
            };
            let x = ev.position.0 as f32;
            let y = ev.position.1 as f32;
            match ev.kind {
                Enter { .. } => self
                    .host
                    .handle_input(PlatformInput::PointerEnter { role, x, y }),
                Leave { .. } => self.host.handle_input(PlatformInput::PointerLeave { role }),
                Motion { .. } => self
                    .host
                    .handle_input(PlatformInput::PointerMove { role, x, y }),
                Press { button, .. } => {
                    let b = match button {
                        BTN_LEFT => 1,
                        BTN_MIDDLE => 2,
                        BTN_RIGHT => 3,
                        other => other,
                    };
                    self.host.handle_input(PlatformInput::ButtonPress {
                        role,
                        x,
                        y,
                        button: b,
                    });
                }
                Release { button, .. } => {
                    let b = match button {
                        BTN_LEFT => 1,
                        BTN_MIDDLE => 2,
                        BTN_RIGHT => 3,
                        other => other,
                    };
                    self.host.handle_input(PlatformInput::ButtonRelease {
                        role,
                        x,
                        y,
                        button: b,
                    });
                }
                Axis { vertical, .. } => {
                    let dy = if vertical.discrete != 0 {
                        vertical.discrete as f32 * 24.0
                    } else {
                        vertical.absolute as f32
                    };
                    if dy.abs() > 0.01 {
                        self.host
                            .handle_input(PlatformInput::Scroll { role, delta_y: dy });
                    }
                }
            }
        }
    }
}

impl ShmHandler for WaylandState {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl DataDeviceHandler for WaylandState {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        wl_data_device: &WlDataDevice,
        _: f64,
        _: f64,
        _: &wl_surface::WlSurface,
    ) {
        let Some(seat) = self
            .seats
            .iter()
            .find(|s| s.data_device.as_ref().map(|d| d.inner()) == Some(wl_data_device))
        else {
            return;
        };
        let Some(dd) = &seat.data_device else {
            return;
        };
        if let Some(offer) = dd.data().drag_offer() {
            let has_uri = offer.with_mime_types(|mimes| mimes.iter().any(|m| m == "text/uri-list"));
            if has_uri {
                offer.accept_mime_type(0, Some("text/uri-list".to_string()));
                offer.set_actions(DndAction::Copy, DndAction::Copy);
            }
        }
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, _: f64, _: f64) {}

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        wl_data_device: &WlDataDevice,
    ) {
        let Some(seat) = self
            .seats
            .iter()
            .find(|s| s.data_device.as_ref().map(|d| d.inner()) == Some(wl_data_device))
        else {
            return;
        };
        let Some(dd) = &seat.data_device else {
            return;
        };
        let Some(offer) = dd.data().drag_offer() else {
            return;
        };
        let has_uri = offer.with_mime_types(|mimes| mimes.iter().any(|m| m == "text/uri-list"));
        if !has_uri {
            return;
        }
        let Ok(pipe) = offer.receive("text/uri-list".to_string()) else {
            return;
        };
        self.dnd_offers.push((offer.clone(), Vec::new()));
        let offer_key = offer.clone();
        let _ = self.loop_handle.insert_source(pipe, move |_, fd, state| {
            // SAFETY: calloop gives mutable access to the open read fd while active.
            let f: &mut File = unsafe { fd.get_mut() };
            let mut buf = [0u8; 4096];
            match f.read(&mut buf) {
                Ok(0) => {
                    if let Some(pos) = state.dnd_offers.iter().position(|(o, _)| o == &offer_key) {
                        let (o, bytes) = state.dnd_offers.remove(pos);
                        let raw = String::from_utf8_lossy(&bytes);
                        let paths: Vec<PathBuf> = parse_uri_list(&raw);
                        if !paths.is_empty() {
                            state.host.handle_input(PlatformInput::DropFiles(paths));
                        }
                        o.finish();
                        o.destroy();
                    }
                    PostAction::Remove
                }
                Ok(n) => {
                    if let Some((_, bytes)) =
                        state.dnd_offers.iter_mut().find(|(o, _)| o == &offer_key)
                    {
                        bytes.extend_from_slice(&buf[..n]);
                    }
                    PostAction::Continue
                }
                Err(_) => PostAction::Remove,
            }
        });
    }
}

impl DataOfferHandler for WaylandState {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        offer: &mut DragOffer,
        _: DndAction,
    ) {
        offer.set_actions(DndAction::Copy, DndAction::Copy);
    }

    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }
}

impl DataSourceHandler for WaylandState {
    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: Option<String>,
    ) {
    }
    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: String,
        _: smithay_client_toolkit::data_device_manager::WritePipe,
    ) {
    }
    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        source.destroy();
    }
    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}

delegate_compositor!(WaylandState);
delegate_output!(WaylandState);
delegate_shm!(WaylandState);
delegate_seat!(WaylandState);
delegate_keyboard!(WaylandState);
delegate_pointer!(WaylandState);
delegate_layer!(WaylandState);
delegate_data_device!(WaylandState);
delegate_registry!(WaylandState);

impl ProvidesRegistryState for WaylandState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

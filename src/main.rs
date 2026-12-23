//! CLI entrypoint for linux-perch.

use std::path::PathBuf;

use clap::{Parser, ValueEnum};
use linux_perch::app::App;
use linux_perch::config::{self, BackendChoice};
use linux_perch::events::EventSender;
use linux_perch::platform::{self, DockSurfaceSpec, desktop, sysbar, sysnotif, wayland, x11};
use linux_perch::shots;

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum, Debug)]
enum BackendArg {
    Auto,
    Wayland,
    X11,
    Headless,
}

#[derive(Parser, Debug)]
#[command(
    name = "linux-perch",
    version,
    author,
    about = "Lightweight pure-Rust Dynamic Island and Glass Dock for Linux (Wayland & X11)"
)]
struct Cli {
    /// Display backend to use
    #[arg(long, value_enum)]
    backend: Option<BackendArg>,

    /// Enable Glass Dock regardless of config
    #[arg(long)]
    dock: bool,

    /// Disable Glass Dock regardless of config
    #[arg(long)]
    no_dock: bool,

    /// Keep the desktop's native dock/panel visible when Glass Dock is enabled
    #[arg(long)]
    keep_system_bar: bool,

    /// Force-hide the desktop's native dock/panel while Glass Dock is active
    #[arg(long)]
    hide_system_bar: bool,

    /// Restore any previously hidden native dock/panel and exit
    #[arg(long)]
    restore_system_bar: bool,

    /// Keep native desktop notification popups visible even while Island notifications are active
    #[arg(long)]
    keep_system_notifications: bool,

    /// Restore any previously suppressed native notification popups and exit
    #[arg(long)]
    restore_system_notifications: bool,

    /// Start expanded on the Settings tab
    #[arg(long)]
    settings: bool,

    /// Render showcase PNG gallery into the target directory and exit
    #[arg(long, value_name = "DIR")]
    screenshots: Option<PathBuf>,

    /// Print default TOML configuration and exit
    #[arg(long)]
    print_default_config: bool,

    /// Install XDG autostart desktop entry and exit
    #[arg(long)]
    install_autostart: bool,

    /// Remove XDG autostart desktop entry and exit
    #[arg(long)]
    uninstall_autostart: bool,

    /// Check Linux environment utilities, D-Bus, and display protocol availability
    #[arg(long)]
    check_env: bool,

    /// Exit cleanly after N milliseconds (useful for Xvfb / CI smoke testing)
    #[arg(long, value_name = "MS")]
    smoke_exit_ms: Option<u64>,
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let cli = Cli::parse();

    if cli.print_default_config {
        print!("{}", config::default_toml_string());
        return;
    }

    if cli.check_env {
        println!("{}", platform::check_env_report());
        return;
    }

    if cli.restore_system_bar {
        match sysbar::restore_system_bar() {
            Ok(true) => println!("Restored native desktop dock/bar."),
            Ok(false) => println!("No hidden desktop bar state found."),
            Err(e) => {
                eprintln!("Failed to restore system bar: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if cli.restore_system_notifications {
        match sysnotif::restore_system_notifications() {
            Ok(true) => println!("Restored native desktop notification popups."),
            Ok(false) => println!("No suppressed notification popup state found."),
            Err(e) => {
                eprintln!("Failed to restore system notification popups: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if cli.install_autostart {
        match desktop::install_autostart_with_dock(cli.dock) {
            Ok(p) => println!("Installed autostart entry at {}", p.display()),
            Err(e) => {
                eprintln!("Failed to install autostart: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if cli.uninstall_autostart {
        match desktop::uninstall_autostart() {
            Ok(()) => println!("Removed autostart entry."),
            Err(e) => {
                eprintln!("Failed to remove autostart: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if let Some(dir) = cli.screenshots {
        match shots::render_gallery(&dir) {
            Ok(paths) => {
                println!(
                    "Rendered {} screenshots into {}:",
                    paths.len(),
                    dir.display()
                );
                for p in paths {
                    println!("  - {}", p.display());
                }
            }
            Err(e) => {
                eprintln!("Screenshot rendering failed: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    let mut cfg = config::load_or_create_config();
    if cli.dock {
        cfg.dock.enabled = true;
    } else if cli.no_dock {
        cfg.dock.enabled = false;
    }
    if cli.keep_system_bar {
        cfg.dock.hide_system_bar = false;
    } else if cli.hide_system_bar {
        cfg.dock.hide_system_bar = true;
    }
    if cli.keep_system_notifications {
        cfg.notifications.suppress_system_popups = false;
    }

    let backend = match cli.backend {
        Some(BackendArg::Auto) => BackendChoice::Auto,
        Some(BackendArg::Wayland) => BackendChoice::Wayland,
        Some(BackendArg::X11) => BackendChoice::X11,
        Some(BackendArg::Headless) => BackendChoice::Headless,
        None => cfg.general.backend,
    };

    if backend == BackendChoice::Headless {
        let (tx, rx) = EventSender::channel();
        let mut app = App::new(cfg, tx, rx, cli.settings);
        let (w, h, _, _, _) = app.draw_island_frame(1.0, None, None);
        log::info!("Headless frame rendered cleanly ({w}x{h})");
        return;
    }

    platform::install_signal_handlers();

    // Sync native bar hiding and notification popup suppression (and recover any leftover state
    // from an earlier unclean exit). Skip touching real desktop settings during `--smoke-exit-ms`.
    struct ShutdownRestoreGuards {
        _bar: sysbar::SystemBarGuard,
        _notif: sysnotif::SystemNotifGuard,
    }
    impl Drop for ShutdownRestoreGuards {
        fn drop(&mut self) {
            let _ = sysbar::restore_system_bar();
            let _ = sysnotif::restore_system_notifications();
        }
    }
    let sys_guards = if cli.smoke_exit_ms.is_none() {
        let mut bar_guard = sysbar::SystemBarGuard::new();
        bar_guard.sync(cfg.dock.enabled && cfg.dock.hide_system_bar);
        let mut notif_guard = sysnotif::SystemNotifGuard::new();
        notif_guard.sync(cfg.should_suppress_system_notifications());
        Some(ShutdownRestoreGuards {
            _bar: bar_guard,
            _notif: notif_guard,
        })
    } else {
        None
    };

    let (mut tx, rx) = EventSender::channel();
    let mut wake_source = None;
    let try_wayland = matches!(backend, BackendChoice::Auto | BackendChoice::Wayland)
        && std::env::var_os("WAYLAND_DISPLAY").is_some();

    if try_wayland && let Ok((waker, src)) = wayland::make_waker() {
        tx = tx.with_wake(waker);
        wake_source = Some(src);
    }

    let app = Box::new(App::new(cfg.clone(), tx, rx, cli.settings));
    app.spawn_background_workers();

    let (iw_dip, ih_dip) = app.surface_dims_dip();
    let dock_spec = if app.cfg.dock.enabled {
        let exclusive_zone_dip = match app.cfg.dock.edge {
            config::DockEdge::Bottom | config::DockEdge::Top => {
                app.dock.base_surface_height_dip(&app.cfg.dock)
            }
            config::DockEdge::Left | config::DockEdge::Right => {
                app.dock.base_surface_width_dip(&app.cfg.dock)
            }
        };
        Some(DockSurfaceSpec {
            edge: app.cfg.dock.edge,
            width_dip: app.dock.surface_width_dip(&app.cfg.dock),
            height_dip: app.dock.surface_height_dip(&app.cfg.dock),
            exclusive_zone_dip,
            floating: app.cfg.dock.floating,
            reserve_space: app.cfg.dock.hide == config::DockHide::Never,
            auto_hide: matches!(
                app.cfg.dock.hide,
                config::DockHide::Auto | config::DockHide::OnMaximize
            ),
        })
    } else {
        None
    };

    let mut host: Box<dyn linux_perch::platform::PlatformHost> = app;

    if try_wayland {
        let wl_opts = wayland::WaylandRunOptions {
            island_size_dip: (iw_dip.ceil() as u32, ih_dip.ceil() as u32),
            island_reserve_dip: if cfg.island.reserve {
                (cfg.island.collapsed_h + 4.0).ceil() as i32
            } else {
                0
            },
            dock: dock_spec.clone(),
            smoke_exit_ms: cli.smoke_exit_ms,
        };
        match wayland::run(host, wl_opts, wake_source) {
            Ok(()) => {
                drop(sys_guards);
                return;
            }
            Err((err, returned_host)) => {
                if backend == BackendChoice::Wayland {
                    eprintln!("Wayland backend failed: {err}");
                    drop(sys_guards);
                    std::process::exit(1);
                }
                log::warn!("Wayland unavailable ({err}); falling back to X11");
                host = returned_host;
            }
        }
    }

    let x11_opts = x11::X11RunOptions {
        island_size_px: (iw_dip.ceil() as u16, ih_dip.ceil() as u16),
        island_reserve_px: if cfg.island.reserve {
            (cfg.island.collapsed_h + 4.0).ceil() as u32
        } else {
            0
        },
        dock: dock_spec,
        smoke_exit_ms: cli.smoke_exit_ms,
    };

    let res = x11::run(host.as_mut(), x11_opts);
    host.on_shutdown();
    drop(sys_guards);
    if let Err(e) = res {
        eprintln!("Failed to start display backend: {e}");
        std::process::exit(1);
    }
}

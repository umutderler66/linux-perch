//! Cross-thread application events and waker channel.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

/// Background subsystem events delivered to the UI loop.
#[derive(Clone, Debug)]
pub enum AppEvent {
    ConfigReloaded,
    MprisUpdated,
    LyricsFetched {
        track_key: String,
        lines: Vec<(u64, String)>,
    },
    WeatherLoaded {
        city: String,
        temp_c: f32,
        wind_kmh: f32,
        code: u32,
        hi_c: f32,
        lo_c: f32,
    },
    WeatherFailed(String),
    CalendarSynced,
    WallpapersFetched {
        section: String,
        paths: Vec<(String, PathBuf)>,
    },
    ClipboardUpdated(String),
    NotificationAdded {
        app: String,
        title: String,
        body: String,
    },
    ControlsRefreshed,
    TaskMgrTick,
    ScreenTimeTick {
        active_app: String,
    },
    ReminderFired {
        title: String,
    },
    FileDropped(Vec<PathBuf>),
    Redraw,
    Quit,
}

#[derive(Clone)]
pub struct EventSender {
    tx: Sender<AppEvent>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl EventSender {
    pub fn channel() -> (Self, Receiver<AppEvent>) {
        let (tx, rx) = mpsc::channel();
        (Self { tx, wake: None }, rx)
    }

    pub fn with_wake(&self, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self {
            tx: self.tx.clone(),
            wake: Some(wake),
        }
    }

    pub fn send(&self, event: AppEvent) {
        let _ = self.tx.send(event);
        if let Some(w) = &self.wake {
            w();
        }
    }
}

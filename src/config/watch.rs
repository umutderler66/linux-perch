//! Live configuration hot-reloader using `notify`.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use notify::{EventKind, RecursiveMode, Watcher};

use crate::events::{AppEvent, EventSender};

pub struct ConfigWatcher {
    _watcher: notify::RecommendedWatcher,
}

impl ConfigWatcher {
    pub fn start(path: PathBuf, tx: EventSender) -> Option<Self> {
        let parent = path.parent()?.to_path_buf();
        let file_name = path.file_name()?.to_os_string();
        let (raw_tx, raw_rx) = mpsc::channel();

        let mut watcher = notify::recommended_watcher(move |res| {
            if let Ok(ev) = res {
                let _ = raw_tx.send(ev);
            }
        })
        .ok()?;

        if watcher.watch(&parent, RecursiveMode::NonRecursive).is_err() {
            return None;
        }

        std::thread::Builder::new()
            .name("config-watch".to_string())
            .spawn(move || {
                let mut last_reload = Instant::now() - Duration::from_secs(10);
                while let Ok(ev) = raw_rx.recv() {
                    let touches_target = ev
                        .paths
                        .iter()
                        .any(|p| p.file_name() == Some(file_name.as_os_str()));
                    let relevant_kind =
                        matches!(ev.kind, EventKind::Modify(_) | EventKind::Create(_));
                    if touches_target
                        && relevant_kind
                        && last_reload.elapsed() > Duration::from_millis(250)
                    {
                        last_reload = Instant::now();
                        std::thread::sleep(Duration::from_millis(60));
                        tx.send(AppEvent::ConfigReloaded);
                    }
                }
            })
            .ok()?;

        Some(Self { _watcher: watcher })
    }
}

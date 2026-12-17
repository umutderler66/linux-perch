//! D-Bus integrations for MPRIS2 media control, notifications monitor, GNOME screenshot, and UPower/sysfs battery status.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::zvariant::{OwnedValue, Value};

use crate::events::{AppEvent, EventSender};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MprisState {
    pub bus_name: Option<String>,
    pub player_name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: String,
    pub playing: bool,
    pub length_us: i64,
    pub position_us: i64,
    pub volume: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatteryInfo {
    pub percent: u8,
    pub charging: bool,
}

pub fn list_mpris_players() -> Vec<String> {
    let Ok(conn) = Connection::session() else {
        return Vec::new();
    };
    list_mpris_players_on(&conn).unwrap_or_default()
}

fn list_mpris_players_on(conn: &Connection) -> Result<Vec<String>, zbus::Error> {
    let proxy = Proxy::new(
        conn,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )?;
    let names: Vec<String> = proxy.call("ListNames", &())?;
    Ok(names
        .into_iter()
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
        .collect())
}

pub fn read_mpris_state() -> MprisState {
    let mut conn = None;
    read_mpris_state_with_conn(&mut conn)
}

/// Reuses a cached session D-Bus connection, scanning all MPRIS2 players and preferring active/playing ones.
pub fn read_mpris_state_with_conn(cached_conn: &mut Option<Connection>) -> MprisState {
    if cached_conn.is_none() {
        *cached_conn = Connection::session().ok();
    }
    let Some(conn) = cached_conn.as_ref() else {
        return MprisState::default();
    };

    let players = match list_mpris_players_on(conn) {
        Ok(list) => list,
        Err(_) => {
            *cached_conn = Connection::session().ok();
            let Some(fresh) = cached_conn.as_ref() else {
                return MprisState::default();
            };
            list_mpris_players_on(fresh).unwrap_or_default()
        }
    };

    let Some(conn) = cached_conn.as_ref() else {
        return MprisState::default();
    };
    if players.is_empty() {
        return MprisState::default();
    }

    let mut best: Option<(u8, MprisState)> = None;
    for bus_name in players {
        if let Some(st) = inspect_mpris_player(conn, bus_name) {
            let rank = if st.playing && !st.title.is_empty() {
                4
            } else if st.playing {
                3
            } else if !st.title.is_empty() {
                2
            } else {
                1
            };
            if best.as_ref().is_none_or(|(r, _)| rank > *r) {
                let done = rank == 4;
                best = Some((rank, st));
                if done {
                    break;
                }
            }
        }
    }

    best.map(|(_, st)| st).unwrap_or_default()
}

fn inspect_mpris_player(conn: &Connection, bus_name: String) -> Option<MprisState> {
    let player = Proxy::new(
        conn,
        bus_name.as_str(),
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
    )
    .ok()?;

    let status: String = player
        .get_property("PlaybackStatus")
        .unwrap_or_else(|_| "Stopped".to_string());
    let playing = status == "Playing";
    let position_us: i64 = player.get_property("Position").unwrap_or(0);
    let volume: f64 = player.get_property("Volume").unwrap_or(0.8);

    let mut title = String::new();
    let mut artist = String::new();
    let mut album = String::new();
    let mut art_url = String::new();
    let mut length_us = 0i64;

    if let Ok(meta) = player.get_property::<HashMap<String, OwnedValue>>("Metadata") {
        if let Some(v) = meta.get("xesam:title")
            && let Some(s) = extract_str(v)
        {
            title = s;
        }
        if let Some(v) = meta.get("xesam:album")
            && let Some(s) = extract_str(v)
        {
            album = s;
        }
        if let Some(v) = meta.get("mpris:artUrl")
            && let Some(s) = extract_str(v)
        {
            art_url = s;
        }
        if let Some(v) = meta.get("mpris:length") {
            length_us = extract_i64(v).unwrap_or(0);
        }
        if let Some(v) = meta.get("xesam:artist") {
            artist = extract_artists(v);
        }
    }

    drop(player);

    let player_name = bus_name
        .strip_prefix("org.mpris.MediaPlayer2.")
        .unwrap_or(&bus_name)
        .split('.')
        .next()
        .unwrap_or("Player")
        .to_string();

    Some(MprisState {
        bus_name: Some(bus_name),
        player_name,
        title,
        artist,
        album,
        art_url,
        playing,
        length_us,
        position_us,
        volume: volume.clamp(0.0, 1.0),
    })
}

pub fn mpris_call(bus_name: &str, method: &str) {
    let Ok(conn) = Connection::session() else {
        return;
    };
    let Ok(player) = Proxy::new(
        &conn,
        bus_name,
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
    ) else {
        return;
    };
    let _: Result<(), _> = player.call(method, &());
}

pub fn spawn_mpris_call(bus_name: String, method: &'static str) {
    std::thread::Builder::new()
        .name("mpris-cmd".into())
        .spawn(move || mpris_call(&bus_name, method))
        .ok();
}

pub fn mpris_set_volume(bus_name: &str, vol: f64) {
    let Ok(conn) = Connection::session() else {
        return;
    };
    let Ok(player) = Proxy::new(
        &conn,
        bus_name,
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
    ) else {
        return;
    };
    let _ = player.set_property("Volume", vol.clamp(0.0, 1.0));
}

pub fn spawn_mpris_set_volume(bus_name: String, vol: f64) {
    std::thread::Builder::new()
        .name("mpris-vol".into())
        .spawn(move || mpris_set_volume(&bus_name, vol))
        .ok();
}

pub fn mpris_set_position(bus_name: &str, position_us: i64) {
    let Ok(conn) = Connection::session() else {
        return;
    };
    let Ok(player) = Proxy::new(
        &conn,
        bus_name,
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
    ) else {
        return;
    };
    if let Ok(meta) = player.get_property::<HashMap<String, OwnedValue>>("Metadata")
        && let Some(id_val) = meta.get("mpris:trackid")
        && let Some(track_id) = extract_str(id_val)
        && let Ok(obj_path) = zbus::zvariant::ObjectPath::try_from(track_id)
    {
        let _: Result<(), _> = player.call("SetPosition", &(obj_path, position_us.max(0)));
    }
}

pub fn spawn_mpris_set_position(bus_name: String, position_us: i64) {
    std::thread::Builder::new()
        .name("mpris-seek".into())
        .spawn(move || mpris_set_position(&bus_name, position_us))
        .ok();
}

/// Passive D-Bus monitor capturing desktop `org.freedesktop.Notifications.Notify` calls without claiming the bus name.
pub fn spawn_notification_monitor(tx: EventSender) {
    std::thread::Builder::new()
        .name("notif-mon".into())
        .spawn(move || {
            let Ok(conn) = Connection::session() else {
                return;
            };
            let Ok(mon) = Proxy::new(
                &conn,
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus.Monitoring",
            ) else {
                return;
            };
            let rules =
                ["type='method_call',interface='org.freedesktop.Notifications',member='Notify'"];
            if mon
                .call::<_, _, ()>("BecomeMonitor", &(&rules[..], 0u32))
                .is_err()
            {
                return;
            }
            drop(mon);

            let iter = MessageIterator::from(&conn);
            for msg_res in iter {
                let Ok(msg) = msg_res else {
                    break;
                };
                let hdr = msg.header();
                let is_notify = hdr
                    .interface()
                    .is_some_and(|i| i.as_str() == "org.freedesktop.Notifications")
                    && hdr.member().is_some_and(|m| m.as_str() == "Notify");
                if !is_notify {
                    continue;
                }
                type NotifyArgs = (
                    String,
                    u32,
                    String,
                    String,
                    String,
                    Vec<String>,
                    HashMap<String, OwnedValue>,
                    i32,
                );
                if let Ok((app_name, _replaces, _icon, summary, body, _actions, _hints, _timeout)) =
                    msg.body().deserialize::<NotifyArgs>()
                    && (!summary.is_empty() || !body.is_empty())
                {
                    tx.send(AppEvent::NotificationAdded {
                        app: if app_name.is_empty() {
                            "System".to_string()
                        } else {
                            app_name
                        },
                        title: summary,
                        body,
                    });
                }
            }
        })
        .ok();
}

/// Captures a screenshot via GNOME Shell's D-Bus Screenshot interface (for Ubuntu 24.04+).
pub fn take_gnome_screenshot_dbus(mode: &str, out_path: &str) -> Result<bool, String> {
    let conn = Connection::session().map_err(|e| format!("session dbus: {e}"))?;
    let proxy = Proxy::new(
        &conn,
        "org.gnome.Shell.Screenshot",
        "/org/gnome/Shell/Screenshot",
        "org.gnome.Shell.Screenshot",
    )
    .map_err(|e| format!("gnome screenshot proxy: {e}"))?;

    match mode {
        "area" => {
            let (x, y, w, h): (i32, i32, i32, i32) = proxy
                .call("SelectArea", &())
                .map_err(|e| format!("SelectArea: {e}"))?;
            if w <= 0 || h <= 0 {
                return Ok(false);
            }
            let (ok, _saved): (bool, String) = proxy
                .call("ScreenshotArea", &(x, y, w, h, true, out_path))
                .map_err(|e| format!("ScreenshotArea: {e}"))?;
            Ok(ok)
        }
        "window" => {
            let (ok, _saved): (bool, String) = proxy
                .call("ScreenshotWindow", &(true, false, true, out_path))
                .map_err(|e| format!("ScreenshotWindow: {e}"))?;
            Ok(ok)
        }
        _ => {
            let (ok, _saved): (bool, String) = proxy
                .call("Screenshot", &(false, true, out_path))
                .map_err(|e| format!("Screenshot: {e}"))?;
            Ok(ok)
        }
    }
}

fn extract_str(v: &OwnedValue) -> Option<String> {
    match &**v {
        Value::Str(s) => Some(s.to_string()),
        Value::ObjectPath(p) => Some(p.to_string()),
        _ => None,
    }
}

fn extract_i64(v: &OwnedValue) -> Option<i64> {
    match &**v {
        Value::I64(n) => Some(*n),
        Value::U64(n) => Some(*n as i64),
        Value::I32(n) => Some(i64::from(*n)),
        Value::U32(n) => Some(i64::from(*n)),
        _ => None,
    }
}

fn extract_artists(v: &OwnedValue) -> String {
    match &**v {
        Value::Array(arr) => arr
            .iter()
            .filter_map(|item| match item {
                Value::Str(s) => Some(s.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(", "),
        Value::Str(s) => s.to_string(),
        _ => String::new(),
    }
}

/// Reads battery percentage & charging status, preferring sysfs then UPower D-Bus.
pub fn read_battery() -> Option<BatteryInfo> {
    let mut conn = None;
    let mut check_upower = true;
    read_battery_cached(&mut conn, &mut check_upower)
}

/// Reads battery using a cached UPower system connection and avoids re-querying desktop machines without a battery.
pub fn read_battery_cached(
    upower_conn: &mut Option<Connection>,
    check_upower: &mut bool,
) -> Option<BatteryInfo> {
    if let Some(info) = read_sysfs_battery() {
        return Some(info);
    }
    if !*check_upower {
        return None;
    }
    if upower_conn.is_none() {
        match Connection::system() {
            Ok(c) => *upower_conn = Some(c),
            Err(_) => {
                *check_upower = false;
                return None;
            }
        }
    }
    let conn = upower_conn.as_ref()?;
    let Ok(proxy) = Proxy::new(
        conn,
        "org.freedesktop.UPower",
        "/org/freedesktop/UPower/devices/DisplayDevice",
        "org.freedesktop.UPower.Device",
    ) else {
        *check_upower = false;
        return None;
    };
    let Ok(is_present) = proxy.get_property::<bool>("IsPresent") else {
        *upower_conn = None;
        return None;
    };
    if !is_present {
        *check_upower = false;
        return None;
    }
    let pct: f64 = proxy.get_property("Percentage").ok()?;
    let state: u32 = proxy.get_property("State").unwrap_or(0);
    Some(BatteryInfo {
        percent: pct.clamp(0.0, 100.0).round() as u8,
        charging: matches!(state, 1 | 4 | 5),
    })
}

fn read_sysfs_battery() -> Option<BatteryInfo> {
    let base = Path::new("/sys/class/power_supply");
    let entries = fs::read_dir(base).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !name.starts_with("BAT") {
            continue;
        }
        let cap_raw = fs::read_to_string(path.join("capacity")).ok()?;
        let percent = cap_raw.trim().parse::<u8>().ok()?.min(100);
        let status = fs::read_to_string(path.join("status")).unwrap_or_default();
        let charging = status.trim().eq_ignore_ascii_case("Charging")
            || status.trim().eq_ignore_ascii_case("Full");
        return Some(BatteryInfo { percent, charging });
    }
    None
}

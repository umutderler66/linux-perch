//! D-Bus integrations for MPRIS2 media control and UPower/sysfs battery status.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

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
    let Ok(proxy) = Proxy::new(
        &conn,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    ) else {
        return Vec::new();
    };
    let Ok(names): Result<Vec<String>, _> = proxy.call("ListNames", &()) else {
        return Vec::new();
    };
    names
        .into_iter()
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
        .collect()
}

pub fn read_mpris_state() -> MprisState {
    let players = list_mpris_players();
    let Some(bus_name) = players.into_iter().next() else {
        return MprisState::default();
    };
    let Ok(conn) = Connection::session() else {
        return MprisState::default();
    };
    let Ok(player) = Proxy::new(
        &conn,
        bus_name.as_str(),
        "/org/mpris/MediaPlayer2",
        "org.mpris.MediaPlayer2.Player",
    ) else {
        return MprisState::default();
    };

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

    MprisState {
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
    }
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
    if let Some(info) = read_sysfs_battery() {
        return Some(info);
    }
    let conn = Connection::system().ok()?;
    let proxy = Proxy::new(
        &conn,
        "org.freedesktop.UPower",
        "/org/freedesktop/UPower/devices/DisplayDevice",
        "org.freedesktop.UPower.Device",
    )
    .ok()?;
    let is_present: bool = proxy.get_property("IsPresent").ok()?;
    if !is_present {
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

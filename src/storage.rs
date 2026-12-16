//! Atomic JSON persistence with corrupt-file `.bad` recovery.

use std::fs;
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

pub fn read_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    if !path.exists() {
        return T::default();
    }
    let Ok(raw) = fs::read_to_string(path) else {
        return T::default();
    };
    match serde_json::from_str::<T>(&raw) {
        Ok(val) => val,
        Err(err) => {
            log::warn!(
                "corrupt JSON in {} ({err}); moving aside to .bad",
                path.display()
            );
            let bad = path.with_extension("json.bad");
            let _ = fs::rename(path, bad);
            T::default()
        }
    }
}

pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(value).map_err(|e| format!("json encode: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Sample {
        items: Vec<String>,
    }

    #[test]
    fn atomic_write_and_read_roundtrip() {
        let dir =
            std::env::temp_dir().join(format!("linux_perch_storage_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = dir.join("sample.json");
        let data = Sample {
            items: vec!["one".into(), "two".into()],
        };
        write_json_atomic(&file, &data).expect("write");
        let read: Sample = read_json(&file);
        assert_eq!(read, data);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_json_is_moved_to_bad_and_returns_default() {
        let dir = std::env::temp_dir().join(format!("linux_perch_bad_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("notes.json");
        fs::write(&file, "{ not valid json").unwrap();
        let loaded: Sample = read_json(&file);
        assert_eq!(loaded, Sample::default());
        assert!(!file.exists());
        assert!(file.with_extension("json.bad").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}

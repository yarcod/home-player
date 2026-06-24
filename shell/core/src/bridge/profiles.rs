use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::bridge::{BridgeError, ProfileStore};

pub const GPU_PROFILES: [&str; 3] = ["Q-8C", "Q-12C", "Q-24C"];

pub fn is_valid_profile(p: &str) -> bool {
    GPU_PROFILES.contains(&p)
}

/// Default persistence path: $XDG_CONFIG_HOME/home-player/gpu-profiles.json
/// (falls back to ~/.config/home-player/gpu-profiles.json).
pub fn default_profiles_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    base.join("home-player").join("gpu-profiles.json")
}

pub struct FileProfileStore {
    path: PathBuf,
}

impl FileProfileStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn read_map(&self) -> HashMap<String, String> {
        match std::fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
            Err(_) => HashMap::new(),
        }
    }

    fn write_map(&self, map: &HashMap<String, String>) -> Result<(), BridgeError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| BridgeError::Failed(format!("profiles dir: {e}")))?;
        }
        let bytes = serde_json::to_vec_pretty(map)
            .map_err(|e| BridgeError::Failed(format!("profiles encode: {e}")))?;

        // Atomic write: write to temp file first, then rename.
        // This ensures that a crash mid-write leaves either the old complete file
        // or the new complete file — never a truncated one.
        let tmp_path = self.path.with_extension("json.tmp");
        std::fs::write(&tmp_path, bytes)
            .map_err(|e| BridgeError::Failed(format!("profiles write: {e}")))?;
        std::fs::rename(&tmp_path, &self.path)
            .map_err(|e| BridgeError::Failed(format!("profiles rename: {e}")))
    }

    #[doc(hidden)]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl ProfileStore for FileProfileStore {
    fn get(&self, game_id: &str) -> Option<String> {
        self.read_map().get(game_id).cloned()
    }

    fn set(&self, game_id: &str, profile: &str) -> Result<(), BridgeError> {
        if !is_valid_profile(profile) {
            return Err(BridgeError::Failed(format!("invalid gpu profile: {profile}")));
        }
        let mut map = self.read_map();
        map.insert(game_id.to_string(), profile.to_string());
        self.write_map(&map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, FileProfileStore) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gpu-profiles.json");
        (dir, FileProfileStore::new(path))
    }

    #[test]
    fn valid_profiles_are_the_three_ids() {
        assert_eq!(GPU_PROFILES, ["Q-8C", "Q-12C", "Q-24C"]);
        assert!(is_valid_profile("Q-12C"));
        assert!(!is_valid_profile("Q-99C"));
    }

    #[test]
    fn get_missing_returns_none() {
        let (_d, s) = store();
        assert_eq!(s.get("moonlight:gaming/Doom"), None);
    }

    #[test]
    fn set_then_get_roundtrips() {
        let (_d, s) = store();
        s.set("moonlight:gaming/Doom", "Q-24C").unwrap();
        assert_eq!(s.get("moonlight:gaming/Doom"), Some("Q-24C".to_string()));
    }

    #[test]
    fn set_persists_across_instances() {
        let (_d, s) = store();
        s.set("g1", "Q-8C").unwrap();
        let reopened = FileProfileStore::new(s.path().to_path_buf());
        assert_eq!(reopened.get("g1"), Some("Q-8C".to_string()));
    }

    #[test]
    fn set_rejects_invalid_profile() {
        let (_d, s) = store();
        assert!(matches!(
            s.set("g1", "garbage").unwrap_err(),
            BridgeError::Failed(_)
        ));
    }

    #[test]
    fn set_overwrites_existing() {
        let (_d, s) = store();
        s.set("g1", "Q-8C").unwrap();
        s.set("g1", "Q-12C").unwrap();
        assert_eq!(s.get("g1"), Some("Q-12C".to_string()));
    }

    #[test]
    fn corrupt_file_returns_empty_store() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("gpu-profiles.json");
        // Write invalid JSON to simulate a truncated or corrupted file
        std::fs::write(&path, b"not valid json {{{").unwrap();
        let s = FileProfileStore::new(path);
        // Should gracefully return None for any key, not panic
        assert_eq!(s.get("anything"), None);
        // Should not panic when trying to set after reading a corrupt file
        s.set("g1", "Q-8C").unwrap();
        assert_eq!(s.get("g1"), Some("Q-8C".to_string()));
    }
}

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::PathBuf};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct AppData {
    #[serde(default)]
    pub library_paths: Vec<PathBuf>,
    #[serde(default)]
    pub ratings: HashMap<String, i8>,
    #[serde(default)]
    pub artist_affinity: HashMap<String, i32>,
    #[serde(default)]
    pub genre_affinity: HashMap<String, i32>,
    #[serde(default)]
    pub recent_ids: Vec<String>,
    #[serde(default)]
    pub last_artist: Option<String>,
    #[serde(default)]
    pub last_genre: Option<String>,
}

pub fn app_data_dir() -> PathBuf {
    ProjectDirs::from("com", "Sonora", "Sonora")
        .map(|p| p.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".sonora"))
}

pub fn cache_dir() -> PathBuf {
    ProjectDirs::from("com", "Sonora", "Sonora")
        .map(|p| p.cache_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".sonora-cache"))
}

pub fn load() -> AppData {
    let path = app_data_dir().join("state.json");
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<AppData>(&bytes).ok())
        .unwrap_or_default()
}

pub fn save(data: &AppData) -> anyhow::Result<()> {
    let dir = app_data_dir();
    fs::create_dir_all(&dir)?;
    let path = dir.join("state.json");
    let bytes = serde_json::to_vec_pretty(data)?;
    fs::write(path, bytes)?;
    Ok(())
}

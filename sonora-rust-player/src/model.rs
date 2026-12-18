use std::path::PathBuf;

#[derive(Clone, Debug)]
pub enum TrackSource {
    Local(PathBuf),
    SoundCloud { id: u64 },
}

#[derive(Clone, Debug)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub genre: Option<String>,
    pub duration_ms: Option<u64>,
    pub permalink_url: Option<String>,
    pub source: TrackSource,
}

impl Track {
    pub fn local(path: PathBuf) -> Self {
        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown track")
            .to_owned();
        let id = format!("local:{}", path.to_string_lossy());
        Self {
            id,
            title,
            artist: "Локальная медиатека".to_owned(),
            genre: None,
            duration_ms: None,
            permalink_url: None,
            source: TrackSource::Local(path),
        }
    }

    pub fn is_soundcloud(&self) -> bool {
        matches!(&self.source, TrackSource::SoundCloud { .. })
    }

    pub fn source_caption(&self) -> &'static str {
        if self.is_soundcloud() {
            "SOUNDCLOUD"
        } else {
            "LOCAL FILE"
        }
    }
}

pub fn format_time(ms: u64) -> String {
    let total = ms / 1000;
    format!("{}:{:02}", total / 60, total % 60)
}

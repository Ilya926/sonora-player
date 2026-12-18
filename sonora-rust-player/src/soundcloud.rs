use crate::model::{Track, TrackSource};
use anyhow::{anyhow, bail, Context, Result};
use reqwest::blocking::{Client, Response};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE};
use serde::Deserialize;
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const API_BASE: &str = "https://api.soundcloud.com";
const TOKEN_URL: &str = "https://secure.soundcloud.com/oauth/token";

#[derive(Clone)]
pub struct SoundCloudApi {
    http: Client,
    token_cache: Arc<Mutex<Option<CachedToken>>>,
}

#[derive(Clone)]
struct CachedToken {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Instant,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: Option<u64>,
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct CollectionResponse {
    #[serde(default)]
    collection: Vec<ScTrack>,
}

#[derive(Deserialize)]
struct ScTrack {
    id: u64,
    title: String,
    #[serde(default)]
    duration: Option<u64>,
    #[serde(default)]
    genre: Option<String>,
    #[serde(default)]
    metadata_artist: Option<String>,
    #[serde(default)]
    permalink_url: Option<String>,
    #[serde(default)]
    user: Option<ScUser>,
}

#[derive(Deserialize)]
struct ScUser {
    username: String,
}

#[derive(Deserialize, Default)]
struct StreamUrls {
    #[serde(default)]
    http_mp3_128_url: Option<String>,
    #[serde(default)]
    preview_mp3_128_url: Option<String>,
    #[serde(default)]
    hls_mp3_128_url: Option<String>,
    #[serde(default)]
    hls_aac_160_url: Option<String>,
}

impl SoundCloudApi {
    pub fn new() -> Self {
        let http = Client::builder()
            .user_agent(concat!("Sonora/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(90))
            .build()
            .expect("reqwest client configuration is valid");
        Self {
            http,
            token_cache: Arc::new(Mutex::new(None)),
        }
    }

    pub fn credentials_configured() -> bool {
        let has_value = |name: &str| {
            std::env::var(name)
                .map(|value| !value.trim().is_empty())
                .unwrap_or(false)
        };
        has_value("SOUNDCLOUD_ACCESS_TOKEN")
            || (has_value("SOUNDCLOUD_CLIENT_ID") && has_value("SOUNDCLOUD_CLIENT_SECRET"))
    }

    fn access_token(&self) -> Result<String> {
        if let Ok(token) = std::env::var("SOUNDCLOUD_ACCESS_TOKEN") {
            if !token.trim().is_empty() {
                return Ok(token);
            }
        }

        let (client_id, client_secret) = match (
            std::env::var("SOUNDCLOUD_CLIENT_ID"),
            std::env::var("SOUNDCLOUD_CLIENT_SECRET"),
        ) {
            (Ok(id), Ok(secret)) if !id.trim().is_empty() && !secret.trim().is_empty() => {
                (id, secret)
            }
            _ => bail!("Не заданы SOUNDCLOUD_CLIENT_ID и SOUNDCLOUD_CLIENT_SECRET. Смотри README.md."),
        };

        let cached_refresh = {
            let guard = self
                .token_cache
                .lock()
                .map_err(|_| anyhow!("SoundCloud token cache is poisoned"))?;
            if let Some(token) = guard.as_ref() {
                if Instant::now() < token.expires_at {
                    return Ok(token.access_token.clone());
                }
                token.refresh_token.clone()
            } else {
                None
            }
        };

        let response = if let Some(refresh_token) = cached_refresh {
            self.http
                .post(TOKEN_URL)
                .form(&[
                    ("grant_type", "refresh_token"),
                    ("client_id", client_id.as_str()),
                    ("client_secret", client_secret.as_str()),
                    ("refresh_token", refresh_token.as_str()),
                ])
                .send()
                .context("Не удалось обновить SoundCloud OAuth token")?
        } else {
            self.http
                .post(TOKEN_URL)
                .basic_auth(&client_id, Some(&client_secret))
                .form(&[("grant_type", "client_credentials")])
                .send()
                .context("Не удалось получить SoundCloud OAuth token")?
        };

        let token_response: TokenResponse = response
            .error_for_status()
            .context("SoundCloud OAuth отклонил запрос")?
            .json()
            .context("SoundCloud вернул некорректный OAuth ответ")?;

        let ttl = token_response.expires_in.unwrap_or(3600).saturating_sub(60);
        let cache = CachedToken {
            access_token: token_response.access_token.clone(),
            refresh_token: token_response.refresh_token,
            expires_at: Instant::now() + Duration::from_secs(ttl.max(60)),
        };
        *self
            .token_cache
            .lock()
            .map_err(|_| anyhow!("SoundCloud token cache is poisoned"))? = Some(cache);

        Ok(token_response.access_token)
    }

    pub fn search_tracks(&self, query: &str) -> Result<Vec<Track>> {
        let token = self.access_token()?;
        let response: CollectionResponse = self
            .http
            .get(format!("{API_BASE}/tracks"))
            .header(AUTHORIZATION, format!("OAuth {token}"))
            .query(&[
                ("q", query),
                ("access", "playable"),
                ("limit", "30"),
                ("linked_partitioning", "true"),
            ])
            .send()
            .context("Не удалось выполнить поиск SoundCloud")?
            .error_for_status()
            .context("SoundCloud вернул ошибку поиска (проверь токен и лимиты API)")?
            .json()
            .context("SoundCloud вернул неожиданный формат ответа")?;

        Ok(response
            .collection
            .into_iter()
            .map(|item| {
                let artist = item
                    .metadata_artist
                    .or_else(|| item.user.map(|user| user.username))
                    .unwrap_or_else(|| "Unknown artist".to_owned());
                Track {
                    id: format!("sc:{}", item.id),
                    title: item.title,
                    artist,
                    genre: item.genre.filter(|g| !g.trim().is_empty()),
                    duration_ms: item.duration,
                    permalink_url: item.permalink_url,
                    source: TrackSource::SoundCloud { id: item.id },
                }
            })
            .collect())
    }

    pub fn download_track(&self, track: &Track, cache_dir: &Path) -> Result<PathBuf> {
        let id = match &track.source {
            TrackSource::SoundCloud { id } => *id,
            TrackSource::Local(_) => bail!("Локальный файл не нужно скачивать"),
        };
        let token = self.access_token()?;
        fs::create_dir_all(cache_dir).context("Не удалось создать папку аудиокэша")?;
        let path = cache_dir.join(format!("soundcloud-{id}.audio"));
        if path.exists() && fs::metadata(&path).map(|meta| meta.len() > 1024).unwrap_or(false) {
            return Ok(path);
        }

        // The documented /stream URL may redirect directly to an audio rendition.
        // Some API responses instead expose a JSON object with available transcodings.
        let mut response = self
            .http
            .get(format!("{API_BASE}/tracks/{id}/stream"))
            .header(AUTHORIZATION, format!("OAuth {token}"))
            .header("Accept", "audio/mpeg, audio/aac, application/octet-stream, application/json")
            .send()
            .context("Не удалось запросить поток SoundCloud")?
            .error_for_status()
            .context("Этот трек заблокирован для внешнего воспроизведения или недоступен")?;

        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();

        if content_type.contains("json") {
            let streams: StreamUrls = response
                .json()
                .context("SoundCloud вернул некорректный список транскодирований")?;
            let direct_url = streams
                .http_mp3_128_url
                .or(streams.preview_mp3_128_url);
            let Some(url) = direct_url else {
                let has_hls = streams.hls_mp3_128_url.is_some() || streams.hls_aac_160_url.is_some();
                if has_hls {
                    bail!("SoundCloud вернул только HLS-поток. Этот MVP пока воспроизводит прямые аудиопотоки, но не HLS-манифесты.");
                }
                bail!("Для этого трека SoundCloud не предоставил совместимый аудиопоток");
            };

            response = self
                .http
                .get(url)
                .header(AUTHORIZATION, format!("OAuth {token}"))
                .send()
                .context("Не удалось открыть URL транскодированного аудио")?
                .error_for_status()
                .context("SoundCloud не разрешил получить выбранный аудиопоток")?;
        }

        let final_content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if final_content_type.contains("mpegurl") || final_content_type.contains("x-mpegurl") {
            bail!("SoundCloud вернул HLS-манифест; декодирование HLS ещё не включено в этот MVP");
        }
        if final_content_type.contains("json") || final_content_type.contains("text/html") {
            bail!("Вместо аудиофайла SoundCloud вернул метаданные или HTML-страницу");
        }

        let mut file = File::create(&path).context("Не удалось создать файл аудиокэша")?;
        io::copy(&mut response, &mut file).context("Не удалось сохранить поток SoundCloud")?;
        let size = file.metadata()?.len();
        if size < 1024 {
            let _ = fs::remove_file(&path);
            bail!("SoundCloud вернул пустой или слишком короткий поток");
        }
        Ok(path)
    }
}
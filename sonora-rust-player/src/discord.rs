use crate::model::Track;
use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};

pub struct DiscordPresence {
    client: Option<DiscordIpcClient>,
    pub status: String,
}

impl DiscordPresence {
    pub fn new() -> Self {
        let app_id = match std::env::var("DISCORD_APP_ID") {
            Ok(value) if !value.trim().is_empty() => value,
            _ => {
                return Self {
                    client: None,
                    status: "Не настроено: DISCORD_APP_ID".to_owned(),
                }
            }
        };

        match DiscordIpcClient::new(&app_id) {
            Ok(mut client) => match client.connect() {
                Ok(()) => Self {
                    client: Some(client),
                    status: "Discord подключён".to_owned(),
                },
                Err(error) => Self {
                    client: None,
                    status: format!("Discord не запущен или IPC недоступен: {error}"),
                },
            },
            Err(error) => Self {
                client: None,
                status: format!("Не удалось создать Discord RPC клиент: {error}"),
            },
        }
    }

    pub fn update_track(&mut self, track: &Track, paused: bool) {
        if let Some(client) = self.client.as_mut() {
            let state = if paused {
                format!("Пауза · {}", track.artist)
            } else {
                track.artist.clone()
            };
            let activity = activity::Activity::new()
                .activity_type(activity::ActivityType::Listening)
                .details(track.title.as_str())
                .state(state.as_str());
            match client.set_activity(activity) {
                Ok(()) => {
                    self.status = if paused {
                        "Discord: трек на паузе".to_owned()
                    } else {
                        "Discord Rich Presence активен".to_owned()
                    };
                }
                Err(error) => self.status = format!("Ошибка Discord RPC: {error}"),
            }
        }
    }

    pub fn clear_activity(&mut self) {
        if let Some(client) = self.client.as_mut() {
            match client.clear_activity() {
                Ok(()) => self.status = "Discord: активность очищена".to_owned(),
                Err(error) => self.status = format!("Не удалось очистить Discord activity: {error}"),
            }
        }
    }
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod discord;
mod model;
mod persistence;
mod soundcloud;
mod wave;

use audio::AudioEngine;
use discord::DiscordPresence;
use eframe::egui;
use model::{format_time, Track, TrackSource};
use persistence::AppData;
use soundcloud::SoundCloudApi;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Discover,
    Wave,
    Library,
    Settings,
}

enum UiEvent {
    SearchFinished {
        query: String,
        result: Result<Vec<Track>, String>,
    },
    DownloadFinished {
        track: Track,
        result: Result<PathBuf, String>,
    },
}

struct SonoraApp {
    page: Page,
    search_query: String,
    search_results: Vec<Track>,
    wave_results: Vec<Track>,
    library: Vec<Track>,
    data: AppData,
    audio: AudioEngine,
    current_track: Option<Track>,
    queue: Vec<Track>,
    queue_index: Option<usize>,
    api: SoundCloudApi,
    discord: DiscordPresence,
    status: String,
    busy: bool,
    tx: Sender<UiEvent>,
    rx: Receiver<UiEvent>,
    volume: f32,
}

impl SonoraApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        load_environment();
        Self::apply_theme(&cc.egui_ctx);
        let (tx, rx) = mpsc::channel();
        let data = persistence::load();
        let library = Self::tracks_from_paths(&data.library_paths);
        let api = SoundCloudApi::new();
        let status = if SoundCloudApi::credentials_configured() {
            "Готов к поиску SoundCloud".to_owned()
        } else {
            "Добавь SoundCloud API credentials — см. README.md".to_owned()
        };

        Self {
            page: Page::Home,
            search_query: String::new(),
            search_results: Vec::new(),
            wave_results: Vec::new(),
            library,
            data,
            audio: AudioEngine::default(),
            current_track: None,
            queue: Vec::new(),
            queue_index: None,
            api,
            discord: DiscordPresence::new(),
            status,
            busy: false,
            tx,
            rx,
            volume: 0.75,
        }
    }

    fn apply_theme(ctx: &egui::Context) {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::from_rgb(13, 15, 21);
        visuals.window_fill = egui::Color32::from_rgb(20, 23, 31);
        visuals.extreme_bg_color = egui::Color32::from_rgb(9, 11, 16);
        visuals.faint_bg_color = egui::Color32::from_rgb(27, 31, 42);
        visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(24, 28, 38);
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(33, 38, 50);
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(48, 57, 73);
        visuals.widgets.active.bg_fill = egui::Color32::from_rgb(255, 111, 54);
        visuals.selection.bg_fill = egui::Color32::from_rgb(255, 111, 54);
        visuals.selection.stroke.color = egui::Color32::WHITE;
        ctx.set_visuals(visuals);

        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(10.0, 9.0);
        style.spacing.button_padding = egui::vec2(13.0, 8.0);
        ctx.set_style(style);
    }

    fn poll_events(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                UiEvent::SearchFinished { query, result } => {
                    self.busy = false;
                    match result {
                        Ok(tracks) => {
                            self.status = format!("Найдено треков: {} · запрос: {query}", tracks.len());
                            self.search_results = tracks;
                            let mut candidates = self.search_results.clone();
                            candidates.extend(self.library.iter().cloned());
                            self.wave_results = wave::recommend(&candidates, &self.data);
                        }
                        Err(error) => self.status = error,
                    }
                }
                UiEvent::DownloadFinished { track, result } => {
                    self.busy = false;
                    match result {
                        Ok(path) => self.start_local_playback(track, path),
                        Err(error) => self.status = error,
                    }
                }
            }
        }
    }

    fn request_search(&mut self, query: String) {
        let query = query.trim().to_owned();
        if query.is_empty() {
            self.status = "Введи имя исполнителя, трек или жанр".to_owned();
            return;
        }
        if !SoundCloudApi::credentials_configured() {
            self.page = Page::Settings;
            self.status = "Сначала настрой доступ к SoundCloud API в .env".to_owned();
            return;
        }

        self.busy = true;
        self.status = format!("Ищу в SoundCloud: {query}…");
        let api = self.api.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = api.search_tracks(&query).map_err(|e| e.to_string());
            let _ = tx.send(UiEvent::SearchFinished { query, result });
        });
    }

    fn start_wave(&mut self) {
        if let Some(query) = wave::preferred_search_query(&self.data) {
            self.page = Page::Wave;
            self.request_search(query);
        } else {
            let mut candidates = self.search_results.clone();
            candidates.extend(self.library.iter().cloned());
            self.wave_results = wave::recommend(&candidates, &self.data);
            self.page = Page::Wave;
            if self.wave_results.is_empty() {
                self.status = "Сначала найди и оцени несколько треков — так Волна поймёт твой вкус".to_owned();
            } else {
                self.status = "Волна обновлена по твоим оценкам и локальной медиатеке".to_owned();
            }
        }
    }

    fn play_track(&mut self, track: Track) {
        match track.source.clone() {
            TrackSource::Local(path) => self.start_local_playback(track, path),
            TrackSource::SoundCloud { .. } => {
                if !SoundCloudApi::credentials_configured() {
                    self.status = "Для воспроизведения SoundCloud нужны API credentials".to_owned();
                    return;
                }
                self.busy = true;
                self.status = format!("Загружаю поток на диск: {}…", track.title);
                let api = self.api.clone();
                let tx = self.tx.clone();
                let cache = persistence::cache_dir();
                thread::spawn(move || {
                    let result = api.download_track(&track, &cache).map_err(|e| e.to_string());
                    let _ = tx.send(UiEvent::DownloadFinished { track, result });
                });
            }
        }
    }

    fn play_from_queue(&mut self, index: usize, tracks: &[Track]) {
        if index >= tracks.len() {
            return;
        }
        self.queue = tracks.to_vec();
        self.queue_index = Some(index);
        self.play_track(tracks[index].clone());
    }

    fn next_track(&mut self) {
        if let Some(index) = self.queue_index {
            if index + 1 < self.queue.len() {
                let next = index + 1;
                self.queue_index = Some(next);
                let track = self.queue[next].clone();
                self.play_track(track);
            } else {
                self.status = "Конец очереди".to_owned();
            }
        }
    }

    fn previous_track(&mut self) {
        if self.audio.position() > Duration::from_secs(3) {
            self.audio.seek(Duration::ZERO);
            return;
        }
        if let Some(index) = self.queue_index {
            if index > 0 {
                let previous = index - 1;
                self.queue_index = Some(previous);
                let track = self.queue[previous].clone();
                self.play_track(track);
            }
        }
    }

    fn start_local_playback(&mut self, track: Track, path: PathBuf) {
        match self.audio.play_file(&path) {
            Ok(()) => {
                self.status = format!("Сейчас играет: {}", track.title);
                self.data.last_artist = Some(track.artist.clone());
                self.data.last_genre = track.genre.clone();
                self.data.recent_ids.push(track.id.clone());
                if self.data.recent_ids.len() > 100 {
                    let excess = self.data.recent_ids.len() - 100;
                    self.data.recent_ids.drain(0..excess);
                }
                self.current_track = Some(track.clone());
                self.discord.update_track(&track, false);
                let _ = persistence::save(&self.data);
            }
            Err(error) => self.status = format!("Ошибка воспроизведения: {error:#}"),
        }
    }

    fn rate_track(&mut self, track: &Track, rating: i8) {
        let previous = self.data.ratings.get(&track.id).copied().unwrap_or(0);
        let delta = rating - previous;
        self.data.ratings.insert(track.id.clone(), rating);
        let artist = track.artist.trim().to_lowercase();
        let artist_score = self.data.artist_affinity.entry(artist).or_insert(0);
        *artist_score = artist_score.saturating_add(delta as i32);

        if let Some(genre) = track.genre.as_deref().filter(|g| !g.trim().is_empty()) {
            let genre_score = self.data.genre_affinity.entry(genre.trim().to_lowercase()).or_insert(0);
            *genre_score = genre_score.saturating_add(delta as i32);
        }
        let mut candidates = self.search_results.clone();
        candidates.extend(self.library.iter().cloned());
        self.wave_results = wave::recommend(&candidates, &self.data);
        if let Err(error) = persistence::save(&self.data) {
            self.status = format!("Не удалось сохранить оценку: {error}");
        } else if rating > 0 {
            self.status = "Добавлено в предпочтения — Моя волна учтёт это".to_owned();
        } else {
            self.status = "Скрыто из рекомендаций — Моя волна учтёт это".to_owned();
        }
    }

    fn add_local_files(&mut self, paths: Vec<PathBuf>) {
        let allowed = ["flac", "wav", "mp3", "ogg", "opus", "m4a", "aac", "aiff", "aif", "alac"];
        for path in paths {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            if !allowed.contains(&ext.as_str()) {
                continue;
            }
            if !self.data.library_paths.contains(&path) {
                self.data.library_paths.push(path);
            }
        }
        self.library = Self::tracks_from_paths(&self.data.library_paths);
        let _ = persistence::save(&self.data);
        self.status = format!("В медиатеке {} файлов", self.library.len());
    }

    fn tracks_from_paths(paths: &[PathBuf]) -> Vec<Track> {
        paths
            .iter()
            .filter(|path| path.exists())
            .cloned()
            .map(Track::local)
            .collect()
    }

    fn render_track_row(&mut self, ui: &mut egui::Ui, track: &Track, index: usize, queue: &[Track]) {
        egui::Frame::new()
            .fill(egui::Color32::from_rgb(22, 26, 35))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let cover = egui::Frame::new()
                        .fill(egui::Color32::from_rgb(47 + (index as u8 % 3) * 12, 42, 54))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::same(11));
                    cover.show(ui, |ui| {
                        ui.label(egui::RichText::new("♫").size(20.0).color(egui::Color32::from_rgb(255, 135, 85)));
                    });

                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(&track.title).strong().size(15.0));
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&track.artist).color(egui::Color32::from_rgb(165, 174, 190)).size(12.5));
                            ui.label(egui::RichText::new(track.source_caption()).color(egui::Color32::from_rgb(255, 135, 85)).size(10.0).strong());
                        });
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("▶").clicked() {
                            self.play_from_queue(index, queue);
                        }
                        let current_rating = self.data.ratings.get(&track.id).copied().unwrap_or(0);
                        if ui.small_button(if current_rating < 0 { "×✓" } else { "×" }).clicked() {
                            self.rate_track(track, -1);
                        }
                        if ui.small_button(if current_rating > 0 { "♥" } else { "♡" }).clicked() {
                            self.rate_track(track, 1);
                        }
                        if let Some(ms) = track.duration_ms {
                            ui.label(egui::RichText::new(format_time(ms)).color(egui::Color32::GRAY).size(11.5));
                        }
                    });
                });
            });
    }

    fn render_home(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        egui::Frame::new()
            .fill(egui::Color32::from_rgb(32, 28, 39))
            .corner_radius(egui::CornerRadius::same(22))
            .inner_margin(egui::Margin::same(24))
            .show(ui, |ui| {
                ui.label(egui::RichText::new("SONORA / NATIVE PLAYER").color(egui::Color32::from_rgb(255, 145, 94)).strong().size(11.0));
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Твоя музыка.\nТвой ритм.").size(34.0).strong());
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Лёгкий Rust-плеер с поиском SoundCloud, персональной Волной и Discord Rich Presence.").size(14.0).color(egui::Color32::from_rgb(190, 194, 207)));
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if ui.button("Открыть Discover  →").clicked() {
                        self.page = Page::Discover;
                    }
                    if ui.button("Запустить Мою волну  ↗").clicked() {
                        self.start_wave();
                    }
                    if ui.button("Добавить локальную музыку").clicked() {
                        if let Some(files) = rfd::FileDialog::new().add_filter("Audio", &["flac", "wav", "mp3", "ogg", "opus", "m4a", "aac", "aiff", "aif", "alac"]).pick_files() {
                            self.add_local_files(files);
                        }
                    }
                });
            });

        ui.add_space(18.0);
        ui.label(egui::RichText::new("БЫСТРЫЙ ДОСТУП").size(11.0).strong().color(egui::Color32::from_rgb(150, 160, 180)));
        ui.columns(3, |columns| {
            let cards = [
                ("Discover", "Ищи музыку в SoundCloud", Page::Discover),
                ("Моя волна", "Рекомендации по твоим оценкам", Page::Wave),
                ("Медиатека", "FLAC, WAV и другие локальные файлы", Page::Library),
            ];
            for (i, (title, subtitle, page)) in cards.into_iter().enumerate() {
                egui::Frame::new().fill(egui::Color32::from_rgb(22, 26, 35)).corner_radius(egui::CornerRadius::same(14)).inner_margin(egui::Margin::same(14)).show(&mut columns[i], |ui| {
                    ui.label(egui::RichText::new(title).strong().size(16.0));
                    ui.add_space(5.0);
                    ui.label(egui::RichText::new(subtitle).color(egui::Color32::GRAY).size(12.0));
                    ui.add_space(9.0);
                    if ui.small_button("Перейти →").clicked() {
                        self.page = page;
                    }
                });
            }
        });

        ui.add_space(18.0);
        ui.label(egui::RichText::new("СЕЙЧАС В МЕДИАТЕКЕ").size(11.0).strong().color(egui::Color32::from_rgb(150, 160, 180)));
        ui.label(format!("{} локальных файлов · {} оценок вкуса", self.library.len(), self.data.ratings.len()));
    }

    fn render_discover(&mut self, ui: &mut egui::Ui) {
        ui.heading("Discover");
        ui.label(egui::RichText::new("Поиск по официальному SoundCloud API. Для внешнего проигрывания доступны только разрешённые к стримингу треки.").color(egui::Color32::GRAY).size(12.5));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(if self.busy { "Загрузка…" } else { "Источник: SoundCloud" });
            if !SoundCloudApi::credentials_configured() {
                ui.colored_label(egui::Color32::from_rgb(255, 180, 80), "Нужны API credentials — Настройки");
            }
        });
        ui.add_space(8.0);
        if self.search_results.is_empty() {
            ui.add_space(22.0);
            ui.label(egui::RichText::new("Найди что-нибудь новое").size(22.0).strong());
            ui.label("Введи исполнителя, название трека или жанр в строке поиска сверху.");
        } else {
            let tracks = self.search_results.clone();
            for (index, track) in tracks.iter().enumerate() {
                self.render_track_row(ui, track, index, &tracks);
                ui.add_space(5.0);
            }
        }
    }

    fn render_wave_visual(&self, ui: &mut egui::Ui) {
        let width = ui.available_width().max(260.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 90.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, egui::CornerRadius::same(14), egui::Color32::from_rgb(25, 25, 36));
        let count = 64;
        let gap = 3.0;
        let bar_width = ((rect.width() - 28.0) / count as f32 - gap).max(1.0);
        let phase = self.audio.position().as_secs_f32() * 0.65;
        for i in 0..count {
            let x = rect.left() + 14.0 + i as f32 * (bar_width + gap);
            let envelope = (i as f32 / count as f32 * std::f32::consts::PI).sin().abs();
            let pulse = ((i as f32 * 0.47 + phase).sin() * 0.5 + 0.5) * 0.72 + 0.18;
            let height = 9.0 + envelope * pulse * 56.0;
            let y = rect.center().y - height * 0.5;
            let bar = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(bar_width, height));
            let color = if i % 4 == 0 {
                egui::Color32::from_rgb(255, 139, 91)
            } else {
                egui::Color32::from_rgb(177, 91, 125)
            };
            painter.rect_filled(bar, egui::CornerRadius::same(3), color);
        }
        ui.add_space(7.0);
    }

    fn render_wave(&mut self, ui: &mut egui::Ui) {
        ui.heading("Моя волна");
        ui.label(egui::RichText::new("Персональная радиостанция: лайки усиливают похожих артистов и жанры, дизлайки исключают треки, история снижает повторы.").color(egui::Color32::GRAY).size(12.5));
        ui.add_space(10.0);
        self.render_wave_visual(ui);
        ui.horizontal(|ui| {
            if ui.button("⟳ Обновить волну").clicked() {
                self.start_wave();
            }
            ui.label(format!("Оценено треков: {}", self.data.ratings.len()));
        });
        ui.add_space(8.0);
        if self.wave_results.is_empty() {
            ui.add_space(18.0);
            ui.label(egui::RichText::new("Дай волне немного ориентиров").size(20.0).strong());
            ui.label("Открой Discover, найди 3–5 треков и поставь сердечки. Волна начнёт искать по твоему любимому жанру или исполнителю.");
            if ui.button("Перейти в Discover →").clicked() {
                self.page = Page::Discover;
            }
        } else {
            let tracks = self.wave_results.clone();
            for (index, track) in tracks.iter().enumerate() {
                self.render_track_row(ui, track, index, &tracks);
                ui.add_space(5.0);
            }
        }
    }

    fn render_library(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Медиатека");
            if ui.button("＋ Добавить файлы").clicked() {
                if let Some(files) = rfd::FileDialog::new().add_filter("Audio", &["flac", "wav", "mp3", "ogg", "opus", "m4a", "aac", "aiff", "aif", "alac"]).pick_files() {
                    self.add_local_files(files);
                }
            }
        });
        ui.label(egui::RichText::new("Локальное воспроизведение без браузерного движка. FLAC/WAV и другие форматы декодируются через Symphonia.").color(egui::Color32::GRAY).size(12.5));
        ui.add_space(10.0);
        if self.library.is_empty() {
            ui.label("Пока пусто. Нажми «Добавить файлы», чтобы открыть свою музыку.");
            return;
        }
        let tracks = self.library.clone();
        for (index, track) in tracks.iter().enumerate() {
            self.render_track_row(ui, track, index, &tracks);
            ui.add_space(5.0);
        }
    }

    fn render_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Настройки и подключения");
        ui.add_space(8.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(egui::RichText::new("SoundCloud API").strong().size(16.0));
            let configured = SoundCloudApi::credentials_configured();
            ui.horizontal(|ui| {
                ui.label("Статус:");
                ui.colored_label(if configured { egui::Color32::LIGHT_GREEN } else { egui::Color32::from_rgb(255, 185, 85) }, if configured { "credentials найдены" } else { "не настроено" });
            });
            ui.label("После установки открой «Настроить интеграции» в меню Пуск или запусти Configure-Integrations.ps1. Приложение использует Client Credentials для публичного поиска и разрешённого воспроизведения.");
            ui.hyperlink_to("SoundCloud Developer Guide", "https://developers.soundcloud.com/docs/api/guide");
        });
        ui.add_space(10.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(egui::RichText::new("Discord Rich Presence").strong().size(16.0));
            ui.label(&self.discord.status);
            ui.label("Добавь DISCORD_APP_ID в .env и перезапусти приложение. Discord Desktop должен быть запущен.");
            ui.hyperlink_to("Discord Developer Portal", "https://discord.com/developers/applications");
        });
        ui.add_space(10.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(egui::RichText::new("Qobuz / Hi-Res").strong().size(16.0));
            ui.label("Встроенный Qobuz Premium здесь не активирован. Для официального потока нужны выданные Qobuz партнёрские API-ключи и разрешение на интеграцию. Плеер не подменяет подписку и не обходит DRM.");
            ui.label("Пока можно слушать собственные FLAC/WAV/ALAC-файлы. Фактическое разрешение и частота вывода зависят от аудиоустройства и системного микшера.");
            ui.hyperlink_to("Qobuz Partnerships / API", "https://www.qobuz.com/us-en/page/annonceurs-partenariats");
        });
        ui.add_space(10.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(egui::RichText::new("Экономия памяти").strong().size(16.0));
            ui.label("Нативный egui вместо Electron/Chromium · декодируется один текущий трек · сетевой поток пишется на диск, а не целиком держится в RAM · UI обновляется с интервалом 500 мс.");
        });
    }

    fn render_player_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("player_bar")
            .exact_height(112.0)
            .frame(egui::Frame::new().fill(egui::Color32::from_rgb(18, 21, 29)).inner_margin(egui::Margin::symmetric(18, 10)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        if let Some(track) = &self.current_track {
                            ui.label(egui::RichText::new(&track.title).strong().size(14.0));
                            ui.label(egui::RichText::new(&track.artist).color(egui::Color32::GRAY).size(12.0));
                            if let Some(url) = track.permalink_url.as_deref() {
                                ui.hyperlink_to("Открыть на SoundCloud", url);
                            } else {
                                ui.label(egui::RichText::new("LOCAL FILE").color(egui::Color32::GRAY).size(10.0));
                            }
                        } else {
                            ui.label(egui::RichText::new("Ничего не играет").strong());
                            ui.label(egui::RichText::new("Выбери трек в Discover или Медиатеке").color(egui::Color32::GRAY).size(12.0));
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label("Громкость");
                                let mut volume = self.audio.volume();
                                if ui.add(egui::Slider::new(&mut volume, 0.0..=1.0).show_value(false)).changed() {
                                    self.audio.set_volume(volume);
                                    self.volume = volume;
                                }
                                ui.label(format!("{:.0}%", volume * 100.0));
                                if ui.button("|◀").clicked() {
                                    self.previous_track();
                                }
                                if ui.button("■").clicked() {
                                    self.audio.stop();
                                    self.current_track = None;
                                    self.discord.clear_activity();
                                }
                                if ui.button(if self.audio.is_paused() { "▶" } else { "Ⅱ" }).clicked() {
                                    self.audio.toggle_pause();
                                    if let Some(track) = self.current_track.clone() {
                                        self.discord.update_track(&track, self.audio.is_paused());
                                    }
                                }
                                if ui.button("▶|").clicked() {
                                    self.next_track();
                                }
                            });
                            let duration = self.audio.duration().unwrap_or_default();
                            let mut position = self.audio.position();
                            if !duration.is_zero() {
                                let mut seconds = position.as_secs_f32().clamp(0.0, duration.as_secs_f32());
                                let response = ui.add_sized([440.0, 18.0], egui::Slider::new(&mut seconds, 0.0..=duration.as_secs_f32()).show_value(false));
                                if response.changed() {
                                    position = Duration::from_secs_f32(seconds);
                                    self.audio.seek(position);
                                }
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(format_time(position.as_millis() as u64)).size(10.0).color(egui::Color32::GRAY));
                                    ui.add_space(385.0);
                                    ui.label(egui::RichText::new(format_time(duration.as_millis() as u64)).size(10.0).color(egui::Color32::GRAY));
                                });
                            } else {
                                ui.label(egui::RichText::new("Ожидание трека").size(11.0).color(egui::Color32::GRAY));
                            }
                        });
                    });
                });
            });
    }
}

impl eframe::App for SonoraApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_events();
        if self.current_track.is_some() && self.audio.is_finished() && !self.audio.is_paused() && !self.busy {
            let has_next = self.queue_index.map(|index| index + 1 < self.queue.len()).unwrap_or(false);
            if has_next {
                self.next_track();
            } else {
                self.status = "Воспроизведение завершено".to_owned();
                self.current_track = None;
                self.discord.clear_activity();
            }
        }

        egui::TopBottomPanel::top("top_header")
            .exact_height(66.0)
            .frame(egui::Frame::new().fill(egui::Color32::from_rgb(17, 20, 28)).inner_margin(egui::Margin::symmetric(18, 12)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("SONORA").size(19.0).strong().color(egui::Color32::from_rgb(255, 132, 79)));
                    ui.label(egui::RichText::new("●").color(egui::Color32::from_rgb(255, 132, 79)).size(8.0));
                    ui.add_space(16.0);
                    let search = ui.add_sized([360.0, 34.0], egui::TextEdit::singleline(&mut self.search_query).hint_text("Трек, артист или жанр…"));
                    let enter = search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button("Найти  ↵").clicked() || enter {
                        self.page = Page::Discover;
                        self.request_search(self.search_query.clone());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new("RUST · NATIVE · LOW OVERHEAD").size(10.0).color(egui::Color32::from_rgb(126, 139, 160)));
                        if self.busy {
                            ui.spinner();
                        }
                    });
                });
            });

        egui::SidePanel::left("navigation")
            .exact_width(196.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(egui::Color32::from_rgb(14, 17, 24)).inner_margin(egui::Margin::symmetric(12, 16)))
            .show(ctx, |ui| {
                ui.add_space(5.0);
                ui.label(egui::RichText::new("МУЗЫКА").size(10.0).strong().color(egui::Color32::from_rgb(119, 132, 153)));
                ui.add_space(8.0);
                for (page, label) in [
                    (Page::Home, "⌂   Главная"),
                    (Page::Discover, "⌕   Discover"),
                    (Page::Wave, "✳   Моя волна"),
                    (Page::Library, "▤   Медиатека"),
                ] {
                    let selected = self.page == page;
                    if ui.add_sized([170.0, 38.0], egui::Button::new(egui::RichText::new(label).color(if selected { egui::Color32::WHITE } else { egui::Color32::from_rgb(177, 185, 199) })).fill(if selected { egui::Color32::from_rgb(62, 43, 43) } else { egui::Color32::TRANSPARENT })).clicked() {
                        self.page = page;
                    }
                }
                ui.add_space(22.0);
                ui.label(egui::RichText::new("ПРИЛОЖЕНИЕ").size(10.0).strong().color(egui::Color32::from_rgb(119, 132, 153)));
                ui.add_space(8.0);
                if ui.add_sized([170.0, 38.0], egui::Button::new("⚙   Настройки").fill(if self.page == Page::Settings { egui::Color32::from_rgb(62, 43, 43) } else { egui::Color32::TRANSPARENT })).clicked() {
                    self.page = Page::Settings;
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.label(egui::RichText::new("v0.2.0 · Rust").size(10.0).color(egui::Color32::from_rgb(103, 115, 136)));
                    ui.label(egui::RichText::new(&self.status).size(10.0).color(egui::Color32::from_rgb(152, 160, 177)));
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(egui::Color32::from_rgb(13, 15, 21)).inner_margin(egui::Margin::same(22)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    match self.page {
                        Page::Home => self.render_home(ui),
                        Page::Discover => self.render_discover(ui),
                        Page::Wave => self.render_wave(ui),
                        Page::Library => self.render_library(ui),
                        Page::Settings => self.render_settings(ui),
                    }
                });
            });

        self.render_player_bar(ctx);
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}


fn load_environment() {
    // A packaged app is commonly launched from a shortcut with a different
    // working directory. Load a sibling .env first, then fall back to CWD.
    if let Ok(executable) = std::env::current_exe() {
        if let Some(directory) = executable.parent() {
            let env_path = directory.join(".env");
            if env_path.is_file() {
                let _ = dotenvy::from_path(env_path);
            }
        }
    }
    let _ = dotenvy::dotenv();
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1220.0, 820.0])
            .with_min_inner_size([900.0, 620.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Sonora — Native Music Player",
        options,
        Box::new(|cc| Ok(Box::new(SonoraApp::new(cc)))),
    )
}

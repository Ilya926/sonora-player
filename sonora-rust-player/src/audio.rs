use anyhow::{Context, Result};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::{fs::File, path::Path, time::Duration};

/// One output stream and one active decoder/player are kept alive at a time.
/// This avoids preloading an entire queue into RAM.
pub struct AudioEngine {
    output: Option<MixerDeviceSink>,
    player: Option<Player>,
    duration: Option<Duration>,
    volume: f32,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self {
            output: None,
            player: None,
            duration: None,
            volume: 0.75,
        }
    }
}

impl AudioEngine {
    pub fn play_file(&mut self, path: &Path) -> Result<()> {
        // Replace the Player for every new track. A stopped Rodio Player is not
        // reused, which avoids silent playback after Stop -> Play on some backends.
        if let Some(previous) = self.player.take() {
            previous.stop();
        }

        let file = File::open(path).with_context(|| format!("Не удалось открыть {:?}", path))?;
        let decoder = Decoder::try_from(file).context("Формат аудио не поддерживается декодером")?;
        let duration = decoder.total_duration();

        if self.output.is_none() {
            self.output = Some(
                DeviceSinkBuilder::open_default_sink()
                    .context("Не удалось открыть аудиоустройство по умолчанию")?,
            );
        }

        let output = self.output.as_ref().expect("output initialized");
        let player = Player::connect_new(output.mixer());
        player.set_volume(self.volume);
        player.append(decoder);
        player.play();

        self.duration = duration;
        self.player = Some(player);
        Ok(())
    }

    pub fn toggle_pause(&self) {
        if let Some(player) = &self.player {
            if player.is_paused() {
                player.play();
            } else {
                player.pause();
            }
        }
    }

    pub fn stop(&mut self) {
        if let Some(player) = self.player.take() {
            player.stop();
        }
        self.duration = None;
    }

    pub fn is_paused(&self) -> bool {
        self.player.as_ref().map(Player::is_paused).unwrap_or(true)
    }

    pub fn is_finished(&self) -> bool {
        self.player.as_ref().map(Player::empty).unwrap_or(true)
    }

    pub fn position(&self) -> Duration {
        self.player.as_ref().map(Player::get_pos).unwrap_or_default()
    }

    pub fn duration(&self) -> Option<Duration> {
        self.duration
    }

    pub fn seek(&self, position: Duration) {
        if let Some(player) = &self.player {
            let _ = player.try_seek(position);
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        if let Some(player) = &self.player {
            player.set_volume(self.volume);
        }
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }
}

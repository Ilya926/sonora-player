use crate::{model::Track, persistence::AppData};
use std::collections::HashSet;

/// Personalised ordering built from local likes/dislikes and play history.
/// Candidates are supplied by the user's SoundCloud Discover searches and local library.
pub fn recommend(candidates: &[Track], data: &AppData) -> Vec<Track> {
    let played: HashSet<&str> = data.recent_ids.iter().map(String::as_str).collect();
    let mut scored: Vec<(i32, Track)> = candidates
        .iter()
        .filter(|track| data.ratings.get(&track.id).copied().unwrap_or(0) >= 0)
        .cloned()
        .map(|track| {
            let artist = normalise(&track.artist);
            let genre = track.genre.as_deref().map(normalise).unwrap_or_default();
            let mut score = data.artist_affinity.get(&artist).copied().unwrap_or(0) * 5;
            score += data.genre_affinity.get(&genre).copied().unwrap_or(0) * 3;
            score += data.ratings.get(&track.id).copied().unwrap_or(0) as i32 * 8;
            if played.contains(track.id.as_str()) {
                score -= 4;
            }
            if data.ratings.get(&track.id) == Some(&-1) {
                score -= 100;
            }
            (score, track)
        })
        .collect();

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
    scored.into_iter().map(|(_, track)| track).collect()
}

pub fn preferred_search_query(data: &AppData) -> Option<String> {
    let best_genre = data
        .genre_affinity
        .iter()
        .filter(|(_, score)| **score > 0)
        .max_by_key(|(_, score)| *score)
        .map(|(name, _)| name.clone());
    if best_genre.is_some() {
        return best_genre;
    }

    let best_artist = data
        .artist_affinity
        .iter()
        .filter(|(_, score)| **score > 0)
        .max_by_key(|(_, score)| *score)
        .map(|(name, _)| name.clone());
    best_artist.or_else(|| data.last_genre.clone()).or_else(|| data.last_artist.clone())
}

fn normalise(value: &str) -> String {
    value.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TrackSource;
    use std::path::PathBuf;

    fn track(id: &str, artist: &str, genre: &str) -> Track {
        Track {
            id: id.to_owned(),
            title: id.to_owned(),
            artist: artist.to_owned(),
            genre: Some(genre.to_owned()),
            duration_ms: None,
            permalink_url: None,
            source: TrackSource::Local(PathBuf::from(format!("{id}.flac"))),
        }
    }

    #[test]
    fn recommendations_prioritise_liked_artist_and_genre() {
        let candidates = vec![
            track("neutral", "Other Artist", "Ambient"),
            track("match", "Favourite Artist", "Electronic"),
        ];
        let mut data = AppData::default();
        data.artist_affinity.insert("favourite artist".to_owned(), 2);
        data.genre_affinity.insert("electronic".to_owned(), 2);

        let result = recommend(&candidates, &data);
        assert_eq!(result.first().map(|item| item.id.as_str()), Some("match"));
    }

    #[test]
    fn disliked_tracks_are_excluded() {
        let candidates = vec![track("liked", "Artist A", "Rock"), track("hidden", "Artist B", "Pop")];
        let mut data = AppData::default();
        data.ratings.insert("hidden".to_owned(), -1);

        let result = recommend(&candidates, &data);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].id, "liked");
    }
}

//! Reads the two kinds of listening history that Spotify hands out.

use chrono::{DateTime, NaiveDateTime, Utc};
use serde::{Deserialize, de::DeserializeOwned};
use shared::import::ImportKind;
use unicode_normalization::UnicodeNormalization;

/// Shorter plays do not count as listens.
const SHORTEST_PLAY_MS: f64 = 30_000.0;

/// What a file says about the track.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Wanted {
    Id(String),
    Named { track: String, artist: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listen {
    pub wanted: Wanted,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a Spotify export of this kind")]
pub struct Unreadable;

/// One entry per item in the file, so that positions stay the same. Items that
/// are not listens, such as podcasts and skipped tracks, are `None`.
pub fn parse(kind: ImportKind, file: &[u8]) -> Result<Vec<Option<Listen>>, Unreadable> {
    match kind {
        ImportKind::Privacy => read::<PrivacyItem>(file)?
            .into_iter()
            .map(PrivacyItem::into_listen)
            .collect(),
        ImportKind::FullPrivacy => read::<FullPrivacyItem>(file)?
            .into_iter()
            .map(FullPrivacyItem::into_listen)
            .collect(),
        ImportKind::MongoDb => Err(Unreadable),
    }
}

fn read<T: DeserializeOwned>(file: &[u8]) -> Result<Vec<T>, Unreadable> {
    serde_json::from_slice(file).map_err(|error| {
        // Not the error's own message, which could quote the listening history.
        tracing::warn!(
            line = error.line(),
            column = error.column(),
            kind = ?error.classify(),
            "an uploaded file cannot be read"
        );
        Unreadable
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrivacyItem {
    end_time: String,
    artist_name: String,
    track_name: String,
    ms_played: f64,
}

impl PrivacyItem {
    fn into_listen(self) -> Result<Option<Listen>, Unreadable> {
        if self.ms_played < SHORTEST_PLAY_MS {
            return Ok(None);
        }
        // UTC, for example "2021-03-04 17:05"
        let at = ["%Y-%m-%d %H:%M", "%Y-%m-%d %H:%M:%S"]
            .iter()
            .find_map(|format| NaiveDateTime::parse_from_str(&self.end_time, format).ok())
            .ok_or(Unreadable)?;
        Ok(Some(Listen {
            wanted: Wanted::Named {
                track: self.track_name,
                artist: self.artist_name,
            },
            at: at.and_utc(),
        }))
    }
}

#[derive(Deserialize)]
struct FullPrivacyItem {
    ts: String,
    ms_played: f64,
    spotify_track_uri: Option<String>,
    master_metadata_track_name: Option<String>,
    master_metadata_album_artist_name: Option<String>,
}

impl FullPrivacyItem {
    fn into_listen(self) -> Result<Option<Listen>, Unreadable> {
        let named = |name: &Option<String>| name.as_ref().is_some_and(|name| !name.is_empty());
        let id = self
            .spotify_track_uri
            .as_deref()
            .and_then(|uri| uri.split(':').nth(2))
            .filter(|id| !id.is_empty());
        let (Some(id), true, true) = (
            id,
            named(&self.master_metadata_track_name),
            named(&self.master_metadata_album_artist_name),
        ) else {
            return Ok(None);
        };
        if self.ms_played < SHORTEST_PLAY_MS {
            return Ok(None);
        }
        Ok(Some(Listen {
            wanted: Wanted::Id(id.to_owned()),
            at: DateTime::parse_from_rfc3339(&self.ts)
                .map_err(|_| Unreadable)?
                .to_utc(),
        }))
    }
}

/// Spotify's search finds more without accents.
pub fn without_accents(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for letter in text.chars() {
        let known = match letter {
            // Not letters: "™" would become "TM".
            '\u{2100}'..='\u{214f}' => None,
            'Æ' => Some("AE"),
            'æ' => Some("ae"),
            'Œ' => Some("OE"),
            'œ' => Some("oe"),
            'Ø' => Some("O"),
            'ø' => Some("o"),
            'Đ' | 'Ð' => Some("D"),
            'đ' => Some("d"),
            'Ħ' => Some("H"),
            'ħ' => Some("h"),
            'ı' => Some("i"),
            'Ł' => Some("L"),
            'ł' => Some("l"),
            'ẞ' => Some("S"),
            'ß' => Some("s"),
            'Ŧ' => Some("T"),
            'ŧ' => Some("t"),
            _ => {
                let base: String = letter
                    .nfkd()
                    .filter(|part| !('\u{300}'..='\u{36f}').contains(part))
                    .collect();
                // Only Latin letters: others, such as "が", change their meaning.
                if !base.is_empty() && base.chars().all(|part| part.is_ascii_alphabetic()) {
                    plain.push_str(&base);
                    continue;
                }
                None
            }
        };
        match known {
            Some(replacement) => plain.push_str(replacement),
            None => plain.push(letter),
        }
    }
    plain
}

/// "Song (Remastered)" becomes "Song ". Names without brackets stay as they are.
pub fn before_brackets(name: &str) -> String {
    match name.split_once(['(', ')', '[', ']']) {
        Some((start, _)) => start.replace('\'', " "),
        None => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_account_data() -> Result<(), Box<dyn std::error::Error>> {
        let file = br#"[
            {"endTime":"2021-03-04 17:05","artistName":"A","trackName":"T","msPlayed":30000},
            {"endTime":"2021-03-04 17:06","artistName":"A","trackName":"Skipped","msPlayed":29999}
        ]"#;
        let listens = parse(ImportKind::Privacy, file)?;
        let expected = Listen {
            wanted: Wanted::Named {
                track: "T".to_owned(),
                artist: "A".to_owned(),
            },
            at: "2021-03-04T17:05:00Z".parse()?,
        };
        assert_eq!(listens, [Some(expected), None]);
        Ok(())
    }

    #[test]
    fn reads_extended_history() -> Result<(), Box<dyn std::error::Error>> {
        let item = |uri: &str, name: &str, ms: u32| {
            format!(
                r#"{{"ts":"2020-01-02T03:04:05Z","ms_played":{ms},"spotify_track_uri":{uri},
                    "master_metadata_track_name":{name},"master_metadata_album_artist_name":"A"}}"#
            )
        };
        let file = format!(
            "[{},{},{}]",
            item(r#""spotify:track:abc""#, r#""T""#, 30_000),
            item("null", "null", 90_000),
            item(r#""spotify:track:abc""#, r#""T""#, 100),
        );
        let listens = parse(ImportKind::FullPrivacy, file.as_bytes())?;
        let expected = Listen {
            wanted: Wanted::Id("abc".to_owned()),
            at: "2020-01-02T03:04:05Z".parse()?,
        };
        assert_eq!(listens, [Some(expected), None, None]);
        Ok(())
    }

    #[test]
    fn rejects_other_files() {
        for file in ["", "{}", "[{}]", r#"[{"endTime":"2021-03-04 17:05"}]"#] {
            assert_eq!(
                parse(ImportKind::Privacy, file.as_bytes()),
                Err(Unreadable),
                "{file}"
            );
        }
        let no_date = br#"[{"endTime":"soon","artistName":"A","trackName":"T","msPlayed":30000}]"#;
        assert_eq!(parse(ImportKind::Privacy, no_date), Err(Unreadable));
    }

    #[test]
    fn simplifies_names_for_the_search() {
        assert_eq!(
            without_accents("Beyoncé Sigur Rós Mø Łódź"),
            "Beyonce Sigur Ros Mo Lodz"
        );
        assert_eq!(without_accents("がんばれ й 한국 ™"), "がんばれ й 한국 ™");
        assert_eq!(
            before_brackets("Don't Stop (Remastered) [Live]"),
            "Don t Stop "
        );
        assert_eq!(before_brackets("Don't Stop"), "Don't Stop");
    }
}

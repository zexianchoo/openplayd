use super::{Error, playlist::Playlist};
use std::time::Duration;

const MAX_TRACKS: usize = 8;

/// An owned, nonempty table of language-labelled media playlists for one session.
pub struct PlaylistStore {
    tracks: Vec<(String, Playlist)>,
    selected: usize,
}

impl PlaylistStore {
    /// Parse a whole replacement before touching live state. The first language
    /// is the initial default. Track labels are supplied by the fixture owner.
    pub fn parse<'a>(tracks: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<Self, Error> {
        let mut store = Self {
            tracks: Vec::new(),
            selected: 0,
        };
        for (language, text) in tracks {
            if store.tracks.len() == MAX_TRACKS {
                return Err(Error::PlaylistLimit);
            }
            if language.len() > 32
                || !language
                    .split('-')
                    .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric()))
                || store.index(language).is_some()
            {
                return Err(Error::InvalidLanguage);
            }
            store
                .tracks
                .push((language.to_ascii_lowercase(), Playlist::parse(text)?));
        }
        if store.tracks.is_empty() {
            return Err(Error::InvalidPlaylist);
        }
        Ok(store)
    }

    fn index(&self, language: &str) -> Option<usize> {
        self.tracks
            .iter()
            .position(|(tag, _)| tag.eq_ignore_ascii_case(language))
    }

    pub(super) fn select(&mut self, language: &str) -> Result<(), Error> {
        self.selected = self.index(language).ok_or(Error::UnknownLanguage)?;
        Ok(())
    }

    pub(super) fn language(&self) -> &str {
        &self.tracks[self.selected].0
    }

    pub(super) fn locate(&self, position: Duration) -> Result<(&str, Duration), Error> {
        self.tracks[self.selected].1.locate(position)
    }
}

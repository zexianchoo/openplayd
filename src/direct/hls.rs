//! Direct HLS selection is local to a receiver. No environment or sender data
//! can select an executable or bypass the relay.
use super::Reason;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HlsPlayer {
    #[default]
    Native,
    Playbin2,
    Playbin3,
}

/// A checked direct playback configuration. Default: native relay and original
/// audio if identified, otherwise the declared default or first rendition.
/// Encrypted playlists are refused unless explicitly enabled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hls {
    languages: Vec<String>,
    aes128: bool,
}

impl Hls {
    /// `languages` is `original` or up to 16 colon-separated language tags.
    /// GStreamer output adapters are not HLS players. Reject explicit requests
    /// until a relay-confined playbin implementation is available.
    pub fn new(player: HlsPlayer, languages: &str) -> Result<Self, Reason> {
        if player != HlsPlayer::Native {
            return Err(Reason::Unsupported);
        }
        let mut result = Self::default();
        if languages == "original" {
            return Ok(result);
        }
        if languages.len() > 16 * 33 - 1 {
            return Err(Reason::TooLarge);
        }
        for language in languages.split(':') {
            let mut parts = language.split('-');
            let primary = parts.next().unwrap_or_default();
            if result.languages.len() >= 16 || language.len() > 32 {
                return Err(Reason::TooLarge);
            }
            if !(2..=3).contains(&primary.len())
                || !primary.bytes().all(|b| b.is_ascii_alphabetic())
                || parts.any(|part| {
                    !(1..=8).contains(&part.len())
                        || !part.bytes().all(|b| b.is_ascii_alphanumeric())
                })
            {
                return Err(Reason::Unsupported);
            }
            result.languages.push(language.to_ascii_lowercase());
        }
        Ok(result)
    }

    /// Permit authorized AES-128 identity keys for whole MPEG-TS VOD segments.
    /// Keep the host log level at Info or below during playback: verbose HTTP
    /// diagnostics can reveal signed URLs and cause the receiver to refuse loads.
    #[must_use]
    pub fn with_aes128(mut self) -> Self {
        self.aes128 = true;
        self
    }

    pub(super) fn aes128(&self) -> bool {
        self.aes128
    }

    /// Smaller is better. Prefer exact tags to regional variants at the same
    /// preference index, and preserve playlist order on ties.
    pub(super) fn rank(
        &self,
        language: &str,
        original: bool,
        default: bool,
    ) -> (usize, bool, bool, bool) {
        let mut rank = (usize::MAX, true, !original, !default);
        for (index, tag) in self.languages.iter().enumerate() {
            let exact = language.eq_ignore_ascii_case(tag);
            if exact
                || language
                    .split_once('-')
                    .is_some_and(|(base, _)| base.eq_ignore_ascii_case(tag))
            {
                rank.0 = index;
                rank.1 = !exact;
                break;
            }
        }
        rank
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes128_requires_explicit_opt_in_and_preserves_preferences() {
        let hls = Hls::new(HlsPlayer::Native, "es:en").unwrap();
        assert!(!Hls::default().aes128());
        assert!(!hls.aes128());
        let enabled = hls.clone().with_aes128();
        assert!(enabled.aes128());
        assert_eq!(
            enabled.rank("en", false, false),
            hls.rank("en", false, false)
        );
    }

    #[test]
    fn no_implicit_backend_switch_or_unbounded_preferences() {
        for player in [HlsPlayer::Playbin2, HlsPlayer::Playbin3] {
            assert_eq!(Hls::new(player, "original"), Err(Reason::Unsupported));
        }
        for tags in [
            "",
            "en:",
            "-es",
            "fr::en",
            "en--US",
            "original:fr",
            "es/../en",
            &"de:".repeat(17),
        ] {
            assert!(Hls::new(HlsPlayer::Native, tags).is_err());
        }
        let preferences = Hls::new(HlsPlayer::Native, "fr:ES:en").unwrap();
        let rank = |language| preferences.rank(language, false, false);
        assert!(rank("es") < rank("es-MX"));
        assert!(rank("es-MX") < rank("en"));
    }
}

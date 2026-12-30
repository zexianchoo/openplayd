//! `_airplay._tcp` TXT for a receiver that pairs, and in opt-in mirroring mode
//! also shows a screen.
//!
//! Field meanings were checked against cidermill-airplay 0.10.0
//! (GPL-3.0-or-later), `receiver/advertisement.rs` and `features.rs`. No code
//! was copied. Differences from its audio receiver, all deliberate:
//!
//! - No `_raop._tcp` record. Its keys (`cn`, `et`, `md`, `tp`) describe
//!   a separate audio service, not the paired realtime route served here.
//! - No `gid`, `gcgl` or `igl`, which describe multiroom groups, and no `acl`.
//! - `flags` omits "audio cable attached" and `model` names no Apple product.
//!
//! A sender may hide a receiver without media bits. Add those bits only
//! together with a working media route, never to appear in a picker.
use super::Txt;
use std::io;

/// Bit 46 (HomeKit pairing) and bit 48 (CoreUtils pairing and encryption).
/// The provider must report the same word from `GET /info`.
pub const FEATURES: u64 = 1 << 46 | 1 << 48;
/// Opt-in mirroring only: adds bit 7 (screen), bit 14 (FairPlay setup), bit 30
/// (unified advertiser info) and bit 40 (buffered audio). This is the smallest
/// set a real Mac has mirrored to. Bit 40 overclaims, because buffered audio is
/// not built, but without it that Mac falls back to an older session that never paired.
#[cfg(feature = "mirroring")]
pub const MIRROR_FEATURES: u64 = FEATURES | 1 << 7 | 1 << 14 | 1 << 30 | 1 << 40;
/// Added only with a sound output: bit 9 (audio) and bit 21 (AAC-ELD at 44.1 kHz
/// in stereo). A real Mac asked for sound with both, and with neither one alone.
#[cfg(feature = "mirroring")]
pub const SOUND_FEATURES: u64 = 1 << 9 | 1 << 21;
/// Audio, ALAC and unified advertisement. No screen or buffered audio.
#[cfg(feature = "mirroring")]
pub const MUSIC_FEATURES: u64 = 1 << 9 | 1 << 19 | 1 << 30;
/// Opt-in direct playback only: bit 0 (video by URL) and bit 4 (HLS). What an
/// Apple sender needs to offer it was never tested.
#[cfg(feature = "direct")]
pub const DIRECT_FEATURES: u64 = 1 | 1 << 4;
/// Added to those only with a sound output: bit 9 (audio).
#[cfg(feature = "direct")]
pub const DIRECT_SOUND: u64 = 1 << 9;
/// Bit 3 (PIN protected) and bit 9 (pairing required). The provider must
/// therefore refuse transient pairing.
pub const STATUS_FLAGS: u32 = 1 << 3 | 1 << 9;
pub const MODEL: &str = "openplayd";
pub const PROTOCOL_VERSION: &str = "1.1";
/// The AirPlay version whose pairing dialect the provider speaks.
pub const SOURCE_VERSION: &str = "366.0";

/// Public identity supplied by the pairing provider, so holding one means a
/// provider exists. Not `Debug`: these values identify the receiver.
pub struct NativeIdentity {
    pub(crate) name: String,
    device_id: String,
    pairing_id: String,
    public_key: [u8; 32],
    pub(crate) features: u64,
}

impl NativeIdentity {
    /// `device_id` is `AA:BB:CC:DD:EE:FF` and `pairing_id` an upper-case UUID.
    /// Both are published verbatim because pairing signs the exact `pi` bytes.
    /// `public_key` is the Ed25519 public half, never the signing key.
    pub fn new(device_id: &str, pairing_id: &str, public_key: [u8; 32]) -> io::Result<Self> {
        if !shaped(device_id, 17, b':', |i| i % 3 == 2)
            || !shaped(pairing_id, 36, b'-', |i| matches!(i, 8 | 13 | 18 | 23))
            || public_key == [0; 32]
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "malformed native identity",
            ));
        }
        Ok(Self {
            name: "openplayd".to_owned(),
            device_id: device_id.to_owned(),
            pairing_id: pairing_id.to_owned(),
            public_key,
            features: FEATURES,
        })
    }

    /// The human-readable DNS-SD instance, not a host name or model.
    pub fn name(&self) -> &str {
        &self.name
    }

    // Use only the already-public, validated device ID for custom hosts. No
    // lossy transliteration of display labels or collisions between slugs.
    pub(super) fn host(&self) -> String {
        if self.name == "openplayd" {
            return "openplayd.local.".into();
        }
        format!(
            "airplay-{}.local.",
            self.device_id.replace(':', "").to_ascii_lowercase()
        )
    }

    /// Claims what `features` says. Only for a receiver that serves it.
    #[cfg(feature = "mirroring")]
    pub(crate) fn claiming(mut self, features: u64) -> Self {
        self.features = features;
        self
    }

    pub(crate) fn txt(&self) -> Vec<(&'static str, String)> {
        let (low, high) = (self.features & 0xffff_ffff, self.features >> 32);
        let key = self.public_key.iter().map(|b| format!("{b:02x}")).collect();
        let txt: &Txt = &[
            ("deviceid", self.device_id.clone()),
            ("features", format!("0x{low:X},0x{high:X}")),
            ("flags", format!("0x{STATUS_FLAGS:X}")),
            ("model", MODEL.to_owned()),
            ("pi", self.pairing_id.clone()),
            ("pk", key),
            ("protovers", PROTOCOL_VERSION.to_owned()),
            // macOS ignores a receiver without `psi`. It accepts the `pi` value.
            ("psi", self.pairing_id.clone()),
            ("srcvers", SOURCE_VERSION.to_owned()),
        ];
        txt.to_vec()
    }
}

/// Upper-case hex of exactly `len` bytes with `separator` where `at` says so.
fn shaped(text: &str, len: usize, separator: u8, at: impl Fn(usize) -> bool) -> bool {
    text.len() == len
        && text.bytes().enumerate().all(|(i, b)| {
            if at(i) {
                b == separator
            } else {
                matches!(b, b'0'..=b'9' | b'A'..=b'F')
            }
        })
}

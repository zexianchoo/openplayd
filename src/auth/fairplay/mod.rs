// SPDX-License-Identifier: GPL-3.0-or-later
//! The two fixed `/fp-setup` replies a sender expects before it mirrors.
//!
//! This holds no key and unwraps none. Callers must already hold a pairing grant.
//! Never log a request or a reply. Adapted from `rust-airplay` 0.3.2, which
//! translated UxPlay's `fairplay_playfair.c`, Copyright (C) 2018 Juho
//! Vähä-Herttua. See `NOTICE.md`.

mod tables;

use tables::{FP_HEADER, REPLY_MESSAGES};

const REPLY_LEN: usize = 142;

/// A message with an unexpected length, version or mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused;

/// Answers either step. The length tells them apart: 16 bytes, then 164.
pub fn answer(request: &[u8]) -> Result<Vec<u8>, Refused> {
    if request.get(4) != Some(&3) {
        return Err(Refused);
    }
    match request.len() {
        16 => REPLY_MESSAGES
            .as_chunks::<REPLY_LEN>()
            .0
            .get(usize::from(request[14]))
            .map(|reply| reply.to_vec())
            .ok_or(Refused),
        164 => Ok([&FP_HEADER[..], &request[144..]].concat()),
        _ => Err(Refused),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(len: usize) -> Vec<u8> {
        let mut bytes: Vec<u8> = (0..=255).cycle().take(len).collect();
        bytes[4] = 3;
        bytes
    }

    #[test]
    fn setup_selects_one_of_four_replies() {
        for mode in 0..4 {
            let mut setup = request(16);
            setup[14] = mode;
            let reply = answer(&setup).unwrap();
            assert_eq!(reply.len(), REPLY_LEN);
            assert_eq!(&reply[..13], b"FPLY\x03\x01\x02\0\0\0\0\x82\x02");
            assert_eq!(reply[13], mode);
        }
    }

    #[test]
    fn handshake_echoes_the_last_twenty_bytes() {
        let handshake = request(164);
        let reply = answer(&handshake).unwrap();
        assert_eq!(&reply[..12], b"FPLY\x03\x01\x04\0\0\0\0\x14");
        assert_eq!(reply[12..], handshake[144..]);
    }

    #[test]
    fn refuses_a_wrong_length_version_or_mode() {
        for len in [0, 4] {
            assert_eq!(answer(&vec![3; len]), Err(Refused), "{len}");
        }
        for len in [5, 15, 17, 163, 165] {
            assert_eq!(answer(&request(len)), Err(Refused), "{len}");
        }
        for (len, at, value) in [(16, 4, 2), (164, 4, 2), (16, 14, 4), (16, 14, 255)] {
            let mut bad = request(len);
            bad[at] = value;
            assert_eq!(answer(&bad), Err(Refused), "byte {at} = {value}");
        }
    }
}

//! RFC 8216 whole-segment encryption. CBC does not authenticate content;
//! require the guarded HTTPS fetcher and keep the TS-only format check here.
use super::{Reason, fetch::Failure};
use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};

pub(super) fn transport(
    mut bytes: Vec<u8>,
    key: &[u8; 16],
    iv: &[u8; 16],
) -> Result<Vec<u8>, Failure> {
    // Do not distinguish a bad key, bad padding or unexpected clear format.
    let refused = Failure::Final(Reason::Protected);
    let decoder = cbc::Decryptor::<aes::Aes128>::new(key.into(), iv.into());
    let Ok(plain) = decoder.decrypt_padded::<Pkcs7>(&mut bytes) else {
        return Err(refused);
    };
    let (packets, tail) = plain.as_chunks::<188>();
    if packets.is_empty() || !tail.is_empty() || !packets.iter().all(|ts| ts[0] == 0x47) {
        return Err(refused);
    }
    let len = plain.len();
    bytes.truncate(len);
    Ok(bytes)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use aes::cipher::BlockModeEncrypt;

    pub(in crate::direct) fn seal(plain: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0; plain.len() + 16];
        bytes[..plain.len()].copy_from_slice(plain);
        let encoder = cbc::Encryptor::<aes::Aes128>::new(&[7; 16].into(), &[0; 16].into());
        encoder
            .encrypt_padded::<Pkcs7>(&mut bytes, plain.len())
            .unwrap()
            .to_vec()
    }

    #[test]
    fn encrypted_hls_only_accepts_complete_transport_packets() {
        let mut packets = vec![0x47; 376];
        let valid = seal(&packets);
        let read = |bytes| transport(bytes, &[7; 16], &[0; 16]);
        assert_eq!(read(valid.clone()).unwrap(), packets);
        packets[188] = 0;
        for bad in [
            vec![],
            valid[1..].to_vec(),
            seal(&[]),
            seal(&packets),
            seal(&packets[..187]),
            seal(b"#EXTM3U\n"),
        ] {
            assert_eq!(read(bad), Err(Failure::Final(Reason::Protected)));
        }
        assert_eq!(
            transport(valid, &[6; 16], &[0; 16]),
            Err(Failure::Final(Reason::Protected))
        );
    }
}

use super::parse::rgba_len;
use super::*;

fn tag(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    [name.as_slice(), &(data.len() as u32).to_be_bytes(), data].concat()
}

pub(super) fn track(title: &[u8]) -> Vec<u8> {
    tag(b"mlit", &tag(b"minm", title))
}

#[test]
fn dmap_is_one_exact_bounded_item() {
    for extra in 0..=1 {
        let fields = [
            tag(b"minm", b"a"),
            tag(b"unkn", &vec![0; 65536 - 25 + extra]),
        ]
        .concat();
        let item = tag(b"mlit", &fields);
        assert_eq!(item.len(), 65536 + extra);
        assert_eq!(Metadata::parse(&item).is_some(), extra == 0);
    }
    let item = tag(
        b"mlit",
        &[
            tag(b"minm", "Song 🎵".as_bytes()),
            tag(b"asar", b"Artist"),
            tag(b"asal", b"Album"),
            tag(b"asul", b"https://example.invalid/link"),
        ]
        .concat(),
    );
    let metadata = Metadata::parse(&item).unwrap();
    assert_eq!(metadata.title.as_deref(), Some("Song 🎵"));
    assert_eq!(metadata.artist.as_deref(), Some("Artist"));
    assert_eq!(metadata.album.as_deref(), Some("Album"));
    for end in 0..item.len() {
        assert!(Metadata::parse(&item[..end]).is_none());
    }
    for field in [b"minm", b"asar", b"asal"] {
        let text = "é".repeat(2048);
        let valid = tag(field, text.as_bytes());
        assert!(Metadata::parse(&tag(b"mlit", &valid)).is_some());
        assert!(Metadata::parse(&tag(b"mlit", &tag(field, &[b'x'; 4097]))).is_none());
        assert!(Metadata::parse(&tag(b"mlit", &valid.repeat(2))).is_none());
    }
    for bad in [
        track(b"\xff"),
        track(b"bad\n"),
        track(b"\x1b[2J"),
        item.repeat(2),
        tag(b"mlit", b"minm\xff\xff\xff\xff"),
        tag(b"mlit", &tag(b"asul", b"https://example.invalid/")),
    ] {
        assert!(Metadata::parse(&bad).is_none());
    }
}

pub(super) fn png_image(width: u32, height: u32) -> Vec<u8> {
    let mut out = vec![];
    {
        let encoder = png::Encoder::new(&mut out, width, height);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&vec![77; (width * height) as usize])
            .unwrap();
    }
    out
}

// One 8x8 neutral gray block. Quantizers all 1, one one-bit code each for
// DC difference zero and AC end-of-block. No external image or encoder.
pub(super) fn jpeg_image(size: Option<usize>) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xd8, 0xff, 0xdb, 0, 67, 0];
    bytes.extend([1; 64]);
    bytes.extend([0xff, 0xc0, 0, 11, 8, 0, 8, 0, 8, 1, 1, 0x11, 0]);
    for class in [0, 0x10] {
        bytes.extend([0xff, 0xc4, 0, 20, class, 1]);
        bytes.extend([0; 16]);
    }
    let scan = [0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 0x3f, 0xff, 0xd9];
    if let Some(size) = size {
        while bytes.len() + scan.len() < size {
            let len = (size - bytes.len() - scan.len() - 2).min(65534);
            bytes.extend([0xff, 0xfe]);
            bytes.extend((len as u16).to_be_bytes());
            bytes.resize(bytes.len() + len - 2, 0);
        }
    }
    bytes.extend(scan);
    bytes
}

#[test]
fn real_decoders_require_inline_matching_complete_images() {
    for (mime, other, bytes, value, side) in [
        ("image/png", "image/jpeg", png_image(2, 2), 77, 2),
        ("image/jpeg", "image/png", jpeg_image(None), 128, 8),
    ] {
        let cover = Cover::decode(mime, &bytes).unwrap();
        assert_eq!((cover.width, cover.height), (side, side));
        assert_eq!(
            cover.rgba,
            [value, value, value, 255].repeat((side * side) as usize)
        );
        assert!(Cover::decode(other, &bytes).is_none());
        assert!(Cover::decode(mime, b"https://example.invalid/cover").is_none());
        assert!(Cover::decode("image/gif", &bytes).is_none());
        for end in 0..bytes.len() {
            assert!(Cover::decode(mime, &bytes[..end]).is_none());
        }
    }
    let mut damaged = png_image(1, 1);
    damaged[42] ^= 1;
    assert!(Cover::decode("image/png", &damaged).is_none());
}

#[test]
fn encoded_and_decoded_limits_are_inclusive() {
    let jpeg = jpeg_image(Some(4 * 1024 * 1024));
    assert_eq!(jpeg.len(), 4 * 1024 * 1024);
    assert!(Cover::decode("image/jpeg", &jpeg).is_some());
    let jpeg = jpeg_image(Some(4 * 1024 * 1024 + 1));
    assert!(Cover::decode("image/jpeg", &jpeg).is_none());
    for (w, h) in [(4096, 1), (1, 4096), (4096, 2048)] {
        assert_eq!(
            Cover::decode("image/png", &png_image(w, h))
                .unwrap()
                .rgba
                .len(),
            (w * h * 4) as usize
        );
    }
    for (w, h) in [
        (4097, 1),
        (1, 4097),
        (4096, 2049),
        (0, 1),
        (u32::MAX, u32::MAX),
    ] {
        assert!(rgba_len(w, h).is_none());
    }
    assert!(Cover::decode("image/png", &png_image(4097, 1)).is_none());
}

use std::io::Cursor;
use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;

pub const MAX_METADATA: usize = 64 * 1024;
pub const MAX_IMAGE: usize = 4 * 1024 * 1024;
const MAX_SIDE: u32 = 4096;
const MAX_RGBA: usize = 32 * 1024 * 1024;

/// Plain text only. Intentionally not Debug: never log sender content.
#[derive(Default, PartialEq, Eq)]
pub struct Metadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

impl Metadata {
    /// Exactly one flat DMAP listing item. Skip unrelated fields (including
    /// references) as opaque bytes, never recursively interpreting a tag.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_METADATA {
            return None;
        }
        let (b"mlit", mut fields, []) = tag(bytes)? else {
            return None;
        };
        let mut result = Self::default();
        while !fields.is_empty() {
            let (name, data, rest) = tag(fields)?;
            fields = rest;
            let target = match name {
                b"minm" => &mut result.title,
                b"asar" => &mut result.artist,
                b"asal" => &mut result.album,
                _ => continue,
            };
            if data.len() > 4096 || target.is_some() {
                return None;
            }
            let text = std::str::from_utf8(data).ok()?;
            if text.chars().any(char::is_control) {
                return None;
            }
            *target = Some(text.to_owned());
        }
        (result != Self::default()).then_some(result)
    }
}

fn tag(bytes: &[u8]) -> Option<(&[u8; 4], &[u8], &[u8])> {
    let (name, bytes) = bytes.split_first_chunk()?;
    let (length, bytes) = bytes.split_first_chunk()?;
    let (data, rest) = bytes.split_at_checked(u32::from_be_bytes(*length) as usize)?;
    Some((name, data, rest))
}

/// A complete static cover with tightly packed, row-major RGBA8 pixels.
pub struct Cover {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub content_type: &'static str,
    pub encoded: Vec<u8>,
}

impl Cover {
    /// Reject references, MIME mismatches, malformed bodies and oversized
    /// output. No extension inference, external reads or metadata rendering.
    pub fn decode(content_type: &str, bytes: &[u8]) -> Option<Self> {
        let content_type = inline_type(content_type, bytes)?;
        let (width, height, rgba) = match content_type {
            "image/png" => png_pixels(bytes)?,
            "image/jpeg" => jpeg_pixels(bytes)?,
            _ => return None,
        };
        Some(Self {
            width,
            height,
            rgba,
            content_type,
            encoded: bytes.to_owned(),
        })
    }
}

pub(super) fn inline_type(mime: &str, bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() > MAX_IMAGE {
        return None;
    }
    if mime.eq_ignore_ascii_case("image/jpeg")
        && bytes.starts_with(&[255, 216])
        && bytes.ends_with(&[255, 217])
    {
        Some("image/jpeg")
    } else if mime.eq_ignore_ascii_case("image/png")
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && bytes.ends_with(b"IEND\xaeB\x60\x82")
    {
        Some("image/png")
    } else {
        None
    }
}

pub(super) fn rgba_len(width: u32, height: u32) -> Option<usize> {
    if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
        return None;
    }
    let len = (width * height * 4) as usize;
    (len <= MAX_RGBA).then_some(len)
}

fn png_pixels(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder =
        png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: MAX_IMAGE });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.ignore_checksums(false);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let header = decoder.read_header_info().ok()?;
    let (width, height) = (header.width, header.height);
    let len = rgba_len(width, height)?;
    let mut reader = decoder.read_info().ok()?;
    if reader.info().animation_control.is_some() || reader.output_buffer_size()? > len {
        return None;
    }
    let mut pixels = vec![0; len];
    let frame = reader.next_frame(&mut pixels).ok()?;
    reader.finish().ok()?;
    if (frame.width, frame.height) != (width, height) || frame.bit_depth != png::BitDepth::Eight {
        return None;
    }
    expand(&mut pixels, frame.color_type.samples())?;
    Some((width, height, pixels))
}

fn jpeg_pixels(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let options = DecoderOptions::new_safe()
        .set_strict_mode(true)
        .set_max_width(MAX_SIDE as usize)
        .set_max_height(MAX_SIDE as usize)
        .jpeg_set_max_scans(32)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().ok()?;
    let info = decoder.info()?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    let len = rgba_len(width, height)?;
    let channels = match decoder.output_colorspace()? {
        ColorSpace::RGBA => 4,
        ColorSpace::Luma => 1,
        _ => return None,
    };
    if decoder.output_buffer_size()? != len / 4 * channels {
        return None;
    }
    let mut pixels = vec![0; len];
    decoder.decode_into(&mut pixels).ok()?;
    expand(&mut pixels, channels)?;
    Some((width, height, pixels))
}

// Work backwards in the final allocation, never a second full pixel buffer.
fn expand(pixels: &mut [u8], channels: usize) -> Option<()> {
    if channels == 4 {
        return Some(());
    }
    for i in (0..pixels.len() / 4).rev() {
        let source = &pixels[i * channels..];
        let pixel = match channels {
            1 => [source[0], source[0], source[0], 255],
            2 => [source[0], source[0], source[0], source[1]],
            3 => [source[0], source[1], source[2], 255],
            _ => return None,
        };
        pixels[i * 4..i * 4 + 4].copy_from_slice(&pixel);
    }
    Some(())
}

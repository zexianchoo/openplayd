//! The built-in player and the reference-style host registry are different
//! backends. Factory identifiers never become command-line or pipeline text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Decoder {
    #[default]
    Automatic,
    Software,
    VideoToolbox,
    V4l2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rgb {
    #[default]
    Default,
    Full,
    Disabled,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Color {
    /// Correct H.264 input matrix metadata, independent of the RGB range.
    pub bt709: bool,
    pub rgb: Rgb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Parser,
    Decoder,
    Converter,
    VideoSink,
    AudioSink,
}

/// A host with a component registry may override the local factories. These
/// are single, trusted factory IDs, not descriptions of pipelines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Factories {
    pub parser: &'static str,
    pub decoder: Decoder,
    pub converter: Option<&'static str>,
    pub video: &'static str,
    pub audio: Option<&'static str>,
}

impl Default for Factories {
    fn default() -> Self {
        Self {
            parser: "h264parse",
            decoder: Decoder::Automatic,
            converter: None,
            video: "autovideosink",
            audio: Some("autoaudiosink"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Yuv420p,
    Rgb24,
    Rgba,
}

/// Observations from the selected backend, not a copy of the requested plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Negotiated {
    pub decoder: Decoder,
    pub format: PixelFormat,
    pub full_rgb: bool,
    pub bt709: bool,
}

/// Dropping a handle must release the component, including partially opened
/// sinks. A failed negotiation returns no handles to the caller.
pub trait Registry {
    type Handle;
    fn open(&mut self, stage: Stage, factory: &'static str) -> Option<Self::Handle>;
    fn negotiate(
        &mut self,
        handles: &mut [Self::Handle],
        color: Color,
    ) -> Result<Negotiated, Stage>;
}

pub struct Pipeline<H> {
    pub handles: Vec<H>,
    pub actual: Negotiated,
}

impl Factories {
    pub fn start<R: Registry>(
        self,
        registry: &mut R,
        color: Color,
    ) -> Result<Pipeline<R::Handle>, Stage> {
        let (decoder, converter) = match self.decoder {
            Decoder::Automatic => ("decodebin", "videoconvert"),
            Decoder::Software => ("avdec_h264", "videoconvert"),
            Decoder::VideoToolbox => ("vtdec_hw", "videoconvert"),
            Decoder::V4l2 => ("v4l2h264dec", "v4l2convert"),
        };
        let mut handles = Vec::with_capacity(5);
        for (stage, name) in [
            (Stage::Parser, Some(self.parser)),
            (Stage::Decoder, Some(decoder)),
            (Stage::Converter, Some(self.converter.unwrap_or(converter))),
            (Stage::VideoSink, Some(self.video)),
            (Stage::AudioSink, self.audio),
        ] {
            let Some(name) = name else { continue };
            if name.is_empty()
                || name.len() > 64
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            {
                return Err(stage);
            }
            handles.push(registry.open(stage, name).ok_or(stage)?);
        }
        let actual = registry.negotiate(&mut handles, color)?;
        if actual.decoder == Decoder::Automatic
            || (self.decoder != Decoder::Automatic && self.decoder != actual.decoder)
        {
            return Err(Stage::Decoder);
        }
        if (color.bt709 && !actual.bt709)
            || (actual.full_rgb && actual.format == PixelFormat::Yuv420p)
            || (color.rgb != Rgb::Default && (color.rgb == Rgb::Full) != actual.full_rgb)
        {
            return Err(Stage::Converter);
        }
        Ok(Pipeline { handles, actual })
    }
}

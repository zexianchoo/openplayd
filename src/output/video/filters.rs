//! Filters contain only closed choices and checked dimensions. Never accept
//! filter text, device names or commands from the sender.
#[cfg(feature = "mirroring")]
use super::Profile;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rotation {
    #[default]
    None,
    Clockwise,
    HalfTurn,
    CounterClockwise,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Transform {
    pub horizontal: bool,
    pub vertical: bool,
    pub rotation: Rotation,
    /// Centre crop rather than fitting with bars.
    pub crop: bool,
}

#[cfg(feature = "mirroring")]
impl Profile {
    /// Mirror uses this once in ffplay. Direct uses it once before the raw
    /// picture pipe. The final RGB conversion, if requested, is player-side.
    pub(crate) fn geometry(self) -> String {
        let target = self.target();
        let (w, h) = (target.width, target.height);
        let transform = target.transform;
        let mut chain = String::new();
        if transform.horizontal {
            chain.push_str("hflip,");
        }
        if transform.vertical {
            chain.push_str("vflip,");
        }
        chain.push_str(match transform.rotation {
            Rotation::None => "",
            Rotation::Clockwise => "transpose=clock,",
            Rotation::HalfTurn => "hflip,vflip,",
            Rotation::CounterClockwise => "transpose=cclock,",
        });
        if transform.crop {
            // Crop before scaling to avoid an oversized intermediate canvas
            // for very tall or narrow inputs. DAR includes pixel aspect ratio.
            chain.push_str(&format!(
                "crop='min(iw,ih*{w}/{h}/sar)':'min(ih,iw*sar*{h}/{w})',scale={w}:{h},"
            ));
        } else {
            chain.push_str(&format!("scale='max(2,trunc(min({w},{h}*dar)/2)*2)':'max(2,trunc(min({h},{w}/dar)/2)*2)',pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,"));
        }
        chain.push_str("setsar=1,format=yuv420p");
        chain
    }

    /// The raw direct pipe has no color tags. Apply metadata at the
    /// presentation boundary so both routes have identical semantics.
    pub(crate) fn color_filter(self) -> &'static str {
        use super::renderer::Rgb;
        let color = self.target().color;
        match (color.bt709, color.rgb) {
            (true, Rgb::Full) => {
                // The RGB matrix is no longer YUV. Select the input matrix
                // for conversion, then tag the primaries and transfer separately.
                "scale=in_color_matrix=bt709:out_range=full,format=rgb24,setparams=color_primaries=bt709:color_trc=bt709,"
            }
            (true, _) => "setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709,",
            (false, Rgb::Full) => "scale=out_range=full,format=rgb24,",
            (false, _) => "",
        }
    }

    /// Shift on the sample timeline after resampling, independently for
    /// every decoder generation, not each time a queue drains.
    #[cfg(feature = "direct")]
    pub(crate) fn audio_filter(self, rate: u64) -> String {
        let delay = self.target().delay_ms;
        let samples = (u64::from(delay.unsigned_abs()) * rate + 500) / 1000;
        match delay.cmp(&0) {
            std::cmp::Ordering::Equal => String::new(),
            std::cmp::Ordering::Greater => format!(",adelay={samples}S:all=1"),
            std::cmp::Ordering::Less => {
                format!(",atrim=start_sample={samples},asetpts=PTS-STARTPTS")
            }
        }
    }
}

#[cfg(all(test, feature = "direct"))]
mod tests {
    use super::*;
    use crate::output::video::{Capabilities, Route};
    use std::{
        io::Write,
        process::{Command, Stdio},
    };

    fn convert(args: &[&str], input: &[u8]) -> Vec<u8> {
        let mut child = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-threads",
                "1",
                "-filter_threads",
                "1",
            ])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        output.stdout
    }

    #[test]
    fn corner_order_before_rotation_and_bars_or_crop() {
        let mut target = Profile::DIRECT.target();
        target.width = 16;
        target.height = 16;
        target.transform.horizontal = true;
        target.transform.rotation = Rotation::Clockwise;
        let mut input = vec![128; 16 * 8 * 3 / 2];
        for y in 0..8 {
            for x in 0..16 {
                input[y * 16 + x] = [32, 88, 144, 210][(y / 4) * 2 + x / 8];
            }
        }
        for crop in [false, true] {
            target.transform.crop = crop;
            let filter = target
                .resolve(Route::Direct, Capabilities::PLAYER)
                .unwrap()
                .geometry();
            let out = convert(
                &[
                    "-f", "rawvideo", "-pix_fmt", "yuv420p", "-s", "16x8", "-i", "-", "-vf",
                    &filter, "-f", "rawvideo", "-",
                ],
                &input,
            );
            assert_eq!(out.len(), 16 * 16 * 3 / 2);
            for (x, y, expected) in [(5, 2, 210), (10, 2, 88), (5, 13, 144), (10, 13, 32)] {
                assert!(
                    out[y * 16 + x].abs_diff(expected) <= 4,
                    "{x},{y}: {}",
                    out[y * 16 + x]
                );
            }
            assert_eq!(out[0], if crop { 210 } else { 16 });
        }
    }

    #[test]
    fn forced_software_decodes_ten_bars_with_separate_color_and_range_controls() {
        use crate::output::video::renderer::{Decoder, Rgb};
        let mut picture = vec![128u8; 16 * 16 * 3 / 2];
        for row in picture[..256].chunks_mut(16) {
            row[..8].fill(16);
            row[8..].fill(235);
        }
        let encoded = convert(
            &[
                "-f", "rawvideo", "-pix_fmt", "yuv420p", "-s", "16x16", "-r", "30", "-i", "-",
                "-c:v", "libx264", "-threads", "1", "-qp", "0", "-f", "h264", "-",
            ],
            &picture.repeat(10),
        );
        // Exercise the two actual FFmpeg pipes together. One picture and
        // one marker at the start of every 1470-sample stereo block, anchored
        // to zero on both routes. Neither stream ever reaches a device.
        let mut child = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "quiet",
                "-threads",
                "1",
                "-filter_threads",
                "1",
                "-f",
                "h264",
                "-framerate",
                "30",
                "-c:v",
                "h264",
                "-i",
                "pipe:0",
                "-f",
                "lavfi",
                "-i",
                r"aevalsrc=if(eq(mod(n\,1470)\,0)\,0.5\,0):s=44100:d=0.4",
                "-map",
                "0:v:0",
                "-pix_fmt",
                "yuv420p",
                "-threads",
                "1",
                "-f",
                "rawvideo",
                "pipe:1",
                "-map",
                "1:a:0",
                "-ac",
                "2",
                "-af",
                "atrim=end_sample=14700",
                "-f",
                "s16le",
                "pipe:2",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&encoded).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout.len(), 10 * picture.len());
        assert_eq!(output.stderr.len(), 10 * 1470 * 4);
        for (index, (bar, pcm)) in output
            .stdout
            .chunks_exact(picture.len())
            .zip(output.stderr.as_chunks::<{ 1470 * 4 }>().0)
            .enumerate()
        {
            assert_eq!(bar, picture.as_slice());
            assert!(i16::from_le_bytes([pcm[0], pcm[1]]) > 10_000);
            assert!(pcm[4..].iter().all(|&b| b == 0));
            assert_eq!(
                index as u64 * 1_000_000 / 30,
                index as u64 * 1470 * 1_000_000 / 44100
            );
        }
        for (correct, full) in [(false, false), (true, false), (true, true)] {
            let mut target = Profile::MIRROR.target();
            target.decoder = Decoder::Software;
            target.color.bt709 = correct;
            target.color.rgb = if full { Rgb::Full } else { Rgb::Disabled };
            let profile = target.resolve(Route::Mirror, Capabilities::PLAYER).unwrap();
            let filter = format!("{}showinfo", profile.color_filter());
            let mut child = Command::new("ffmpeg")
                .args([
                    "-nostdin",
                    "-hide_banner",
                    "-threads",
                    "1",
                    "-filter_threads",
                    "1",
                    "-f",
                    "h264",
                    "-c:v",
                    "h264",
                    "-i",
                    "-",
                    "-vf",
                    &filter,
                    "-f",
                    "rawvideo",
                    "-",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(&encoded).unwrap();
            let result = child.wait_with_output().unwrap();
            assert!(result.status.success());
            let report = String::from_utf8_lossy(&result.stderr);
            assert!(report.contains("h264 (native)"));
            if correct {
                assert!(report.contains("bt709"));
            }
            if full {
                assert_eq!(result.stdout.len(), 10 * 16 * 16 * 3);
                for row in result.stdout.as_chunks::<48>().0 {
                    assert!(row[..24].iter().all(|&c| c <= 2));
                    assert!(row[24..].iter().all(|&c| c >= 253));
                }
            } else {
                assert_eq!(result.stdout, picture.repeat(10));
            }
        }
    }

    #[test]
    fn signed_offset_on_each_fresh_sample_timeline() {
        for delay in [-40, 0, 40] {
            let mut target = Profile::DIRECT.target();
            target.delay_ms = delay;
            let profile = target.resolve(Route::Direct, Capabilities::PLAYER).unwrap();
            let filter = format!(
                "aresample=44100:async=1:first_pts=0{}",
                profile.audio_filter(44100)
            );
            let mut input = vec![0; 8820 * 4];
            input[4410 * 4 + 1] = 100;
            for _generation in 0..2 {
                let output = convert(
                    &[
                        "-f", "s16le", "-ar", "44100", "-ac", "2", "-i", "-", "-af", &filter, "-f",
                        "s16le", "-",
                    ],
                    &input,
                );
                assert_eq!(
                    output.as_chunks::<4>().0.iter().position(|p| p[1] == 100),
                    Some((4410 + i32::from(delay) * 441 / 10) as usize)
                );
            }
        }
    }
}

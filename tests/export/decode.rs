//! Independent decoder check. Only generated pictures and a sine signal.
use super::*;
use std::process::Command;
fn run(files: &Files, tool: &str, args: &[&str]) -> String {
    let result = Command::new(tool)
        .current_dir(&files.0)
        .args(["-v", "error"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success() && result.stderr.is_empty(),
        "{tool} failed"
    );
    String::from_utf8(result.stdout).unwrap()
}
fn payload<'a>(bytes: &'a [u8], kind: &[u8; 4]) -> &'a [u8] {
    let i = bytes.windows(4).rposition(|v| v == kind).unwrap();
    let size = u32::from_be_bytes(bytes[i - 4..i].try_into().unwrap()) as usize;
    &bytes[i + 4..i + size - 4]
}
#[test]
#[ignore = "manual: needs ffmpeg with libx264 and ffprobe"]
fn two_seconds_decode_to_eof() {
    for video in [true, false] {
        let files = Files::new();
        let mut args = vec![
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=44100:duration=2",
        ];
        if video {
            args.extend([
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=128x96:rate=30:duration=2",
                "-c:v",
                "libx264",
                "-threads:v",
                "1",
                "-bf",
                "0",
                "-video_track_timescale",
                "90000",
                "-c:a",
                "aac",
            ])
        } else {
            args.extend(["-c:a", "alac", "-sample_fmt", "s16p"])
        }
        args.extend(["-ac", "2", "source.mp4"]);
        run(&files, "ffmpeg", &args);
        let bytes = fs::read(files.0.join("source.mp4")).unwrap();
        let mut recorder = Recorder::new(
            if video { Source::OwnedMirror(9) } else { AUDIO },
            &files.0,
            "clip",
            Limits::default(),
        )
        .unwrap();
        let format = if video {
            Format {
                video: Some(Video {
                    codec: Codec::H264,
                    width: 128,
                    height: 96,
                    config: payload(&bytes, b"avcC"),
                }),
                audio: Some(Audio::Aac),
            }
        } else {
            Format {
                video: None,
                audio: Some(Audio::Alac(
                    payload(&bytes, b"alac")[4..].try_into().unwrap(),
                )),
            }
        };
        recorder.configure(9, format).unwrap();
        let packets = run(
            &files,
            "ffprobe",
            &[
                "-show_entries",
                "packet=codec_type,duration,size,pos,flags",
                "-of",
                "compact=p=0:nk=1",
                "source.mp4",
            ],
        );
        for line in packets
            .lines()
            .filter(|s| s.starts_with("video|") || s.starts_with("audio|"))
        {
            let f: Vec<_> = line.split('|').collect();
            let ticks = f[1].parse().unwrap();
            let size: usize = f[2].parse().unwrap();
            let pos: usize = f[3].parse().unwrap();
            let sample = &bytes[pos..pos + size];
            if f[0] == "video" {
                recorder
                    .video(9, ticks, f[4].starts_with('K'), sample)
                    .unwrap()
            } else {
                recorder.audio(9, ticks, sample).unwrap()
            }
        }
        recorder.finish().unwrap();
        let name = if video {
            "clip.1.h264.mp4"
        } else {
            "clip.1.alac.mp4"
        };
        let info = run(
            &files,
            "ffprobe",
            &[
                "-count_frames",
                "-show_entries",
                "stream=codec_name,duration,nb_read_frames",
                "-of",
                "csv=p=0",
                name,
            ],
        );
        assert_eq!(info.lines().count(), if video { 2 } else { 1 });
        assert!(info.contains(if video { "aac," } else { "alac," }));
        if video {
            assert!(info.contains("h264,2.000000,60"), "{info}")
        }
        for line in info.lines() {
            let duration: f64 = line.split(',').nth(1).unwrap().parse().unwrap();
            assert!((duration - 2.0).abs() < 0.05, "{info}");
        }
        run(
            &files,
            "ffmpeg",
            &[
                "-nostdin", "-xerror", "-i", name, "-map", "0", "-f", "null", "-",
            ],
        );
    }
}

use super::*;
#[test]
fn rotate_only_at_format_and_parameter_boundaries() {
    let dir = Files::new();
    let mut audio = Dump::new(
        AUDIO,
        &dir.0,
        "audiodump",
        DumpKind::Audio,
        Some(3),
        Limits::default(),
    )
    .unwrap();
    for (format, first) in [(Encoding::Aac, 1), (Encoding::Alac, 6)] {
        for i in first..first + 5 {
            audio.packet(9, format, &[i]).unwrap()
        }
    }
    audio.finish().unwrap();
    assert_eq!(dir.read("audiodump.1.aac"), [1, 2, 3]);
    assert_eq!(dir.read("audiodump.2.alac"), [6, 7, 8]);
    let mut all = vec![];
    for count in [Some(4), None] {
        let mut video = Dump::new(
            Source::OwnedMirror(1),
            &dir.0,
            "videodump",
            DumpKind::H264,
            count,
            Limits::default(),
        )
        .unwrap();
        for group in 1..=2 {
            for nal in [0x67, 0x68, 0x65, 1, 2, 3] {
                let unit = [0, 0, 0, 1, nal, group];
                if count.is_none() {
                    all.extend(unit)
                }
                video.nal(1, &unit).unwrap()
            }
        }
        video.finish().unwrap();
    }
    assert_eq!(dir.read("videodump.h264"), all);
    assert_eq!(dir.read("videodump.1.h264"), all[..24]);
    assert_eq!(dir.read("videodump.2.h264"), all[36..60]);
    assert_eq!(dir.count(), 5);
}
#[test]
fn failed_second_file_is_discarded() {
    let dir = Files::new();
    assert!(
        Dump::new(
            AUDIO,
            &dir.0,
            "a",
            DumpKind::Audio,
            Some(0),
            Limits::default()
        )
        .is_err()
    );
    let mut writer = Dump::new(
        AUDIO,
        &dir.0,
        "a",
        DumpKind::Audio,
        None,
        Limits { bytes: 5, files: 2 },
    )
    .unwrap();
    assert_eq!(writer.packet(8, Encoding::Aac, &[3]), Err(Error::Stale));
    writer.packet(9, Encoding::Unknown, &[1, 2]).unwrap();
    writer.packet(9, Encoding::Alac, &[3, 4]).unwrap();
    assert_eq!(writer.packet(9, Encoding::Alac, &[5, 6]), Err(Error::Limit));
    assert_eq!(writer.finish(), Err(Error::Stopped));
    assert_eq!(dir.count(), 1);
    assert_eq!(dir.read("a.1.aud"), [1, 2]);
}

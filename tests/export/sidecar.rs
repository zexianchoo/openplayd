use super::*;
// One transparent RGBA pixel encoded with zlib.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 11, 73, 68, 65, 84, 120, 156, 99, 96, 0, 2, 0, 0, 5, 0, 1,
    122, 94, 171, 63, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];
fn track(title: &str) -> Track<'_> {
    Track {
        title: Some(title),
        artist: Some("Artist"),
        album: None,
        cover: None,
    }
}
#[test]
fn asynchronous_writer_replaces_pending_and_expires() {
    let dir = Files::new();
    let plan = Snapshots::new(&dir.0, Some("art"), Some("text"), None, Limits::default()).unwrap();
    let mut writer = plan.writer(AUDIO).unwrap();
    writer.present(track("One")).unwrap();
    writer.present(Track::default()).unwrap();
    writer.present(track("Two")).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while fs::read(dir.0.join("text")).ok().as_deref() != Some(b"Title: Two\nArtist: Artist\n") {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    writer.finish().unwrap();
    assert_eq!(dir.count(), 0)
}
#[test]
fn snapshots_are_independent_private_and_expire() {
    for mask in 1..8 {
        let files = Files::new();
        let config = Snapshots::new(
            &files.0,
            (mask & 1 != 0).then_some("art"),
            (mask & 2 != 0).then_some("text"),
            (mask & 4 != 0).then_some(Dacp::File("control".into())),
            Limits::default(),
        )
        .unwrap();
        assert!(config.start(Source::Unauthorized).is_err());
        let mut active = config.start(AUDIO).unwrap();
        let first = Track {
            cover: Some(Cover {
                width: 1,
                height: 1,
                encoded: PNG,
            }),
            ..track("One")
        };
        active.track(9, 1, first).unwrap();
        active.control(9, "AB12", "1234").unwrap();
        if mask & 1 != 0 {
            assert_eq!(files.read("art"), PNG)
        }
        if mask & 2 != 0 {
            assert_eq!(files.read("text"), b"Title: One\nArtist: Artist\n")
        }
        if mask & 4 != 0 {
            assert_eq!(files.read("control"), b"AB12\n1234\n")
        }
        assert_eq!(files.count(), (mask as u32).count_ones() as usize);
        active.track(9, 2, track("Two")).unwrap();
        assert!(!files.0.join("art").exists());
        assert_eq!(active.track(9, 1, track("old")), Err(Error::Stale));
        if mask & 2 != 0 {
            assert_eq!(files.read("text"), b"Title: Two\nArtist: Artist\n")
        }
        active.finish().unwrap();
        assert_eq!(files.count(), 0)
    }
}
#[test]
fn invalid_updates_clear_stale_data_without_clobber() {
    let files = Files::new();
    let config = Snapshots::new(
        &files.0,
        Some("art"),
        Some("text"),
        Some(Dacp::File("control".into())),
        Limits::default(),
    )
    .unwrap();
    let mut active = config.start(AUDIO).unwrap();
    for (a, b) in [
        ("AB\nCD", "123"),
        ("AB", "1\r2"),
        ("0123456789ABCDEF0", "123"),
        ("AB", "12345678901"),
    ] {
        active.control(9, "AB", "12").unwrap();
        assert_eq!(active.control(9, a, b), Err(Error::Invalid));
        assert_eq!(files.count(), 0)
    }
    active
        .track(
            9,
            1,
            Track {
                cover: Some(Cover {
                    width: 1,
                    height: 1,
                    encoded: PNG,
                }),
                ..track("Good")
            },
        )
        .unwrap();
    let too_large = vec![0; 4 * 1024 * 1024 + 1];
    let title = "x".repeat(4097);
    let bad = Track {
        cover: Some(Cover {
            width: 1,
            height: 1,
            encoded: &too_large,
        }),
        ..track(&title)
    };
    assert!(active.track(9, 2, bad).is_err());
    assert_eq!(files.count(), 0);
    active.control(9, "AB", "1").unwrap();
    fs::remove_file(files.0.join("control")).unwrap();
    fs::write(files.0.join("unrelated"), b"safe").unwrap();
    symlink("unrelated", files.0.join("control")).unwrap();
    assert_eq!(active.control(9, "CD", "2"), Err(Error::Cleanup));
    assert_eq!(fs::read(files.0.join("unrelated")).unwrap(), b"safe");
    assert_eq!(files.count(), 2);
}

use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const BIN: &str = env!("CARGO_BIN_EXE_openplayd");
const VOD: &str = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:1\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXTINF:1.041667,\nb.ts\n#EXTINF:0.958333,\na.ts\n#EXT-X-ENDLIST\n";

struct Files(PathBuf);
impl Files {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = env::temp_dir().join(format!(
            "openplayd-hls-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("vod")).unwrap();
        let files = Self(root);
        files.put("a.ts", packet(1));
        files.put("b.ts", packet(2));
        files
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join("vod").join(name)
    }
    fn put(&self, name: &str, data: impl AsRef<[u8]>) {
        fs::write(self.path(name), data).unwrap();
    }
    fn run(&self, text: &str) -> Output {
        self.put("list.m3u8", text);
        Command::new(BIN)
            .current_dir(self.path(""))
            .args(["--hls", "list.m3u8"])
            .output()
            .unwrap()
    }
}
impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn packet(marker: u8) -> [u8; 188] {
    let mut data = [marker; 188];
    data[..4].copy_from_slice(&[0x47, 0x1f, 0xff, 0x10]);
    data
}
fn rejected(result: Output) {
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(!result.stderr.is_empty());
    assert!(!String::from_utf8_lossy(&result.stderr).contains("list.m3u8"));
}

#[test]
fn finite_vod_emits_only_ordered_packets() {
    let files = Files::new();
    let result = files.run(VOD);
    assert!(result.status.success(), "{:?}", result.stderr);
    assert!(result.stderr.is_empty());
    assert_eq!(result.stdout, [packet(2), packet(1)].concat());
    let repeat = files.run(&VOD.replace("a.ts", "b.ts"));
    assert_eq!(repeat.stdout, [packet(2), packet(2)].concat());
}

#[test]
fn exclusive_mode_rejects_unsupported_and_protected_manifests_before_output() {
    let files = Files::new();
    files.put("list.m3u8", VOD);
    for args in [vec!["--hls"], vec!["--hls", "list.m3u8", "--advertise"]] {
        rejected(
            Command::new(BIN)
                .current_dir(files.path(""))
                .args(args)
                .output()
                .unwrap(),
        );
    }
    for uri in [
        "../a.ts",
        "https://invalid.test/a.ts",
        "a.ts?q",
        "a\\b.ts",
        "/a.ts",
        "file:a.ts",
    ] {
        rejected(files.run(&VOD.replace("a.ts", uri)));
    }
    for tag in [
        "#EXT-X-KEY:METHOD=AES-128,URI=\"missing\"",
        "#EXT-X-BYTERANGE:188",
        "#EXT-X-DISCONTINUITY",
        "#EXT-X-MAP:URI=\"init.mp4\"",
    ] {
        rejected(files.run(&VOD.replace("#EXTINF:0", &format!("{tag}\n#EXTINF:0"))));
    }
    rejected(files.run(&VOD.replace("#EXT-X-ENDLIST", "")));
    rejected(files.run(&VOD.replace("MEDIA-SEQUENCE:0", "MEDIA-SEQUENCE:-1")));
    rejected(files.run(&format!("{VOD}{}", "\n".repeat(65536))));
}

#[test]
fn bounded_regular_clear_segments_only() {
    let files = Files::new();
    let mut scrambled = packet(2);
    scrambled[3] |= 0x80;
    for data in [
        vec![],
        vec![0; 188],
        vec![0x47; 187],
        [packet(1), scrambled].concat(),
        packet(1).repeat(5578),
    ] {
        files.put("b.ts", data);
        rejected(files.run(VOD));
    }
    fs::remove_file(files.path("b.ts")).unwrap();
    fs::create_dir(files.path("b.ts")).unwrap();
    rejected(files.run(VOD));
    fs::remove_dir(files.path("b.ts")).unwrap();
    files.put("b.ts", packet(2));
    fs::remove_file(files.path("a.ts")).unwrap();
    let missing = files.run(VOD);
    assert!(!missing.status.success());
    assert_eq!(missing.stdout, packet(2));
}

#[cfg(unix)]
#[test]
fn never_follows_playlist_or_segment_symlinks() {
    use std::os::unix::fs::symlink;
    let files = Files::new();
    files.put("../outside.ts", packet(9));
    fs::remove_file(files.path("b.ts")).unwrap();
    symlink("../outside.ts", files.path("b.ts")).unwrap();
    rejected(files.run(VOD));
    files.put("../outside.m3u8", VOD.replace("b.ts", "a.ts"));
    symlink("../outside.m3u8", files.path("alias")).unwrap();
    rejected(
        Command::new(BIN)
            .arg("--hls")
            .arg(files.path("alias"))
            .output()
            .unwrap(),
    );
}

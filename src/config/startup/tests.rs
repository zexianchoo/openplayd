use super::*;
use std::env;
use std::fs;

#[test]
fn source_precedence_and_typed_settings() {
    let home = env::temp_dir().join(format!("startup-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    fs::create_dir(home.join(".config")).unwrap();
    let paths = [
        home.join("env"),
        home.join(".uxplayrc"),
        home.join(".config/uxplayrc"),
    ];
    let sources = Sources {
        home: Some(home.clone()),
        variable: Some(paths[0].clone()),
    };
    let parse = |args: &[&str]| Startup::parse(args.iter().map(OsString::from), &sources);
    for (i, path) in paths.iter().enumerate() {
        fs::write(
            path,
            format!("\n  # comment\n n \"File {i}\"\nallow one\nrestrict\np 8000\n"),
        )
        .unwrap();
    }
    let explicit = paths[2].to_str().unwrap();
    let got = parse(&["-rc", explicit, "-rc", "ignored"]).unwrap();
    assert_eq!(got.settings.identity.name, "File 2");
    let got = parse(&[
        "-n",
        "override name",
        "-nh",
        "-m",
        "-allow",
        "two",
        "-p",
        "udp",
        "9000,9010",
        "-ble",
    ])
    .unwrap();
    assert_eq!(got.beacon, Some(home.join(".uxplay.ble")));
    let mut typed = Settings::default();
    typed.identity.name = "override name".into();
    typed.identity.append_hostname = false;
    typed.identity.device = Device::Random;
    typed.ports.set(Transport::Both, &[8000]).unwrap();
    typed.ports.set(Transport::Udp, &[9000, 9010]).unwrap();
    typed.admission.allow("one").unwrap();
    typed.admission.allow("two").unwrap();
    typed.admission.restrict = true;
    let a = typed.resolve(None, None, || Ok([0; 6])).unwrap();
    let b = got.settings.resolve(None, None, || Ok([0; 6])).unwrap();
    assert!(a.ports() == b.ports());
    assert_eq!(a.identity().name(), b.identity().name());
    for sender in ["one", "two", "three"] {
        assert_eq!(
            a.admission().permits_attempt(sender),
            b.admission().permits_attempt(sender)
        );
    }
    for (i, path) in paths.iter().enumerate() {
        assert_eq!(
            parse(&[]).unwrap().settings.identity.name,
            format!("File {i}")
        );
        fs::remove_file(path).unwrap();
        assert!(parse(&["-rc", path.to_str().unwrap()]).is_err());
    }
    assert_eq!(parse(&[]).unwrap().settings.identity.name, "UxPlay");
    fs::create_dir(&paths[0]).unwrap();
    assert!(parse(&[]).is_err());
    fs::remove_dir(&paths[0]).unwrap();
    for bad in [
        "n \"unterminated".into(),
        "n missing quotes".into(),
        "-n name".into(),
        "rc nested".into(),
        "n\nallow next".into(),
        "#".repeat(65537),
        "nh\n".repeat(257),
        "--advertise".into(),
    ] {
        fs::write(&paths[0], bad).unwrap();
        assert!(parse(&[]).is_err());
    }
    fs::remove_file(&paths[0]).unwrap();
    fs::remove_dir(home.join(".config")).unwrap();
    fs::remove_dir(home).unwrap();
}

#[test]
fn overrides_are_ordered_and_modes_do_not_leak() {
    let parse = |args: &[&str]| {
        Startup::parse(
            args.iter().map(OsString::from),
            &Sources {
                home: None,
                variable: None,
            },
        )
    };
    let got = parse(&[
        "-d",
        "-d",
        "-restrict",
        "-restrict",
        "no",
        "-pin",
        "0000",
        "-pw",
    ])
    .unwrap();
    assert!(!got.debug && !got.settings.admission.restrict);
    assert_eq!(got.settings.admission.challenge(), Challenge::Password);
    let got = parse(&["-d", "1", "-pw", "test", "-pin", "9999", "-p"]).unwrap();
    assert!(got.debug);
    assert_eq!(got.settings.admission.challenge(), Challenge::Pin);
    assert!(got.settings.ports == Ports::legacy());
    for bad in [
        &["-rc"][..],
        &["-rc", "--persistent"],
        &["-p", "65534"],
        &["-p", "udp"],
        &["-p", "1000"],
        &["-pw", "abc"],
        &["-pin", "10000"],
        &["-n", "--persistent"],
        &["-n"],
        &["-m", "0"],
        &["-ble"],
        &["-allow", "--export-owned-clear"],
        &["--", "-d"],
        &["-d", "2"],
        &["--check", "--check"],
        &["--native"],
        &["--bind", "127.0.0.1:0"],
        &["--advertise"],
        &["--mirror"],
        &["--persistent"],
        &["-restrict", "unknown"],
    ] {
        assert!(parse(bad).is_err());
    }
}

use std::{
    ffi::OsString,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
};

pub const MAX_CONNECTIONS: usize = 32;

pub enum Capabilities {
    OptionsOnly,
}

pub struct Config {
    pub endpoint: Endpoint,
    pub capabilities: Capabilities,
}

pub enum Endpoint {
    Loopback(SocketAddrV4),
    #[cfg(feature = "discovery")]
    Advertised(SocketAddr),
}

impl Config {
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self, ()> {
        let local = |port| Endpoint::Loopback(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
        let endpoint = match args.next() {
            None => local(7000),
            Some(flag) if flag == "--port" => {
                let value = args.next().ok_or(())?;
                let digits = value.to_str().ok_or(())?;
                if digits.len() > 5 || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(());
                }
                local(digits.parse().map_err(|_| ())?)
            }
            #[cfg(feature = "discovery")]
            Some(flag) if flag == "--advertise" || flag == "--bind" => {
                let second = args.next().ok_or(())?;
                let third = args.next().ok_or(())?;
                let value = if flag == "--advertise" && second == "--bind" {
                    third
                } else if flag == "--bind" && third == "--advertise" {
                    second
                } else {
                    return Err(());
                };
                Endpoint::Advertised(value.to_str().ok_or(())?.parse().map_err(|_| ())?)
            }
            Some(_) => return Err(()),
        };
        if args.next().is_some() {
            return Err(());
        }
        Ok(Self {
            endpoint,
            capabilities: Capabilities::OptionsOnly,
        })
    }
}

/// Arguments after a leading `--native`, `--mirror` or `--direct`: exactly `--bind IP:PORT`. Kept out of
/// `Config` so no probe or plain discovery invocation can select native mode.
pub fn native_address(mut args: impl Iterator<Item = OsString>) -> Result<SocketAddr, ()> {
    match (args.next(), args.next(), args.next()) {
        (Some(flag), Some(value), None) if flag == "--bind" => {
            value.to_str().ok_or(())?.parse().map_err(|_| ())
        }
        _ => Err(()),
    }
}

/// Where `--mirror` and `--direct` play sound.
#[derive(Debug, PartialEq, Eq)]
pub enum Sound {
    Off,
    /// The system's default output.
    Default,
    /// The output with exactly this name.
    Device(OsString),
}

/// As [`media_options`], after a leading `--mirror`. An optional `--direct` right
/// after the address also accepts videos by URL.
pub fn mirror_options(
    args: impl Iterator<Item = OsString>,
) -> Result<(SocketAddr, bool, Sound), ()> {
    let mut args: Vec<_> = args.collect();
    let direct = args.get(2).is_some_and(|flag| flag == "--direct");
    if direct {
        args.remove(2);
    }
    let (address, sound) = media_options(args.into_iter())?;
    Ok((address, direct, sound))
}

/// As [`native_address`], then an optional `--sound` or `--sound DEVICE`.
pub fn media_options(args: impl Iterator<Item = OsString>) -> Result<(SocketAddr, Sound), ()> {
    let mut args: Vec<_> = args.collect();
    // `--bind IP:PORT` comes first, so its value is never taken for the flag.
    let sound = match args.get(2) {
        Some(flag) if flag == "--sound" => match args.split_off(2).as_slice() {
            [_] => Sound::Default,
            [_, name] if !name.is_empty() && !name.as_encoded_bytes().starts_with(b"-") => {
                Sound::Device(name.clone())
            }
            _ => return Err(()),
        },
        _ => Sound::Off,
    };
    Ok((native_address(args.into_iter())?, sound))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Endpoint, ()> {
        Config::parse(args.iter().map(OsString::from)).map(|config| config.endpoint)
    }

    #[test]
    fn port_alone_is_always_loopback() {
        assert!(
            matches!(parse(&[]), Ok(Endpoint::Loopback(addr)) if addr.to_string() == "127.0.0.1:7000")
        );
        for port in [0, 1, 7001, 65535] {
            assert!(matches!(parse(&["--port", &port.to_string()]),
                Ok(Endpoint::Loopback(addr)) if addr == SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)));
        }
    }

    #[test]
    fn discovery_is_an_exclusive_explicit_pair() {
        let addr = "192.0.2.5:0";
        for args in [
            ["--advertise", "--bind", addr],
            ["--bind", addr, "--advertise"],
        ] {
            #[cfg(feature = "discovery")]
            assert!(
                matches!(parse(&args), Ok(Endpoint::Advertised(socket)) if socket.to_string() == addr)
            );
            #[cfg(not(feature = "discovery"))]
            assert!(parse(&args).is_err());
        }
        for args in [
            &["--bind", addr][..],
            &["--advertise", "--bind"],
            &["--advertise", "--bind", "example.invalid:0"],
            &["--advertise", "--bind", addr, "--advertise"],
            &["--advertise", "--bind", addr, "--bind", addr],
            &["--advertise", "--bind", addr, "--port", "0"],
            &["--port", "0", "--advertise", "--bind", addr],
        ] {
            assert!(parse(args).is_err());
        }
    }

    #[test]
    fn native_mode_needs_exactly_one_numeric_address() {
        let native = |args: &[&str]| native_address(args.iter().map(OsString::from));
        for addr in ["192.0.2.5:0", "[2001:db8::1]:7000"] {
            assert_eq!(native(&["--bind", addr]), Ok(addr.parse().unwrap()));
        }
        for args in [
            &[][..],
            &["--bind"],
            &["192.0.2.5:0"],
            &["--bind", "192.0.2.5"],
            &["--bind", "example.invalid:0"],
            &["--port", "7000"],
            &["--bind", "192.0.2.5:0", "--advertise"],
            &["--bind", "192.0.2.5:0", "--bind", "192.0.2.5:0"],
        ] {
            assert!(native(args).is_err());
        }
    }

    #[test]
    fn mirrored_sound_needs_its_own_flag() {
        let mirror = |args: &[&str]| mirror_options(args.iter().map(OsString::from));
        let addr = "192.0.2.5:0";
        let parsed = addr.parse().unwrap();
        assert_eq!(mirror(&["--bind", addr]), Ok((parsed, false, Sound::Off)));
        assert_eq!(
            mirror(&["--bind", addr, "--sound"]),
            Ok((parsed, false, Sound::Default))
        );
        let name = "Speakers (Realtek(R) Audio)";
        assert_eq!(
            mirror(&["--bind", addr, "--sound", name]),
            Ok((parsed, false, Sound::Device(name.into())))
        );
        for args in [
            &["--sound"][..],
            &["--bind", "--sound"],
            &["--sound", "--bind", addr],
            &["--bind", addr, "--sound", "--sound"],
            &["--bind", addr, "--sound", ""],
            &["--bind", addr, "--sound", "-1"],
            &["--bind", addr, "--sound", "Built-in", "Output"],
            &["--bind", addr, "Built-in"],
        ] {
            assert!(mirror(args).is_err());
        }
        let native = ["--bind", addr, "--sound"].map(OsString::from);
        assert!(native_address(native.into_iter()).is_err());
    }

    #[test]
    fn direct_playback_needs_its_own_flag() {
        let addr = "192.0.2.5:0";
        let parsed = addr.parse().unwrap();
        let mirror = |args: &[&str]| mirror_options(args.iter().map(OsString::from));
        let direct = |args: &[&str]| media_options(args.iter().map(OsString::from));
        assert_eq!(
            mirror(&["--bind", addr, "--direct", "--sound"]),
            Ok((parsed, true, Sound::Default))
        );
        assert_eq!(
            mirror(&["--bind", addr, "--direct"]),
            Ok((parsed, true, Sound::Off))
        );
        assert_eq!(
            direct(&["--bind", addr, "--sound", "Desk"]),
            Ok((parsed, Sound::Device("Desk".into())))
        );
        for args in [
            &["--bind", addr, "--direct", "--direct"][..],
            &["--bind", addr, "--sound", "--direct"],
            &["--bind", addr, "--sound", "Desk", "--direct"],
            &["--direct", "--bind", addr],
        ] {
            assert!(mirror(args).is_err());
        }
        assert!(direct(&["--bind", addr, "--direct"]).is_err());
    }

    #[test]
    fn probe_and_plain_discovery_never_imply_native_mode() {
        for args in [
            &["--native"][..],
            &["--native", "--bind", "192.0.2.5:0"],
            &["--bind", "192.0.2.5:0", "--native"],
            &["--advertise", "--bind", "192.0.2.5:0", "--native"],
            &["--port", "0", "--native"],
            &["--mirror", "--bind", "192.0.2.5:0"],
            &["--bind", "192.0.2.5:0", "--mirror"],
            &["--direct", "--bind", "192.0.2.5:0"],
            &["--bind", "192.0.2.5:0", "--direct"],
        ] {
            assert!(parse(args).is_err());
        }
    }

    #[test]
    fn rejects_ambiguous_or_unsupported_arguments() {
        for args in [
            &["--port"][..],
            &["--port", ""],
            &["--port", "+1"],
            &["--port", "-1"],
            &["--port", "65536"],
            &["--port", "000001"],
            &["--port", "1234 "],
            &["--port", "0", "--port", "1"],
            &["-p", "1234"],
            &["--bind", "0.0.0.0"],
            &["--advertise"],
        ] {
            assert!(parse(args).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn non_unicode_input_is_an_error() {
        use std::os::unix::ffi::OsStringExt;
        let args = [OsString::from("--port"), OsString::from_vec(vec![0xff])];
        assert!(Config::parse(args.into_iter()).is_err());
    }
}

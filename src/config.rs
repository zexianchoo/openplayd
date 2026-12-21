use std::{
    ffi::OsString,
    net::{Ipv4Addr, SocketAddrV4},
};

pub const MAX_CONNECTIONS: usize = 32;

pub enum Capabilities {
    OptionsOnly,
}

pub struct Config {
    port: u16,
    pub capabilities: Capabilities,
}

impl Config {
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self, ()> {
        let port = match args.next() {
            None => 7000,
            Some(flag) if flag == "--port" => {
                let value = args.next().ok_or(())?;
                let digits = value.to_str().ok_or(())?;
                if args.next().is_some()
                    || digits.len() > 5
                    || !digits.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(());
                }
                digits.parse().map_err(|_| ())?
            }
            Some(_) => return Err(()),
        };
        Ok(Self {
            port,
            capabilities: Capabilities::OptionsOnly,
        })
    }

    pub fn address(&self) -> SocketAddrV4 {
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<SocketAddrV4, ()> {
        Config::parse(args.iter().map(OsString::from)).map(|config| config.address())
    }

    #[test]
    fn only_the_port_can_change() {
        assert_eq!(parse(&[]).unwrap().to_string(), "127.0.0.1:7000");
        for port in [0, 1, 7001, 65535] {
            assert_eq!(
                parse(&["--port", &port.to_string()]),
                Ok(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
            );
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

//! Explicit --receiver mode. Keep file search and invocation syntax out of
//! the public library. Its validated policies own the effective behavior.
mod simulation;
mod source;
#[cfg(test)]
mod tests;
use self::source::Sources;
use super::{Capabilities, Config, Endpoint};
use crate::diagnostics::{self, Event};
use openplayd::access::{Challenge, Device, Discovery, Error, Ports, Settings, Transport};
use std::{
    ffi::OsString,
    net::{Ipv4Addr, SocketAddrV4},
    path::PathBuf,
    process::ExitCode,
};

#[derive(Debug)]
enum Invalid {
    File,
    Option,
    Policy(Error),
    Unavailable,
    Simulation,
}
impl From<Error> for Invalid {
    fn from(value: Error) -> Self {
        Self::Policy(value)
    }
}
impl Invalid {
    fn message(&self) -> &'static str {
        match self {
            Self::File => "cannot read receiver configuration",
            Self::Policy(Error::Password) => "invalid password option",
            Self::Policy(Error::Pin) => "invalid PIN option",
            Self::Policy(Error::Ports) => "invalid port plan",
            Self::Policy(Error::Identity) => "invalid receiver identity",
            Self::Policy(Error::Filter) => "invalid device filter",
            Self::Unavailable => "receiver policy requires an unavailable provider",
            Self::Simulation => "receiver simulation failed",
            _ => "invalid receiver option",
        }
    }
}

#[derive(Default, PartialEq, Eq)]
enum Action {
    #[default]
    Run,
    Check,
    Simulate,
}

#[derive(Default)]
struct Startup {
    action: Action,
    settings: Settings,
    debug: bool,
    beacon: Option<PathBuf>,
}

fn valid_word(s: &str) -> bool {
    (1..=4096).contains(&s.len()) && !s.chars().any(char::is_control)
}

fn decimal(s: &str) -> Option<u16> {
    if s.len() > 5 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

impl Startup {
    fn parse(args: impl Iterator<Item = OsString>, sources: &Sources) -> Result<Self, Invalid> {
        let mut words = Vec::new();
        for arg in args {
            let word = arg.into_string().map_err(|_| Invalid::Option)?;
            if !valid_word(&word) || words.len() >= 769 {
                return Err(Invalid::Option);
            }
            words.push(word);
        }
        let words: Vec<_> = words.iter().map(String::as_str).collect();
        let mut startup = Self::default();
        let mut rest = match words.as_slice() {
            ["--check", tail @ ..] => {
                startup.action = Action::Check;
                tail
            }
            ["--simulate-discovery", tail @ ..] => {
                startup.action = Action::Simulate;
                tail
            }
            other => other,
        };
        let mut explicit = None;
        let mut options = Vec::new();
        let mut count = 0;
        // Split before interpreting any option. An option-like word never
        // consumes another flag as its value or crosses a mode boundary.
        while let Some((key, tail)) = rest.split_first() {
            count += 1;
            let key = key.strip_prefix('-').ok_or(Invalid::Option)?;
            let end = tail
                .iter()
                .position(|w| w.starts_with('-'))
                .unwrap_or(tail.len());
            if count > 256 || end > 2 || key.starts_with('-') {
                return Err(Invalid::Option);
            }
            let (values, next) = tail.split_at(end);
            if key == "rc" {
                let [file] = values else {
                    return Err(Invalid::File);
                };
                explicit.get_or_insert(*file);
            } else {
                options.push((key, values));
            }
            rest = next;
        }
        let text = sources.load(explicit)?;
        for line in text.lines() {
            let words = source::line(line)?;
            if let Some((key, values)) = words.split_first() {
                count += 1;
                if count > 256 {
                    return Err(Invalid::Option);
                }
                startup.apply(key, values, sources)?;
            }
        }
        for (key, values) in options {
            startup.apply(key, values, sources)?;
        }
        Ok(startup)
    }

    fn apply(&mut self, key: &str, values: &[&str], sources: &Sources) -> Result<(), Invalid> {
        let s = &mut self.settings;
        match (key, values) {
            ("n", [name]) => {
                if name.len() > 50 || name.trim().is_empty() {
                    return Err(Error::Identity.into());
                }
                s.identity.name = (*name).into();
            }
            ("nh", []) => s.identity.append_hostname = false,
            ("m", []) => s.identity.device = Device::Random,
            ("m", [id]) => s.identity.device = Device::Fixed(id.parse()?),
            ("p", []) => s.ports = Ports::legacy(),
            ("p", values) => {
                let (transport, list) = match values {
                    ["tcp", list] => (Transport::Tcp, list),
                    ["udp", list] => (Transport::Udp, list),
                    [list] => (Transport::Both, list),
                    _ => return Err(Error::Ports.into()),
                };
                let ports = list
                    .split(',')
                    .take(4)
                    .map(decimal)
                    .collect::<Option<Vec<_>>>()
                    .ok_or(Error::Ports)?;
                s.ports.set(transport, &ports)?;
            }
            ("allow", [id]) => s.admission.allow(id)?,
            ("block", [id]) => s.admission.block(id)?,
            ("restrict", [] | ["yes"]) => s.admission.restrict = true,
            ("restrict", ["no"]) => s.admission.restrict = false,
            ("pin", []) => s.admission.pin(None)?,
            ("pin", [pin]) if pin.len() <= 4 => {
                s.admission.pin(Some(decimal(pin).ok_or(Error::Pin)?))?
            }
            ("pin", _) => return Err(Error::Pin.into()),
            ("pw", []) => s.admission.password(None)?,
            ("pw", [secret]) => s.admission.password(Some(secret))?,
            ("pw", _) => return Err(Error::Password.into()),
            ("d", []) => self.debug = !self.debug,
            ("d", ["1"]) => self.debug = true,
            ("ble", args) if self.beacon.is_none() => {
                self.beacon = Some(match args {
                    [] => sources
                        .home
                        .as_ref()
                        .ok_or(Invalid::File)?
                        .join(".uxplay.ble"),
                    [path] => PathBuf::from(*path),
                    _ => return Err(Invalid::Option),
                });
                s.discovery = Discovery::WithBeacon;
            }
            _ => return Err(Invalid::Option),
        }
        Ok(())
    }
}

fn resolve(mut startup: Startup) -> Result<Option<Config>, Invalid> {
    let host = if startup.settings.identity.append_hostname {
        #[cfg(unix)]
        let host = nix::unistd::gethostname().ok();
        #[cfg(not(unix))]
        let host = std::env::var_os("COMPUTERNAME");
        host.and_then(|s| s.into_string().ok())
    } else {
        None
    };
    if startup.action == Action::Simulate && startup.beacon.is_none() {
        startup.settings.discovery = Discovery::DnsSd;
    }
    // There is no usable hardware address on this loopback-only scope.
    let resolved = startup.settings.resolve(host.as_deref(), None, || {
        let mut bytes = [0; 6];
        getrandom::fill(&mut bytes).map_err(|_| Error::Identity)?;
        Ok(bytes)
    })?;
    if startup.debug {
        eprintln!("openplayd: receiver debug enabled");
    }
    match startup.action {
        Action::Check => Ok(None),
        Action::Simulate => {
            simulation::run(resolved, startup.beacon).map_err(|_| Invalid::Simulation)?;
            Ok(None)
        }
        Action::Run => {
            // Never treat a configured authentication policy as a probe grant.
            if startup.beacon.is_some()
                || resolved.admission().challenge() != Challenge::None
                || resolved.admission().filtered()
            {
                return Err(Invalid::Unavailable);
            }
            // No media routes in this mode, only the shared control listener.
            Ok(Some(Config {
                endpoint: Endpoint::Loopback(SocketAddrV4::new(
                    Ipv4Addr::LOCALHOST,
                    resolved.ports().tcp()[1],
                )),
                capabilities: Capabilities::OptionsOnly,
            }))
        }
    }
}

fn log(event: Event) {
    match event {
        Event::Listening(_) => eprintln!("openplayd: receiver listening on loopback"),
        other => diagnostics::stderr(other),
    }
}

pub fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    let mut args = args.peekable();
    if let Some(flag @ ("-h" | "--help" | "-v" | "--version")) =
        args.peek().and_then(|a| a.to_str())
    {
        let help = matches!(flag, "-h" | "--help");
        if args.nth(1).is_some() {
            eprintln!("openplayd: invalid receiver option");
            return ExitCode::FAILURE;
        }
        return if diagnostics::information(help).is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    match Startup::parse(args, &Sources::system()).and_then(resolve) {
        Ok(None) => ExitCode::SUCCESS,
        Ok(Some(config)) => match crate::run(config, None, log) {
            Ok(()) => ExitCode::SUCCESS,
            Err(event) => {
                log(event);
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("openplayd: {}", e.message());
            ExitCode::FAILURE
        }
    }
}

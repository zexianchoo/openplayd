use super::{
    Admission, Bindings, Challenge, DeviceId, Error, Identity, IdentityPolicy, Ports, Role,
};
use std::collections::BTreeMap;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Discovery {
    #[default]
    Off,
    DnsSd,
    /// Also request an external beacon. Only DNS-SD unavailability permits fallback.
    WithBeacon,
}

#[derive(Default)]
pub struct Settings {
    pub identity: IdentityPolicy,
    pub ports: Ports,
    pub admission: Admission,
    pub discovery: Discovery,
}

pub struct Resolved {
    identity: Identity,
    ports: Ports,
    admission: Admission,
    discovery: Discovery,
}

impl Settings {
    /// Resolve once before binding. All inputs come from the caller.
    pub fn resolve(
        self,
        hostname: Option<&str>,
        interface: Option<DeviceId>,
        random: impl FnOnce() -> Result<[u8; 6], Error>,
    ) -> Result<Resolved, Error> {
        Ok(Resolved {
            identity: self.identity.resolve(hostname, interface, random)?,
            ports: self.ports,
            admission: self.admission,
            discovery: self.discovery,
        })
    }
}

/// A single service on the explicitly selected registrar's interface.
pub struct Service {
    pub kind: &'static str,
    pub instance: String,
    pub port: u16,
    pub txt: BTreeMap<&'static str, String>,
}

/// Returned guards must withdraw their own resource on Drop, independently of
/// this adapter. Never silently rename a conflicting record. Return Collision
/// for that case and Discovery only for unavailable DNS-SD.
pub trait Registrar {
    type Registration;
    type Beacon;
    fn register(&mut self, service: Service) -> Result<Self::Registration, Error>;
    fn handoff(&mut self, port: u16) -> Result<Self::Beacon, Error>;
}

impl Resolved {
    pub fn identity(&self) -> &Identity {
        &self.identity
    }
    pub fn ports(&self) -> Ports {
        self.ports
    }
    pub fn admission(&self) -> &Admission {
        &self.admission
    }

    fn records(&self, port: u16, features: u64) -> [Service; 2] {
        let id = self.identity.device_id();
        let name = self.identity.name();
        let features = format!("0x{:X},0x{:X}", features as u32, features >> 32);
        let challenge = self.admission.challenge();
        let flags = match challenge {
            Challenge::None => "0x0",
            Challenge::Pin => "0x208",
            Challenge::Password => "0x80",
        };
        [
            Service {
                kind: "_raop._tcp",
                instance: format!("{}@{name}", id.compact()),
                port,
                txt: BTreeMap::from([
                    ("ft", features.clone()),
                    ("sf", flags.into()),
                    ("pw", (challenge == Challenge::Password).to_string()),
                ]),
            },
            Service {
                kind: "_airplay._tcp",
                instance: name.to_owned(),
                port,
                txt: BTreeMap::from([
                    ("deviceid", id.colon()),
                    ("features", features),
                    ("flags", flags.into()),
                ]),
            },
        ]
    }

    /// Bind first, then request discovery. Supply only effective route bits.
    /// The binder and registrar must target the same explicitly selected scope.
    pub fn start<L, R: Registrar>(
        self,
        binder: impl FnMut(Role, u16) -> Result<(u16, L), Error>,
        registrar: &mut R,
        features: u64,
    ) -> Result<Active<L, R>, Error> {
        let bindings = self.ports.bind(binder)?;
        let port = bindings.control.port();
        let beacon = if self.discovery == Discovery::WithBeacon {
            Some(registrar.handoff(port)?)
        } else {
            None
        };
        let registrations = if self.discovery == Discovery::Off {
            None
        } else {
            let [raop, airplay] = self.records(port, features);
            let both = registrar
                .register(raop)
                .and_then(|first| registrar.register(airplay).map(|second| [first, second]));
            match both {
                Ok(pair) => Some(pair),
                Err(Error::Discovery) if beacon.is_some() => None,
                Err(e) => return Err(e),
            }
        };
        Ok(Active {
            registrations,
            _beacon: beacon,
            bindings,
            settings: self,
        })
    }
}

/// Drop order matters: stop publishing before releasing the endpoints.
pub struct Active<L, R: Registrar> {
    registrations: Option<[R::Registration; 2]>,
    _beacon: Option<R::Beacon>,
    bindings: Bindings<L>,
    settings: Resolved,
}

impl<L, R: Registrar> Active<L, R> {
    pub fn identity(&self) -> &Identity {
        self.settings.identity()
    }
    pub fn admission(&self) -> &Admission {
        self.settings.admission()
    }
    pub fn bindings(&self) -> &Bindings<L> {
        &self.bindings
    }
    pub fn dns_sd_available(&self) -> bool {
        self.registrations.is_some()
    }
    /// Consume the owner so a lost receiver provider cannot resume serving.
    pub fn require_provider(self, available: bool) -> Result<Self, Error> {
        if available {
            Ok(self)
        } else {
            Err(Error::Discovery)
        }
    }
}

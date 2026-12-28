use super::Error;

/// Zero triples mean dynamic allocation. TCP slot three has no listener.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Ports {
    tcp: [u16; 3],
    udp: [u16; 3],
}

#[derive(Clone, Copy)]
pub enum Transport {
    Tcp,
    Udp,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Mirror,
    Control,
    Timing,
    AudioControl,
    AudioData,
}

impl Role {
    pub fn is_tcp(self) -> bool {
        matches!(self, Self::Mirror | Self::Control)
    }
}

/// A provider-owned socket or lease. Dropping it must release the bind.
pub struct Endpoint<L> {
    port: u16,
    pub lease: L,
}

impl<L> Endpoint<L> {
    pub fn port(&self) -> u16 {
        self.port
    }
}

pub struct Bindings<L> {
    pub mirror: Endpoint<L>,
    pub control: Endpoint<L>,
    pub timing: Endpoint<L>,
    pub audio_control: Endpoint<L>,
    pub audio_data: Endpoint<L>,
}

impl Ports {
    pub fn legacy() -> Self {
        Self {
            tcp: [7100, 7000, 7001],
            udp: [7011, 6001, 6000],
        }
    }
    pub fn tcp(self) -> [u16; 3] {
        self.tcp
    }
    pub fn udp(self) -> [u16; 3] {
        self.udp
    }

    /// Apply one override atomically. Expand after the last supplied port.
    pub fn set(&mut self, transport: Transport, values: &[u16]) -> Result<(), Error> {
        if !(1..=3).contains(&values.len()) {
            return Err(Error::Ports);
        }
        let mut triple = [0_u16; 3];
        triple[..values.len()].copy_from_slice(values);
        for i in values.len()..3 {
            triple[i] = triple[i - 1].checked_add(1).ok_or(Error::Ports)?;
        }
        for (i, port) in triple.iter().enumerate() {
            if *port < 1024 || triple[..i].contains(port) {
                return Err(Error::Ports);
            }
        }
        if !matches!(transport, Transport::Udp) {
            self.tcp = triple;
        }
        if !matches!(transport, Transport::Tcp) {
            self.udp = triple;
        }
        Ok(())
    }

    /// Bind in reference role order. The provider returns the actual port
    /// and its live lease. A failure drops just this attempt's leases.
    pub fn bind<L>(
        self,
        mut binder: impl FnMut(Role, u16) -> Result<(u16, L), Error>,
    ) -> Result<Bindings<L>, Error> {
        let mut bind = |role, requested| {
            let (port, lease) = binder(role, requested)?;
            if port == 0 || (requested != 0 && requested != port) {
                return Err(Error::Bind);
            }
            Ok(Endpoint { port, lease })
        };
        let mirror = bind(Role::Mirror, self.tcp[0])?;
        let control = bind(Role::Control, self.tcp[1])?;
        if control.port == mirror.port {
            return Err(Error::Bind);
        }
        let timing = bind(Role::Timing, self.udp[0])?;
        let audio_control = bind(Role::AudioControl, self.udp[1])?;
        let audio_data = bind(Role::AudioData, self.udp[2])?;
        if timing.port == audio_control.port
            || [timing.port, audio_control.port].contains(&audio_data.port)
        {
            return Err(Error::Bind);
        }
        Ok(Bindings {
            mirror,
            control,
            timing,
            audio_control,
            audio_data,
        })
    }
}

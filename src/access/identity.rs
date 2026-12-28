use super::Error;
use std::str::FromStr;

/// A public receiver ID. Not a credential or proof of sender identity.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeviceId(pub [u8; 6]);

impl FromStr for DeviceId {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self, Error> {
        if text.len() != 17 {
            return Err(Error::Identity);
        }
        let mut octets = [0; 6];
        let mut parts = text.split(':');
        for octet in &mut octets {
            let part = parts.next().ok_or(Error::Identity)?;
            if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Error::Identity);
            }
            *octet = u8::from_str_radix(part, 16).map_err(|_| Error::Identity)?;
        }
        Ok(Self(octets))
    }
}

impl DeviceId {
    pub fn colon(self) -> String {
        let [a, b, c, d, e, f] = self.0;
        format!("{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X}")
    }
    pub fn compact(self) -> String {
        self.colon().replace(':', "")
    }
}

#[derive(Clone, Copy)]
pub enum Device {
    InterfaceOrRandom,
    Random,
    Fixed(DeviceId),
}

#[derive(Clone)]
pub struct IdentityPolicy {
    pub name: String,
    pub append_hostname: bool,
    pub device: Device,
}

impl Default for IdentityPolicy {
    fn default() -> Self {
        Self {
            name: "UxPlay".into(),
            append_hostname: true,
            device: Device::InterfaceOrRandom,
        }
    }
}

/// Use the same resolved value for control and both service records.
pub struct Identity {
    name: String,
    device: DeviceId,
}

impl Identity {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn device_id(&self) -> DeviceId {
        self.device
    }
}

// Leave 13 bytes of the DNS-SD label for the compact ID and '@'.
fn check_label(text: &str) -> Result<(), Error> {
    if text.len() > 50 || text.trim().is_empty() || text.chars().any(char::is_control) {
        return Err(Error::Identity);
    }
    Ok(())
}

impl IdentityPolicy {
    pub fn resolve(
        &self,
        hostname: Option<&str>,
        interface: Option<DeviceId>,
        random: impl FnOnce() -> Result<[u8; 6], Error>,
    ) -> Result<Identity, Error> {
        check_label(&self.name)?;
        let mut name = self.name.clone();
        if self.append_hostname {
            let host = hostname.ok_or(Error::Identity)?;
            check_label(host)?;
            name.push('@');
            name.push_str(host);
            check_label(&name)?;
        }
        let device = match (self.device, interface) {
            (Device::Fixed(id), _) | (Device::InterfaceOrRandom, Some(id)) => id,
            _ => {
                let mut bytes = random()?;
                bytes[0] = (bytes[0] | 2) & !1;
                DeviceId(bytes)
            }
        };
        Ok(Identity { name, device })
    }
}

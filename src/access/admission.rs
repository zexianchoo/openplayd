use super::Error;
use std::time::Duration;

/// Extra challenge, not a substitute for authenticated transport.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Challenge {
    #[default]
    None,
    Pin,
    Password,
}

/// A trusted provider attempt, consumed on success or failure. Proofs must be
/// bound to this very connection. The claimed device ID is only a filter.
/// No method before commit may enroll, grant a session or start media.
pub trait Connection {
    type Proof;
    type Grant;
    fn device_id(&self) -> &str;
    /// Monotonic clock shared with provider deadlines.
    fn now(&self) -> Duration;
    /// Fresh proof of existing trust. Only an unknown peer gives Ok(None).
    /// Failed, revoked and unavailable verification must return Err.
    fn verify(&mut self, deadline: Duration) -> Result<Option<Self::Proof>, Error>;
    /// Verify the selected challenge through the provider, including peer
    /// authentication. Unsupported mechanisms must fail closed.
    fn prove(
        &mut self,
        kind: Challenge,
        secret: &str,
        deadline: Duration,
    ) -> Result<Self::Proof, Error>;
    /// Recheck deadline, owner and revocation atomically with acceptance.
    /// Only enroll on request and only through the configured trust provider.
    fn commit(
        self,
        proof: Self::Proof,
        enroll: bool,
        deadline: Duration,
    ) -> Result<Self::Grant, Error>;
}

/// One bounded receiver policy. Intentionally neither Debug nor serializable.
#[derive(Default)]
pub struct Admission {
    allowed: Vec<String>,
    blocked: Vec<String>,
    pub restrict: bool,
    challenge: Challenge,
    fixed: Option<String>,
}

fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len()) && !id.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn add(list: &mut Vec<String>, id: &str) -> Result<(), Error> {
    if !valid_id(id) || list.len() >= 64 {
        return Err(Error::Filter);
    }
    list.push(id.to_owned());
    Ok(())
}

impl Admission {
    pub fn allow(&mut self, id: &str) -> Result<(), Error> {
        add(&mut self.allowed, id)
    }
    pub fn block(&mut self, id: &str) -> Result<(), Error> {
        add(&mut self.blocked, id)
    }
    pub fn filtered(&self) -> bool {
        self.restrict || !self.blocked.is_empty()
    }
    /// Passing this check never grants access.
    pub fn permits_attempt(&self, id: &str) -> bool {
        valid_id(id)
            && !self.blocked.iter().any(|s| s == id)
            && (!self.restrict || self.allowed.iter().any(|s| s == id))
    }
    pub fn challenge(&self) -> Challenge {
        self.challenge
    }
    pub fn pin(&mut self, value: Option<u16>) -> Result<(), Error> {
        if value.is_some_and(|n| n > 9999) {
            return Err(Error::Pin);
        }
        self.fixed = value.map(|n| format!("{n:04}"));
        self.challenge = Challenge::Pin;
        Ok(())
    }
    pub fn password(&mut self, value: Option<&str>) -> Result<(), Error> {
        if value.is_some_and(|s| !(4..=256).contains(&s.len()) || s.chars().any(char::is_control)) {
            return Err(Error::Password);
        }
        self.fixed = value.map(str::to_owned);
        self.challenge = Challenge::Password;
        Ok(())
    }

    /// Run once per incoming connection. Supply a uniform private code source
    /// (0..=9999) and a private operator callback, never a diagnostic logger.
    pub fn authorize<C: Connection>(
        &self,
        mut connection: C,
        draw: impl FnOnce() -> Result<u16, Error>,
        display: impl FnOnce(&str) -> Result<(), Error>,
    ) -> Result<C::Grant, Error> {
        if !self.permits_attempt(connection.device_id()) {
            return Err(Error::Denied);
        }
        let start = connection.now();
        let deadline = start
            .checked_add(Duration::from_secs(300))
            .ok_or(Error::Expired)?;
        let check_time = |c: &C| {
            if (start..deadline).contains(&c.now()) {
                Ok(())
            } else {
                Err(Error::Expired)
            }
        };
        if self.challenge != Challenge::Password {
            let verified = connection.verify(deadline)?;
            check_time(&connection)?;
            if let Some(proof) = verified {
                return connection.commit(proof, false, deadline);
            }
            if self.challenge == Challenge::None {
                return Err(Error::Denied);
            }
        }
        let generated;
        let secret = match self.fixed.as_deref() {
            Some(secret) => secret,
            None => {
                let code = draw()?;
                if code > 9999 {
                    return Err(Error::Denied);
                }
                generated = format!("{code:04}");
                check_time(&connection)?;
                display(&generated)?;
                &generated
            }
        };
        check_time(&connection)?;
        let proof = connection.prove(self.challenge, secret, deadline)?;
        check_time(&connection)?;
        connection.commit(proof, self.challenge == Challenge::Pin, deadline)
    }
}

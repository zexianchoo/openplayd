//! Sender-supplied URLs, and which network addresses a fetch may reach.
use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
};

/// YouTube's signed segment URLs are about 1.5 KiB.
const MAX_URL: usize = 8 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
    /// Any other scheme. Never fetched, only handed back to the sender.
    Sender(String),
}

/// A checked absolute URL. `Debug` hides it, because URLs can carry tokens.
#[derive(Clone, PartialEq, Eq)]
pub struct Target {
    scheme: Scheme,
    /// Host and optional port, exactly as written.
    authority: String,
    /// Starts with `/` and includes any query.
    path: String,
}

impl fmt::Debug for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Target")
            .field("scheme", &self.scheme)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = match &self.scheme {
            Scheme::Http => "http",
            Scheme::Https => "https",
            Scheme::Sender(name) => name,
        };
        write!(f, "{scheme}://{}{}", self.authority, self.path)
    }
}

/// Splits `scheme:rest` if `text` starts with a valid scheme.
fn scheme(text: &str) -> Option<(&str, &str)> {
    let (name, rest) = text.split_once(':')?;
    let valid = name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
    valid.then_some((name, rest))
}

fn clean(text: &str) -> Option<&str> {
    let text = text.split('#').next()?;
    let allowed = |b: u8| b.is_ascii_graphic() && !matches!(b, b'\\' | b'"' | b'<' | b'>' | b'`');
    (text.len() <= MAX_URL && text.bytes().all(allowed)).then_some(text)
}

impl Target {
    pub fn parse(text: &str) -> Option<Self> {
        let (name, rest) = scheme(clean(text)?)?;
        let scheme = match name.to_ascii_lowercase().as_str() {
            "http" => Scheme::Http,
            "https" => Scheme::Https,
            "file" | "data" => return None,
            other => Scheme::Sender(other.to_owned()),
        };
        let rest = rest.strip_prefix("//")?;
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at(end);
        host_and_port(authority)?;
        let path = match path.starts_with('/') {
            true => path.to_owned(),
            false => format!("/{path}"),
        };
        Some(Self {
            scheme,
            authority: authority.to_owned(),
            path,
        })
    }

    /// Resolves a reference found in the document at this URL.
    pub fn join(&self, reference: &str) -> Option<Self> {
        let reference = clean(reference)?;
        if scheme(reference).is_some() {
            return Self::parse(reference);
        }
        if let Some(rest) = reference.strip_prefix("//") {
            let whole = self.to_string();
            let (name, _) = whole.split_once(':')?;
            return Self::parse(&format!("{name}://{rest}"));
        }
        let document = self.path.split('?').next()?;
        let path = if reference.is_empty() {
            self.path.clone()
        } else if reference.starts_with('/') {
            reference.to_owned()
        } else if reference.starts_with('?') {
            format!("{document}{reference}")
        } else {
            format!("{}/{reference}", document.rsplit_once('/')?.0)
        };
        let joined = Self {
            path: without_dots(&path),
            ..self.clone()
        };
        (joined.path.len() <= MAX_URL).then_some(joined)
    }

    pub fn scheme(&self) -> &Scheme {
        &self.scheme
    }

    /// The path without its query.
    pub fn file(&self) -> &str {
        self.path.split('?').next().unwrap_or_default()
    }

    /// Roughly the memory this takes.
    pub fn size(&self) -> usize {
        self.authority.len() + self.path.len()
    }

    /// The host, if it is written as an address.
    pub fn address(&self) -> Option<IpAddr> {
        host_and_port(&self.authority)?.0.parse().ok()
    }

    /// The host without brackets, and the port to connect to.
    pub fn socket(&self) -> Option<(&str, u16)> {
        let (host, port) = host_and_port(&self.authority)?;
        let usual = match self.scheme {
            Scheme::Http => 80,
            Scheme::Https => 443,
            Scheme::Sender(_) => return None,
        };
        Some((host, port.unwrap_or(usual)))
    }
}

/// Refuses user names, empty hosts and malformed ports.
fn host_and_port(authority: &str) -> Option<(&str, Option<u16>)> {
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, rest) = rest.split_once(']')?;
        host.parse::<Ipv6Addr>().ok()?;
        match rest.strip_prefix(':') {
            Some(port) => (host, Some(port)),
            None if rest.is_empty() => (host, None),
            None => return None,
        }
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        let valid = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_');
        if host.is_empty() || !host.bytes().all(valid) {
            return None;
        }
        (host, port)
    };
    let port = match port {
        Some(text) if text.bytes().all(|b| b.is_ascii_digit()) => {
            Some(text.parse().ok().filter(|port| *port != 0)?)
        }
        Some(_) => return None,
        None => None,
    };
    Some((host, port))
}

fn without_dots(path: &str) -> String {
    let (file, query) = match path.split_once('?') {
        Some((file, query)) => (file, Some(query)),
        None => (path, None),
    };
    let mut kept: Vec<&str> = Vec::new();
    let mut parts = file.split('/').skip(1).peekable();
    while let Some(part) = parts.next() {
        let last = parts.peek().is_none();
        match part {
            "." | ".." => {
                if part == ".." {
                    kept.pop();
                }
                if last {
                    kept.push("");
                }
            }
            _ => kept.push(part),
        }
    }
    let mut out = format!("/{}", kept.join("/"));
    if let Some(query) = query {
        out.push('?');
        out.push_str(query);
    }
    out
}

/// Which addresses may be contacted. Checked against every resolved address of
/// every request, including redirects and nested playlists.
#[derive(Clone, Debug, Default)]
pub struct Policy {
    allowed: Vec<SocketAddr>,
    sender: Option<IpAddr>,
}

impl Policy {
    /// Only addresses on the public internet.
    pub fn public() -> Self {
        Self::default()
    }

    /// Also permits these exact addresses. For tests with a local origin. No
    /// command line option reaches this.
    pub fn allowing(mut self, origins: impl IntoIterator<Item = SocketAddr>) -> Self {
        self.allowed.extend(origins);
        self
    }

    /// Encrypted HLS never inherits the paired sender's LAN exception.
    pub(super) fn for_encrypted_hls(&self) -> Self {
        Self::public().allowing(
            self.allowed
                .iter()
                .copied()
                .filter(|a| a.ip().is_loopback()),
        )
    }

    /// Check before DNS. A name resolving to a test server is not permission
    /// to use plaintext. The resolver still checks every address for both schemes.
    pub(super) fn permits_encrypted_transport(&self, target: &Target) -> bool {
        match target.scheme() {
            Scheme::Https => true,
            Scheme::Sender(_) => false,
            Scheme::Http => target.socket().is_some_and(|(host, port)| {
                host.parse::<IpAddr>().is_ok_and(|ip| {
                    ip.is_loopback() && self.allowed.contains(&SocketAddr::new(ip, port))
                })
            }),
        }
    }

    /// Also permits the paired sender's own address, which it uses for videos
    /// stored on it. Never an address of this machine.
    pub(super) fn with_sender(mut self, sender: IpAddr) -> Self {
        let sender = sender.to_canonical();
        let foreign = if_addrs::get_if_addrs()
            .is_ok_and(|all| all.iter().all(|interface| interface.ip() != sender));
        self.sender =
            (foreign && !sender.is_loopback() && !sender.is_unspecified()).then_some(sender);
        self
    }

    pub fn permits(&self, address: SocketAddr) -> bool {
        if self.allowed.contains(&address) {
            return true;
        }
        let ip = address.ip().to_canonical();
        if self.sender == Some(ip) {
            return true;
        }
        is_public(ip) && !is_neighbour(ip)
    }
}

/// Whether an address is on a network of this machine, or is its own.
fn is_neighbour(ip: IpAddr) -> bool {
    // Without the list, nothing can be ruled out, so refuse.
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return true;
    };
    interfaces
        .iter()
        .any(|interface| match (&interface.addr, ip) {
            (if_addrs::IfAddr::V4(own), IpAddr::V4(ip)) => {
                let mask = u32::from(own.netmask);
                // A point-to-point link can claim the whole internet.
                own.ip == ip || (mask >> 24 != 0 && (u32::from(own.ip) ^ u32::from(ip)) & mask == 0)
            }
            (if_addrs::IfAddr::V6(own), IpAddr::V6(ip)) => {
                let mask = u128::from(own.netmask);
                own.ip == ip
                    || (mask >> 96 != 0 && (u128::from(own.ip) ^ u128::from(ip)) & mask == 0)
            }
            _ => false,
        })
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => {
            let s = ip.segments();
            // Networks without IPv4 reach it through this prefix.
            if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                return is_public_v4(Ipv4Addr::from((u32::from(s[6]) << 16) | u32::from(s[7])));
            }
            // Global unicast, without protocol assignments, documentation and 6to4.
            s[0] & 0xe000 == 0x2000
                && !(s[0] == 0x2001 && s[1] < 0x200)
                && !(s[0] == 0x2001 && s[1] == 0xdb8)
                && s[0] != 0x2002
                && !(s[0] == 0x3fff && s[1] < 0x1000)
        }
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0
        || a == 10
        || a == 127
        || a >= 224
        || (a == 100 && b & 0xc0 == 64)
        || (a == 169 && b == 254)
        || (a == 172 && b & 0xf0 == 16)
        || (a == 192 && b == 168)
        || (a == 192 && b == 0 && matches!(c, 0 | 2))
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && b & 0xfe == 18)
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(text: &str) -> Target {
        Target::parse(text).unwrap()
    }

    #[test]
    fn urls_are_strict() {
        for (text, socket) in [
            ("http://example.test", Some(("example.test", 80))),
            (
                "HTTPS://example.test:8443/a?b=c#d",
                Some(("example.test", 8443)),
            ),
            ("https://[2001:db8::1]:9/x", Some(("2001:db8::1", 9))),
            ("mlhls://localhost/master.m3u8", None),
        ] {
            assert_eq!(target(text).socket(), socket, "{text}");
        }
        assert_eq!(target("http://h?q").to_string(), "http://h/?q");
        assert_eq!(target("http://h/a#frag").to_string(), "http://h/a");
        for text in [
            "",
            "/etc/passwd",
            "example.test/a",
            "file:///etc/passwd",
            "data:text/plain,x",
            "http:///a",
            "http://user@h/",
            "http://user:pw@h/",
            "http://h:0/",
            "http://h:70000/",
            "http://h:+80/",
            "http://h:/",
            "http://[::1/",
            "http://[::1]x/",
            "http://[fe80::1%25en0]/",
            "http://h/a b",
            "http://h/a\r\nX: y",
            "http://h\\@evil/",
            "http://h/\u{e9}",
            "1http://h/",
        ] {
            assert!(Target::parse(text).is_none(), "{text:?}");
        }
        assert!(Target::parse(&format!("http://h/{}", "a".repeat(MAX_URL))).is_none());
    }

    #[test]
    fn references_resolve_against_the_document() {
        let base = target("https://h:1/a/b/index.m3u8?token=1");
        for (reference, expected) in [
            ("c.ts", "https://h:1/a/b/c.ts"),
            ("../c.ts?x=../y", "https://h:1/a/c.ts?x=../y"),
            ("../../../../c.ts", "https://h:1/c.ts"),
            ("./d/./c.ts", "https://h:1/a/b/d/c.ts"),
            ("d/..", "https://h:1/a/b/"),
            ("/c.ts", "https://h:1/c.ts"),
            ("?t=2", "https://h:1/a/b/index.m3u8?t=2"),
            ("//other/c.ts", "https://other/c.ts"),
            ("http://x/y", "http://x/y"),
        ] {
            assert_eq!(base.join(reference).unwrap().to_string(), expected);
        }
        for reference in ["file:///etc/passwd", "a b", "//user@h/x"] {
            assert!(base.join(reference).is_none(), "{reference}");
        }
    }

    #[test]
    fn debug_output_hides_the_url() {
        let shown = format!("{:?}", target("https://secret.test/token?signature=fake"));
        assert!(!shown.contains("secret") && !shown.contains("token") && !shown.contains("fake"));
    }

    #[test]
    fn encrypted_hls_drops_sender_access_and_only_allows_http_to_numeric_fixture_sockets() {
        let sender = "192.0.2.5:7001".parse::<SocketAddr>().unwrap();
        let policy = Policy::public().with_sender(sender.ip()).allowing([
            "127.0.0.1:8000".parse().unwrap(),
            "[::1]:8001".parse().unwrap(),
            "192.0.2.6:8000".parse().unwrap(),
        ]);
        let restricted = policy.for_encrypted_hls();
        assert!(policy.permits(sender));
        assert!(!restricted.permits(sender));
        assert!(!restricted.permits("192.0.2.6:8000".parse().unwrap()));
        let allowed = |text| policy.permits_encrypted_transport(&target(text));
        assert!(allowed("https://example.test/key"));
        assert!(allowed("http://127.0.0.1:8000/key"));
        assert!(allowed("http://[::1]:8001/key"));
        assert!(!allowed("http://localhost:8000/key"));
        assert!(!allowed("http://127.0.0.1:8001/key"));
        assert!(!allowed("http://192.0.2.5:7001/key"));
        assert!(!allowed("http://192.0.2.6:8000/key"));
        assert!(!allowed("http://example.test/key"));
        assert!(!allowed("mlhls://127.0.0.1:8000/key"));
    }

    #[test]
    fn only_public_addresses_are_permitted() {
        let ip = |text: &str| is_public(text.parse::<IpAddr>().unwrap().to_canonical());
        for text in [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "127.0.0.1",
            "127.9.9.9",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "192.0.2.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "64:ff9b::a9fe:a9fe",
            "64:ff9b::7f00:1",
            "fe80::1",
            "fc00::1",
            "fd00:ec2::254",
            "ff02::1",
            "2001:db8::1",
            "2001::1",
            "2002:7f00:1::1",
        ] {
            assert!(!ip(text), "{text}");
        }
        for text in [
            "1.1.1.1",
            "172.32.0.1",
            "2606:4700::1111",
            "64:ff9b::101:101",
        ] {
            assert!(ip(text), "{text}");
        }
    }

    #[test]
    fn a_permitted_origin_is_one_exact_address() {
        let origin: SocketAddr = "127.0.0.1:8000".parse().unwrap();
        assert!(!Policy::public().permits(origin));
        let policy = Policy::public().allowing([origin]);
        assert!(policy.permits(origin));
        assert!(!policy.permits("127.0.0.1:8001".parse().unwrap()));
        assert!(!policy.permits("127.0.0.2:8000".parse().unwrap()));
        let local = Policy::public().with_sender("127.0.0.1".parse().unwrap());
        assert!(!local.permits(origin));
        for own in if_addrs::get_if_addrs().unwrap() {
            let policy = Policy::public().with_sender(own.ip());
            assert!(!policy.permits(SocketAddr::new(own.ip(), 80)));
        }
        // Reserved for documentation, so it is never this machine's own.
        let sender = Policy::public().with_sender("192.0.2.5".parse().unwrap());
        assert!(sender.permits("192.0.2.5:7001".parse().unwrap()));
        assert!(!sender.permits("192.0.2.6:7001".parse().unwrap()));
    }
}

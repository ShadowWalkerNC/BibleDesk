//! Hosted is a separate operation from the exact-IP church transport.
use super::{
    config_from_roots, negotiate_name, remaining, Connection, ConnectionKind, DeadlineTcp,
    Endpoint, Result,
};
use rustls::{pki_types::ServerName, RootCertStore, StreamOwned};
use std::{
    net::{IpAddr, TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};

const INVALID: &str =
    "Enter an HTTPS hostname with an optional port. Omit paths, credentials and IP addresses.";
const DNS: &str = "Could not resolve a public hosted address. No credentials were sent.";
const TRUST: &str = "Windows trusted roots are unavailable. No credentials were sent.";
const TLS: &str = "Could not verify the hosted certificate and hostname. No credentials were sent.";

pub(super) fn parse(url: &str) -> Result<Endpoint> {
    let authority = url.strip_prefix("https://").ok_or(INVALID)?;
    let (host, port) = match authority.split_once(':') {
        Some((host, value)) => {
            let n = value.parse::<u16>().map_err(|_| INVALID)?;
            if n == 0 || value != n.to_string() {
                return Err(INVALID.into());
            }
            (host, n)
        }
        None => (authority, 443),
    };
    let host = host.to_ascii_lowercase();
    let suffix = host.rsplit_once('.').ok_or(INVALID)?.1;
    if host.len() > 253
        || suffix.len() < 2
        || !suffix.bytes().all(|b| b.is_ascii_alphabetic())
        || matches!(
            suffix,
            "localhost" | "local" | "internal" | "onion" | "lan" | "home"
        )
        || host.split('.').any(|s| {
            s.is_empty()
                || s.len() > 63
                || s.starts_with('-')
                || s.ends_with('-')
                || !s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
    {
        return Err(INVALID.into());
    }
    Ok(Endpoint::HostedHttps { host, port })
}

// Connect to the checked address itself, never re-resolve between check and dial.
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            !v.is_private()
                && !v.is_loopback()
                && !v.is_link_local()
                && !v.is_documentation()
                && !matches!(
                    v.octets(),
                    [0 | 224..=255, ..]
                        | [100, 64..=127, ..]
                        | [192, 0, 0, _]
                        | [192, 88, 99, _]
                        | [198, 18..=19, ..]
                )
        }
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            (0x2000..=0x3fff).contains(&a)
                && a != 0x2002
                && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
                && a != 0x3fff
        }
    }
}

#[cfg(windows)]
fn roots() -> Result<RootCertStore> {
    use windows_sys::Win32::Security::Cryptography::*;
    let mut roots = RootCertStore::empty();
    let name = windows_sys::core::w!("ROOT");
    // SAFETY: open the existing machine trust store read-only. The pointer to
    // each DER buffer is borrowed only until the next enumeration call, which
    // frees the previous context. RootCertStore copies accepted trust anchors.
    unsafe {
        let store = CertOpenStore(
            CERT_STORE_PROV_SYSTEM_W,
            0,
            0,
            CERT_SYSTEM_STORE_LOCAL_MACHINE
                | CERT_STORE_OPEN_EXISTING_FLAG
                | CERT_STORE_READONLY_FLAG,
            name.cast(),
        );
        if store.is_null() {
            return Err(TRUST.into());
        }
        let mut cert = std::ptr::null_mut();
        loop {
            cert = CertEnumCertificatesInStore(store, cert);
            if cert.is_null() {
                break;
            }
            let c = &*cert;
            if !c.pbCertEncoded.is_null() && c.cbCertEncoded > 0 {
                let der = std::slice::from_raw_parts(c.pbCertEncoded, c.cbCertEncoded as usize);
                let _ = roots.add(der.into());
            }
        }
        CertCloseStore(store, 0);
    }
    if roots.is_empty() {
        return Err(TRUST.into());
    }
    Ok(roots)
}

#[cfg(not(windows))]
fn roots() -> Result<RootCertStore> {
    Err(TRUST.into())
}

pub(super) fn connect(host: &str, port: u16, deadline: Instant) -> Result<Connection> {
    let name = ServerName::try_from(host.to_owned()).map_err(|_| INVALID)?;
    if !matches!(name, ServerName::DnsName(_)) {
        return Err(INVALID.into());
    }
    let config = config_from_roots(roots()?)?;
    let fqdn = format!("{host}.");
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let addresses = (fqdn.as_str(), port)
            .to_socket_addrs()
            .map(|a| a.take(32).collect::<Vec<_>>());
        let _ = tx.send(addresses);
    });
    let addresses = rx
        .recv_timeout(remaining(deadline).map_err(|_| DNS)?)
        .map_err(|_| DNS)?
        .map_err(|_| DNS)?;
    if addresses.is_empty() || addresses.iter().any(|addr| !public(addr.ip())) {
        return Err(DNS.into());
    }
    let socket = addresses
        .iter()
        .find_map(|addr| {
            let timeout = remaining(deadline).ok()?.min(Duration::from_secs(3));
            TcpStream::connect_timeout(addr, timeout).ok()
        })
        .ok_or("Hosted server unavailable. No credentials were sent.")?;
    let mut io = DeadlineTcp { socket, deadline };
    let client = negotiate_name(&mut io, config, name, TLS)?;
    Ok(Connection(ConnectionKind::Secure(StreamOwned::new(
        client, io,
    ))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn hosted_machine_trust_store_is_available_read_only() {
        assert!(!roots().unwrap().is_empty());
    }
    #[test]
    fn hosted_origin_policy() {
        for bad in [
            "http://reader.example",
            "https://localhost",
            "https://api.localhost",
            "https://localhost:443",
            "https://a.local",
            "https://8.8.8.8",
            "https://[::1]",
            "https://127.1",
            "https://reader.example/",
            "https://reader.example?x",
            "https://reader.example#x",
            "https://reader.example:0",
            "https://reader.example:00443",
            "https://reader.example:65536",
            "https://a@reader.example",
            "https://-bad.example",
            "https://reader..example",
            "https://reader.example\r\nX:1",
            "https://reader.example.",
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
        let ep = parse("https://Reader.Example:443").unwrap();
        assert_eq!(ep.origin(), "https://reader.example");
        assert!(ep.hosted_mode() && ep.secure_mode() && !ep.private_mode());
        assert_eq!(
            parse("https://reader.example:8443").unwrap().authority(),
            "reader.example:8443"
        );
    }
    #[test]
    fn hosted_resolved_scope() {
        for ip in [
            "0.0.0.0",
            "127.0.0.2",
            "10.0.0.1",
            "169.254.1.1",
            "192.168.1.1",
            "172.31.0.1",
            "100.64.0.2",
            "192.0.2.1",
            "224.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "fe80::1",
            "fc00::1",
            "2001:db8::1",
        ] {
            assert!(!public(ip.parse().unwrap()));
        }
        assert!(public("1.1.1.1".parse().unwrap()));
        assert!(public("2606:4700:4700::1111".parse().unwrap()));
    }
}

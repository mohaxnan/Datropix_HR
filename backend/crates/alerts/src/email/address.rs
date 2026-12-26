//! Rule E9: where the worker may connect. The company types a host name; the name is resolved and
//! EVERY address it gives must be a public unicast address, on save and again at every connect (a
//! name can be changed to point inside our network after it was saved). The worker then connects to
//! the checked address itself (never resolving the name a second time) and verifies the TLS
//! certificate against the name.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use super::MailPolicy;

/// SMTP ports a company server may use (25 relay, 465 implicit TLS, 587 submission, 2525 the common
/// alternative). The table CHECK repeats them.
pub const ALLOWED_PORTS: [u16; 4] = [25, 465, 587, 2525];

/// The longest wait for a name lookup.
pub const RESOLVE_TIMEOUT: Duration = Duration::from_secs(5);

/// Why a host is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressRefusal {
    /// The name (or one of its addresses) points at a loopback, private, link-local, CGNAT, metadata
    /// or other non-public address: `FORBIDDEN_ADDRESS`.
    Forbidden,
    /// The name does not resolve (or not in time): `UNRESOLVABLE`.
    Unresolvable,
}

impl AddressRefusal {
    pub const fn code(self) -> &'static str {
        match self {
            AddressRefusal::Forbidden => "FORBIDDEN_ADDRESS",
            AddressRefusal::Unresolvable => "UNRESOLVABLE",
        }
    }
}

pub fn port_allowed(port: i64) -> bool {
    u16::try_from(port).is_ok_and(|port| ALLOWED_PORTS.contains(&port))
}

/// A DNS name of letters, digits and hyphens (labels of 1–63, 253 in all), or an IP literal. No
/// port, no scheme, no spaces: the port is its own field.
pub fn host_is_well_formed(host: &str) -> bool {
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// True when the worker must never connect to `ip`.
pub fn is_forbidden(ip: IpAddr, policy: MailPolicy) -> bool {
    match ip {
        IpAddr::V4(v4) => v4_forbidden(v4, policy),
        IpAddr::V6(v6) => {
            // An IPv4 address written as IPv6 (mapped, or the NAT64 well-known prefix) is judged as IPv4.
            if let Some(v4) = v6.to_ipv4_mapped() {
                return v4_forbidden(v4, policy);
            }
            let segments = v6.segments();
            if segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                let [a, b] = segments[6].to_be_bytes();
                let [c, d] = segments[7].to_be_bytes();
                return v4_forbidden(Ipv4Addr::new(a, b, c, d), policy);
            }
            // 6to4 (2002::/16) carries an IPv4 address in its next 32 bits: judged as that address too.
            if segments[0] == 0x2002 {
                let [a, b] = segments[1].to_be_bytes();
                let [c, d] = segments[2].to_be_bytes();
                if v4_forbidden(Ipv4Addr::new(a, b, c, d), policy) {
                    return true;
                }
            }
            v6_forbidden(v6, policy)
        }
    }
}

fn v4_forbidden(ip: Ipv4Addr, policy: MailPolicy) -> bool {
    let [a, b, ..] = ip.octets();
    let local_catcher = ip.is_loopback() || ip.is_private();
    if local_catcher {
        return !policy.allow_local_catcher;
    }
    ip.is_unspecified()
        || ip.is_link_local() // 169.254/16, the cloud metadata address included
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || a == 0 // "this network"
        || (a == 100 && (64..=127).contains(&b)) // CGNAT 100.64/10
        || (a == 192 && b == 0 && ip.octets()[2] == 0) // IETF protocol assignments 192.0.0/24
        || (a == 198 && (18..=19).contains(&b)) // benchmarking 198.18/15
        || a >= 240 // reserved 240/4
}

fn v6_forbidden(ip: Ipv6Addr, policy: MailPolicy) -> bool {
    let first = ip.segments()[0];
    let unique_local = (first & 0xfe00) == 0xfc00; // fc00::/7 (fd00:ec2::254 = a cloud metadata address)
    let link_local = (first & 0xffc0) == 0xfe80; // fe80::/10
    let documentation = first == 0x2001 && ip.segments()[1] == 0x0db8; // 2001:db8::/32
    if ip.is_loopback() {
        return !policy.allow_local_catcher;
    }
    if unique_local {
        // The metadata address stays refused even for the local catcher.
        return !policy.allow_local_catcher || first == 0xfd00;
    }
    ip.is_unspecified() || ip.is_multicast() || link_local || documentation
}

/// Resolves `host` and returns the address to connect to: the first one, after checking that NONE
/// of them is forbidden (a name with one public and one internal address is refused).
pub async fn resolve_checked(
    host: &str,
    port: u16,
    policy: MailPolicy,
) -> Result<SocketAddr, AddressRefusal> {
    if !host_is_well_formed(host) {
        return Err(AddressRefusal::Unresolvable);
    }
    let lookup = tokio::time::timeout(RESOLVE_TIMEOUT, tokio::net::lookup_host((host, port)))
        .await
        .map_err(|_| AddressRefusal::Unresolvable)?
        .map_err(|_| AddressRefusal::Unresolvable)?;
    let addresses: Vec<SocketAddr> = lookup.collect();
    check_all(&addresses, policy)
}

/// The first of `addresses` when none is forbidden.
pub fn check_all(
    addresses: &[SocketAddr],
    policy: MailPolicy,
) -> Result<SocketAddr, AddressRefusal> {
    let first = addresses.first().ok_or(AddressRefusal::Unresolvable)?;
    if addresses
        .iter()
        .any(|address| is_forbidden(address.ip(), policy))
    {
        return Err(AddressRefusal::Forbidden);
    }
    Ok(*first)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STRICT: MailPolicy = MailPolicy {
        allow_local_catcher: false,
    };
    const DEMO: MailPolicy = MailPolicy {
        allow_local_catcher: true,
    };

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn internal_addresses_are_forbidden() {
        for text in [
            "127.0.0.1",
            "127.8.9.10",
            "10.0.0.5",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "169.254.0.1",
            "100.64.0.1",
            "100.127.255.254",
            "0.0.0.0",
            "0.1.2.3",
            "255.255.255.255",
            "224.0.0.1",
            "192.0.0.170",
            "192.0.2.10",
            "198.18.0.1",
            "240.0.0.1",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd00:ec2::254",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::ffff:10.1.2.3",
            "64:ff9b::a9fe:a9fe",
            "2002:a9fe:a9fe::1",
            "2002:7f00:1::1",
        ] {
            assert!(is_forbidden(ip(text), STRICT), "{text}");
        }
    }

    #[test]
    fn public_addresses_are_allowed() {
        for text in [
            "8.8.8.8",
            "1.1.1.1",
            "100.63.255.255",
            "100.128.0.1",
            "172.32.0.1",
            "2a00:1450:4001:80b::201a",
            "::ffff:8.8.8.8",
        ] {
            assert!(!is_forbidden(ip(text), STRICT), "{text}");
        }
    }

    #[test]
    fn the_local_catcher_opens_loopback_and_private_only() {
        for text in ["127.0.0.1", "10.0.0.5", "192.168.1.1", "::1", "fc00::1"] {
            assert!(!is_forbidden(ip(text), DEMO), "{text}");
        }
        for text in ["169.254.169.254", "fd00:ec2::254", "100.64.0.1", "0.0.0.0"] {
            assert!(is_forbidden(ip(text), DEMO), "{text}");
        }
    }

    #[test]
    fn one_internal_address_refuses_the_whole_name() {
        let public: SocketAddr = "8.8.8.8:587".parse().unwrap();
        let internal: SocketAddr = "10.0.0.1:587".parse().unwrap();
        assert_eq!(check_all(&[public], STRICT), Ok(public));
        assert_eq!(
            check_all(&[public, internal], STRICT),
            Err(AddressRefusal::Forbidden)
        );
        assert_eq!(check_all(&[], STRICT), Err(AddressRefusal::Unresolvable));
    }

    #[tokio::test]
    async fn names_are_checked_after_resolution() {
        // `localhost` resolves without a network (hosts file): loopback only.
        assert_eq!(
            resolve_checked("localhost", 587, STRICT).await,
            Err(AddressRefusal::Forbidden)
        );
        assert_eq!(
            resolve_checked("127.0.0.1", 587, STRICT).await,
            Err(AddressRefusal::Forbidden)
        );
        assert_eq!(
            resolve_checked("169.254.169.254", 25, STRICT).await,
            Err(AddressRefusal::Forbidden)
        );
        assert_eq!(
            resolve_checked("::1", 25, STRICT).await,
            Err(AddressRefusal::Forbidden)
        );
        assert!(resolve_checked("localhost", 2525, DEMO).await.is_ok());
        assert_eq!(
            resolve_checked("bad host", 25, STRICT).await,
            Err(AddressRefusal::Unresolvable)
        );
    }

    #[test]
    fn ports_and_host_shapes() {
        for port in [25, 465, 587, 2525] {
            assert!(port_allowed(port));
        }
        for port in [0, 22, 80, 1025, 8025, 70_000, -1] {
            assert!(!port_allowed(port));
        }
        for host in [
            "smtp.example.com",
            "mail-1.example.sa",
            "203.0.113.9",
            "::1",
        ] {
            assert!(host_is_well_formed(host), "{host}");
        }
        for host in [
            "",
            "smtp.example.com:587",
            "http://x",
            "a b",
            "-x.com",
            "x..com",
        ] {
            assert!(!host_is_well_formed(host), "{host}");
        }
    }
}

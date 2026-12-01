use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Where an IP address lives, from the point of view of a home network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpScope {
    /// `0.0.0.0` or `::`.
    Unspecified,
    /// This computer talking to itself.
    Loopback,
    /// Multicast or broadcast: addresses that are not one device.
    Multicast,
    /// A private address inside a home or office network (including link-local).
    Lan,
    /// Anything else: a public address on the internet.
    Internet,
}

/// Classifies an address. IPv4-mapped IPv6 addresses are classified as their IPv4 form.
pub fn ip_scope(ip: IpAddr) -> IpScope {
    match ip {
        IpAddr::V4(v4) => v4_scope(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4_scope(v4),
            None => v6_scope(v6),
        },
    }
}

fn v4_scope(ip: Ipv4Addr) -> IpScope {
    if ip.is_unspecified() {
        IpScope::Unspecified
    } else if ip.is_loopback() {
        IpScope::Loopback
    } else if ip.is_multicast() || ip.is_broadcast() {
        IpScope::Multicast
    } else if ip.is_private() || ip.is_link_local() {
        IpScope::Lan
    } else {
        IpScope::Internet
    }
}

fn v6_scope(ip: Ipv6Addr) -> IpScope {
    if ip.is_unspecified() {
        IpScope::Unspecified
    } else if ip.is_loopback() {
        IpScope::Loopback
    } else if ip.is_multicast() {
        IpScope::Multicast
    } else if ip.is_unique_local() || ip.is_unicast_link_local() {
        IpScope::Lan
    } else {
        IpScope::Internet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(text: &str) -> IpScope {
        ip_scope(text.parse().expect("valid test address"))
    }

    #[test]
    fn classifies_ipv4() {
        assert_eq!(scope("0.0.0.0"), IpScope::Unspecified);
        assert_eq!(scope("127.0.0.1"), IpScope::Loopback);
        assert_eq!(scope("224.0.0.251"), IpScope::Multicast);
        assert_eq!(scope("255.255.255.255"), IpScope::Multicast);
        assert_eq!(scope("192.168.1.10"), IpScope::Lan);
        assert_eq!(scope("10.1.2.3"), IpScope::Lan);
        assert_eq!(scope("172.16.0.1"), IpScope::Lan);
        assert_eq!(scope("172.32.0.1"), IpScope::Internet);
        assert_eq!(scope("169.254.10.10"), IpScope::Lan);
        assert_eq!(scope("8.8.8.8"), IpScope::Internet);
        assert_eq!(scope("100.64.0.1"), IpScope::Internet);
    }

    #[test]
    fn classifies_ipv6() {
        assert_eq!(scope("::"), IpScope::Unspecified);
        assert_eq!(scope("::1"), IpScope::Loopback);
        assert_eq!(scope("ff02::fb"), IpScope::Multicast);
        assert_eq!(scope("fe80::1"), IpScope::Lan);
        assert_eq!(scope("fd12:3456::1"), IpScope::Lan);
        assert_eq!(scope("2001:4860:4860::8888"), IpScope::Internet);
    }

    #[test]
    fn treats_ipv4_mapped_ipv6_as_ipv4() {
        assert_eq!(scope("::ffff:192.168.1.5"), IpScope::Lan);
        assert_eq!(scope("::ffff:8.8.8.8"), IpScope::Internet);
    }
}

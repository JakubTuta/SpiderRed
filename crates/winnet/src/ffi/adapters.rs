//! Network adapters via `GetAdaptersAddresses`.

use std::net::{IpAddr, Ipv6Addr};

use spiderred_core::model::MacAddress;
use spiderred_core::net_source::NetSourceError;
use windows::Win32::Foundation::ERROR_BUFFER_OVERFLOW;
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST,
    GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::AF_UNSPEC;

use super::sockaddr::ip_from_socket_address;
use super::{MAX_ATTEMPTS, aligned_buffer, os_error};

/// One adapter with the fields SpiderRed uses.
#[derive(Debug, Clone)]
pub(crate) struct Adapter {
    pub if_index: u32,
    pub if_type: u32,
    pub name: String,
    pub description: String,
    pub is_up: bool,
    pub mac: Option<MacAddress>,
    pub ips: Vec<IpAddr>,
    pub ipv4_prefix_len: Option<u8>,
    /// The IPv6 addresses of the adapter with the length of the network each is in.
    pub ipv6_prefixes: Vec<(Ipv6Addr, u8)>,
    pub gateways: Vec<IpAddr>,
    pub dns_servers: Vec<IpAddr>,
    pub ipv4_metric: u32,
    /// The adapter's address comes from a DHCP server (the router), so it can change.
    pub dhcp_enabled: bool,
}

/// `IP_ADAPTER_DHCP_ENABLED`: the adapter uses DHCP for IPv4.
const DHCP_ENABLED: u32 = 0x0004;

/// Lists all adapters, including ones that are down.
pub(crate) fn list() -> Result<Vec<Adapter>, NetSourceError> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let mut size: u32 = 16 * 1024;
    for _ in 0..MAX_ATTEMPTS {
        let mut buffer = aligned_buffer(size);
        // SAFETY: `buffer` is zeroed, 8-byte aligned and at least `size` bytes long; `size`
        // is a valid pointer. Windows writes at most `size` bytes.
        let code = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_UNSPEC.0),
                flags,
                None,
                Some(buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>()),
                &raw mut size,
            )
        };
        if code == 0 {
            // SAFETY: the call succeeded, so `buffer` holds a valid linked list that lives as
            // long as `buffer`, which outlives this call.
            return Ok(unsafe { read_list(buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>()) });
        }
        if code != ERROR_BUFFER_OVERFLOW.0 {
            return Err(os_error("GetAdaptersAddresses", code));
        }
    }
    Err(os_error("GetAdaptersAddresses", ERROR_BUFFER_OVERFLOW.0))
}

/// # Safety
///
/// `first` must be the head of a list written by a successful `GetAdaptersAddresses` call whose
/// buffer is still alive.
unsafe fn read_list(first: *const IP_ADAPTER_ADDRESSES_LH) -> Vec<Adapter> {
    let mut adapters = Vec::new();
    let mut current = first;
    while !current.is_null() {
        // SAFETY: non-null node of a live, well-formed list (function contract).
        let node = unsafe { &*current };
        // SAFETY: `node` is a node of that same list.
        adapters.push(unsafe { read_adapter(node) });
        current = node.Next.cast_const();
    }
    adapters
}

/// # Safety
///
/// `node` must belong to a live list written by `GetAdaptersAddresses`, so its internal
/// pointers are null or valid.
unsafe fn read_adapter(node: &IP_ADAPTER_ADDRESSES_LH) -> Adapter {
    let mut ips = Vec::new();
    let mut ipv4_prefix_len = None;
    let mut ipv6_prefixes = Vec::new();
    let mut unicast = node.FirstUnicastAddress;
    while !unicast.is_null() {
        // SAFETY: non-null entry of the node's unicast list (function contract).
        let entry = unsafe { &*unicast };
        // SAFETY: the socket address points into the same live buffer.
        if let Some(ip) = unsafe { ip_from_socket_address(&entry.Address) } {
            if ip.is_ipv4() && ipv4_prefix_len.is_none() {
                ipv4_prefix_len = Some(entry.OnLinkPrefixLength);
            }
            if let IpAddr::V6(v6) = ip {
                ipv6_prefixes.push((v6, entry.OnLinkPrefixLength));
            }
            ips.push(ip);
        }
        unicast = entry.Next;
    }

    let mut gateways = Vec::new();
    let mut gateway = node.FirstGatewayAddress;
    while !gateway.is_null() {
        // SAFETY: non-null entry of the node's gateway list (function contract).
        let entry = unsafe { &*gateway };
        // SAFETY: the socket address points into the same live buffer.
        if let Some(ip) = unsafe { ip_from_socket_address(&entry.Address) } {
            gateways.push(ip);
        }
        gateway = entry.Next;
    }

    let mut dns_servers = Vec::new();
    let mut dns = node.FirstDnsServerAddress;
    while !dns.is_null() {
        // SAFETY: non-null entry of the node's DNS list (function contract).
        let entry = unsafe { &*dns };
        // SAFETY: the socket address points into the same live buffer.
        if let Some(ip) = unsafe { ip_from_socket_address(&entry.Address) }
            && !is_site_local_v6(ip)
        {
            dns_servers.push(ip);
        }
        dns = entry.Next;
    }

    let mac = if node.PhysicalAddressLength == 6 {
        let [m0, m1, m2, m3, m4, m5, _, _] = node.PhysicalAddress;
        Some(MacAddress::new([m0, m1, m2, m3, m4, m5]))
    } else {
        None
    };

    Adapter {
        // SAFETY: `Anonymous` is the struct view of a union whose bytes Windows initialized.
        if_index: unsafe { node.Anonymous1.Anonymous.IfIndex },
        if_type: node.IfType,
        // SAFETY: the strings are null or valid NUL-terminated UTF-16 in the live buffer.
        name: unsafe { wide_to_string(node.FriendlyName.0) },
        // SAFETY: as above.
        description: unsafe { wide_to_string(node.Description.0) },
        is_up: node.OperStatus == IfOperStatusUp,
        mac,
        ips,
        ipv4_prefix_len,
        ipv6_prefixes,
        gateways,
        dns_servers,
        ipv4_metric: node.Ipv4Metric,
        // SAFETY: `Flags` is the plain 32-bit view of a union whose bytes Windows initialized.
        dhcp_enabled: unsafe { node.Anonymous2.Flags } & DHCP_ENABLED != 0,
    }
}

/// Windows lists the long-deprecated `fec0:0:0:ffff::1` as a DNS server on adapters without
/// IPv6 DNS. It is noise for users.
fn is_site_local_v6(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V6(v6) if v6.segments()[0] & 0xffc0 == 0xfec0)
}

/// # Safety
///
/// `pointer` must be null or point to a NUL-terminated UTF-16 string.
unsafe fn wide_to_string(pointer: *const u16) -> String {
    if pointer.is_null() {
        return String::new();
    }
    let mut length = 0usize;
    // SAFETY: the string is NUL-terminated (function contract), so every read up to and
    // including the terminator is in bounds.
    while unsafe { *pointer.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: `length` elements were just read successfully.
    let slice = unsafe { std::slice::from_raw_parts(pointer, length) };
    String::from_utf16_lossy(slice)
}

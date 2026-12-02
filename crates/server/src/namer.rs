//! The namer: after a sweep, asks the devices it found what they are called.
//!
//! Active discovery is limited by ADR-015 and ADR-017. Packets go over UDP, only to the mDNS and
//! SSDP groups, to devices in this PC's own subnet (NetBIOS), or to a DNS server inside the LAN
//! (reverse lookups). [`allowed_udp_target`] is checked before every send. At most `max_in_flight`
//! queries wait for an answer at once, with `probe_spacing` between them. A device that answers
//! the SSDP search is also asked for its description over HTTP, at most [`MAX_HTTP_IN_FLIGHT`]
//! at a time, and only at the address it answered from ([`allowed_tcp_target`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use spiderred_core::discovery::{
    DeviceHint, HintSource, allowed_tcp_target, allowed_udp_target, in_own_subnet, merge_hints,
};
use spiderred_core::lan::dns::{QueryType, RecordData, build_query, parse_message, reverse_name};
use spiderred_core::lan::http::{self, HttpUrl, parse_http_url};
use spiderred_core::lan::mdns;
use spiderred_core::lan::names::clean_name;
use spiderred_core::lan::netbios;
use spiderred_core::lan::ssdp;
use spiderred_core::lan::upnp::{
    WanEndpoint, hint_from_description, parse_description, wan_endpoint,
};
use spiderred_core::model::{IpScope, ip_scope};
use spiderred_core::net_source::{
    NetSource, NetSourceError, RawNetwork, TcpLimits, UdpQuery, UdpReply,
};
use tokio::task::JoinSet;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use crate::config::ServerConfig;

/// Most answers kept from one multicast question.
const MAX_MULTICAST_REPLIES: usize = 256;
/// Most device descriptions fetched in one search.
const MAX_DESCRIPTIONS: usize = 256;
/// Most HTTP exchanges at once (ADR-017).
const MAX_HTTP_IN_FLIGHT: usize = 4;
/// The whole of one HTTP exchange (ADR-017).
const HTTP_TIMEOUT: Duration = Duration::from_secs(3);
/// How long a description is kept (ADR-017).
const DESCRIPTION_TTL: Duration = Duration::from_hours(1);
/// How long a failed fetch is remembered, so a device that cannot be read is not asked again
/// on every search.
const FAILURE_TTL: Duration = Duration::from_mins(10);

/// What a device said when its description was fetched, and when.
#[derive(Clone)]
struct CachedHint {
    at: Instant,
    hint: Option<DeviceHint>,
    /// Where the router answers byte-counter requests (only for the router).
    wan: Option<WanEndpoint>,
}

/// What a name search found.
pub(crate) struct NameSearch {
    /// What devices said about themselves.
    pub(crate) hints: Vec<DeviceHint>,
    /// Where the router reports how many bytes crossed the internet link, if it does.
    pub(crate) wan: Option<WanEndpoint>,
}

impl CachedHint {
    fn is_fresh(&self) -> bool {
        let ttl = if self.hint.is_some() {
            DESCRIPTION_TTL
        } else {
            FAILURE_TTL
        };
        self.at.elapsed() < ttl
    }
}

/// Asks devices for their names. Holds no state between searches.
pub(crate) struct Namer {
    source: Arc<dyn NetSource>,
    spacing: Duration,
    max_in_flight: usize,
    /// How long to wait for answers to a multicast question. Questions to one device wait half
    /// as long.
    window: Duration,
    /// Descriptions fetched earlier, by device address and description address.
    descriptions: Mutex<HashMap<(Ipv4Addr, HttpUrl), CachedHint>>,
}

impl Namer {
    pub(crate) fn new(source: Arc<dyn NetSource>, config: &ServerConfig) -> Self {
        Self {
            source,
            spacing: config.probe_spacing,
            max_in_flight: config.max_probes_in_flight.max(1),
            window: config.name_window,
            descriptions: Mutex::new(HashMap::new()),
        }
    }

    /// Asks the network and the addresses in `found` for names. Returns what the devices said,
    /// one hint per address and source.
    ///
    /// Order: mDNS and UPnP first (they also tell services and models), then NetBIOS and reverse
    /// DNS for the addresses that still have no name.
    pub(crate) async fn collect(
        &self,
        net: &RawNetwork,
        found: &[Ipv4Addr],
        shutdown: &CancellationToken,
    ) -> NameSearch {
        let Some(local) = first_ipv4(net) else {
            return NameSearch {
                hints: Vec::new(),
                wan: None,
            };
        };
        let mut hints = self.mdns(net, local, shutdown).await;
        let mut wan = None;
        if !shutdown.is_cancelled() {
            let (found, endpoint) = self.upnp(net, local, shutdown).await;
            hints.extend(found);
            wan = endpoint;
        }

        let unnamed = still_unnamed(found, &hints);
        if !shutdown.is_cancelled() && !unnamed.is_empty() {
            hints.extend(self.netbios(net, local, &unnamed, shutdown).await);
        }
        let unnamed = still_unnamed(&unnamed, &hints);
        if !shutdown.is_cancelled() && !unnamed.is_empty() {
            hints.extend(self.reverse_dns(net, local, &unnamed, shutdown).await);
        }

        let hints = merge_hints(hints);
        tracing::info!(devices = hints.len(), "device names collected");
        NameSearch { hints, wan }
    }

    /// Lists the service types on the network, then asks for the devices behind each type.
    async fn mdns(
        &self,
        net: &RawNetwork,
        local: Ipv4Addr,
        shutdown: &CancellationToken,
    ) -> Vec<DeviceHint> {
        let group = SocketAddrV4::new(mdns::GROUP, mdns::PORT);
        let Some(list) = build_query(1, mdns::SERVICE_LIST_NAME, QueryType::Ptr, true) else {
            return Vec::new();
        };
        let answers = self
            .exchange_all(
                net,
                vec![((), Self::query(local, group, list, self.window))],
                shutdown,
            )
            .await;

        let mut types: Vec<String> = Vec::new();
        for ((), replies) in &answers {
            for reply in replies {
                let Some(message) = neighbor_message(net, reply) else {
                    continue;
                };
                for kind in mdns::service_types(&message) {
                    if !types.contains(&kind) && types.len() < mdns::MAX_SERVICE_TYPES {
                        types.push(kind);
                    }
                }
            }
        }
        tracing::debug!(service_types = types.len(), "service types found");

        let jobs: Vec<((), UdpQuery)> = types
            .iter()
            .zip(2u16..)
            .filter_map(|(kind, id)| {
                let payload = build_query(id, kind, QueryType::Ptr, true)?;
                Some(((), Self::query(local, group, payload, self.window)))
            })
            .collect();
        let answers = self.exchange_all(net, jobs, shutdown).await;

        let mut hints = Vec::new();
        for ((), replies) in &answers {
            for reply in replies {
                let Some(message) = neighbor_message(net, reply) else {
                    continue;
                };
                hints.extend(mdns::describe(&message, *reply.from.ip()));
            }
        }
        hints
    }

    /// Searches for UPnP devices, then reads the description each one points to. Also returns
    /// where the router reports its byte counters, if its description says.
    async fn upnp(
        &self,
        net: &RawNetwork,
        local: Ipv4Addr,
        shutdown: &CancellationToken,
    ) -> (Vec<DeviceHint>, Option<WanEndpoint>) {
        let gateway = net.gateways.iter().find_map(|ip| match ip {
            IpAddr::V4(v4) => Some(*v4),
            IpAddr::V6(_) => None,
        });
        let group = SocketAddrV4::new(ssdp::GROUP, ssdp::PORT);
        // Devices wait up to `MAX_WAIT_SECS` before they answer, so listen a little longer.
        let listen = self
            .window
            .max(Duration::from_secs(u64::from(ssdp::MAX_WAIT_SECS) + 1));
        let query = Self::query(local, group, ssdp::search_request(), listen);
        let answers = self.exchange_all(net, vec![((), query)], shutdown).await;

        // One description per device: the first address it announced.
        let mut locations: BTreeMap<Ipv4Addr, HttpUrl> = BTreeMap::new();
        for ((), replies) in &answers {
            for reply in replies {
                let device = *reply.from.ip();
                if locations.len() >= MAX_DESCRIPTIONS
                    || locations.contains_key(&device)
                    || !in_own_subnet(device, net)
                {
                    continue;
                }
                let Some(url) = ssdp::parse_response(&reply.payload)
                    .and_then(|found| parse_http_url(&found.location))
                else {
                    continue;
                };
                // ADR-017: the description must come from the device that answered.
                if url.host == device && allowed_tcp_target(url.address(), net) {
                    locations.insert(device, url);
                }
            }
        }
        tracing::debug!(devices = locations.len(), "UPnP devices found");

        let mut hints = Vec::new();
        let mut wan = None;
        let mut to_fetch = Vec::new();
        for (device, url) in locations {
            match self.cached(device, &url) {
                Some(cached) => {
                    hints.extend(cached.hint);
                    wan = wan.or(cached.wan);
                }
                None => to_fetch.push((
                    (device, url.clone()),
                    url.address(),
                    http::get_request(&url),
                )),
            }
        }
        for ((device, url), answer) in self.tcp_all(net, to_fetch, shutdown).await {
            let description = answer
                .as_deref()
                .and_then(http::parse_response)
                .filter(|response| response.status == 200)
                .and_then(|response| parse_description(&response.text()));
            let hint = description
                .as_ref()
                .and_then(|description| hint_from_description(IpAddr::V4(device), description));
            // Only the router's own description can say where its counters are.
            let endpoint = description
                .as_ref()
                .filter(|_| gateway == Some(device))
                .and_then(|description| wan_endpoint(description, &url, device));
            self.remember(device, url, hint.clone(), endpoint.clone());
            hints.extend(hint);
            wan = wan.or(endpoint);
        }
        (hints, wan)
    }

    /// Asks each address for its NetBIOS name.
    async fn netbios(
        &self,
        net: &RawNetwork,
        local: Ipv4Addr,
        addresses: &[Ipv4Addr],
        shutdown: &CancellationToken,
    ) -> Vec<DeviceHint> {
        let jobs: Vec<(Ipv4Addr, UdpQuery)> = addresses
            .iter()
            .zip(1u16..)
            .map(|(ip, id)| {
                let target = SocketAddrV4::new(*ip, netbios::PORT);
                let payload = netbios::node_status_request(id);
                (*ip, Self::query(local, target, payload, self.window / 2))
            })
            .collect();

        let mut hints = Vec::new();
        for (ip, replies) in self.exchange_all(net, jobs, shutdown).await {
            let name = replies
                .iter()
                .find_map(|reply| netbios::parse_node_status(&reply.payload))
                .and_then(|name| clean_name(&name));
            if name.is_some() {
                hints.push(hint(ip, HintSource::Netbios, name));
            }
        }
        hints
    }

    /// Asks the LAN's DNS server who owns each address. Skipped when this PC uses a public DNS
    /// server: asking it about home addresses would send them to the internet.
    async fn reverse_dns(
        &self,
        net: &RawNetwork,
        local: Ipv4Addr,
        addresses: &[Ipv4Addr],
        shutdown: &CancellationToken,
    ) -> Vec<DeviceHint> {
        let server = net.dns_servers.iter().find_map(|ip| match ip {
            IpAddr::V4(v4) if ip_scope(*ip) == IpScope::Lan => Some(*v4),
            _ => None,
        });
        let Some(server) = server else {
            tracing::debug!("no DNS server inside the network; skipping reverse lookups");
            return Vec::new();
        };

        let target = SocketAddrV4::new(server, 53);
        let jobs: Vec<((Ipv4Addr, u16), UdpQuery)> = addresses
            .iter()
            .zip(1u16..)
            .filter_map(|(ip, id)| {
                let payload = build_query(id, &reverse_name(*ip), QueryType::Ptr, false)?;
                Some((
                    (*ip, id),
                    Self::query(local, target, payload, self.window / 2),
                ))
            })
            .collect();

        let mut hints = Vec::new();
        for ((ip, id), replies) in self.exchange_all(net, jobs, shutdown).await {
            let name = replies
                .iter()
                .filter_map(|reply| parse_message(&reply.payload))
                .filter(|message| message.id == id && message.is_response)
                .flat_map(|message| message.records)
                .find_map(|record| match record.data {
                    RecordData::Ptr(target) => clean_name(&target.text()),
                    _ => None,
                });
            if name.is_some() {
                hints.push(hint(ip, HintSource::Dns, name));
            }
        }
        hints
    }

    fn query(
        local: Ipv4Addr,
        target: SocketAddrV4,
        payload: Vec<u8>,
        listen: Duration,
    ) -> UdpQuery {
        let multicast = target.ip().is_multicast();
        UdpQuery {
            local,
            target,
            payload,
            listen,
            max_replies: if multicast { MAX_MULTICAST_REPLIES } else { 1 },
        }
    }

    /// A fresh earlier outcome for this description, if there is one.
    fn cached(&self, device: Ipv4Addr, url: &HttpUrl) -> Option<CachedHint> {
        let descriptions = self
            .descriptions
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        descriptions
            .get(&(device, url.clone()))
            .filter(|entry| entry.is_fresh())
            .cloned()
    }

    /// Keeps the outcome of a fetch and forgets outcomes that are too old to use.
    fn remember(
        &self,
        device: Ipv4Addr,
        url: HttpUrl,
        hint: Option<DeviceHint>,
        wan: Option<WanEndpoint>,
    ) {
        let mut descriptions = self
            .descriptions
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        descriptions.retain(|_, entry| entry.is_fresh());
        descriptions.insert(
            (device, url),
            CachedHint {
                at: Instant::now(),
                hint,
                wan,
            },
        );
    }

    /// Runs the HTTP exchanges with the limits of ADR-017: at most [`MAX_HTTP_IN_FLIGHT`] at a
    /// time, only to allowed targets. Returns each tag with the raw answer, or `None` when the
    /// exchange failed.
    async fn tcp_all<T: Send + 'static>(
        &self,
        net: &RawNetwork,
        jobs: Vec<(T, SocketAddrV4, Vec<u8>)>,
        shutdown: &CancellationToken,
    ) -> Vec<(T, Option<Vec<u8>>)> {
        let limits = TcpLimits {
            timeout: HTTP_TIMEOUT,
            // Room for the headers on top of the largest body.
            max_bytes: http::MAX_BODY + 4096,
        };
        let mut pending = jobs.into_iter();
        let mut in_flight: JoinSet<(T, Result<Vec<u8>, NetSourceError>)> = JoinSet::new();
        let mut answers = Vec::new();

        loop {
            if shutdown.is_cancelled() {
                break;
            }
            if in_flight.len() < MAX_HTTP_IN_FLIGHT
                && let Some((tag, target, request)) = pending.next()
            {
                // Defence in depth: the callers only build allowed targets.
                if !allowed_tcp_target(target, net) {
                    tracing::warn!("a request to a target that is not allowed was dropped");
                    continue;
                }
                let source = Arc::clone(&self.source);
                in_flight.spawn_blocking(move || {
                    let result = source.tcp_exchange(target, &request, limits);
                    (tag, result)
                });
                continue;
            }
            let joined = tokio::select! {
                () = shutdown.cancelled() => None,
                joined = in_flight.join_next() => joined,
            };
            match joined {
                Some(Ok((tag, Ok(answer)))) => answers.push((tag, Some(answer))),
                Some(Ok((tag, Err(error)))) => {
                    tracing::debug!(%error, "device description request failed");
                    answers.push((tag, None));
                }
                Some(Err(error)) => tracing::debug!(%error, "request task failed"),
                None => break,
            }
        }
        answers
    }

    /// Runs the queries with the limits of ADR-015. A query to a target that is not allowed is
    /// dropped. Returns the answers with the tag each query came with.
    async fn exchange_all<T: Send + 'static>(
        &self,
        net: &RawNetwork,
        jobs: Vec<(T, UdpQuery)>,
        shutdown: &CancellationToken,
    ) -> Vec<(T, Vec<UdpReply>)> {
        let mut pending = jobs.into_iter();
        let mut in_flight: JoinSet<(T, Result<Vec<UdpReply>, NetSourceError>)> = JoinSet::new();
        let mut answers = Vec::new();

        loop {
            if shutdown.is_cancelled() {
                break;
            }
            if in_flight.len() < self.max_in_flight
                && let Some((tag, query)) = pending.next()
            {
                // Defence in depth: the callers only build allowed queries.
                if !allowed_udp_target(query.target, net) {
                    tracing::warn!("a query to a target that is not allowed was dropped");
                    continue;
                }
                let source = Arc::clone(&self.source);
                in_flight.spawn_blocking(move || {
                    let result = source.udp_exchange(&query);
                    (tag, result)
                });
                if !self.pause(shutdown).await {
                    break;
                }
                continue;
            }
            let joined = tokio::select! {
                () = shutdown.cancelled() => None,
                joined = in_flight.join_next() => joined,
            };
            match joined {
                Some(Ok((tag, Ok(replies)))) => answers.push((tag, replies)),
                Some(Ok((_, Err(error)))) => tracing::debug!(%error, "name query failed"),
                Some(Err(error)) => tracing::debug!(%error, "name query task failed"),
                None => break,
            }
        }
        answers
    }

    /// Waits `spacing` between queries. `false` means the server is shutting down.
    async fn pause(&self, shutdown: &CancellationToken) -> bool {
        if self.spacing.is_zero() {
            return !shutdown.is_cancelled();
        }
        tokio::select! {
            () = shutdown.cancelled() => false,
            () = sleep(self.spacing) => true,
        }
    }
}

fn hint(ip: Ipv4Addr, source: HintSource, name: Option<String>) -> DeviceHint {
    DeviceHint {
        ip: IpAddr::V4(ip),
        source,
        name,
        model: None,
        services: Vec::new(),
    }
}

fn first_ipv4(net: &RawNetwork) -> Option<Ipv4Addr> {
    net.local_ips.iter().find_map(|ip| match ip {
        IpAddr::V4(v4) => Some(*v4),
        IpAddr::V6(_) => None,
    })
}

/// The parsed answer, if it is an answer and comes from another device of this subnet.
fn neighbor_message(
    net: &RawNetwork,
    reply: &UdpReply,
) -> Option<spiderred_core::lan::dns::Message> {
    if !in_own_subnet(*reply.from.ip(), net) {
        return None;
    }
    parse_message(&reply.payload).filter(|message| message.is_response)
}

/// The addresses that no hint has named yet.
fn still_unnamed(addresses: &[Ipv4Addr], hints: &[DeviceHint]) -> Vec<Ipv4Addr> {
    let named: HashSet<IpAddr> = hints
        .iter()
        .filter(|hint| hint.name.is_some())
        .map(|hint| hint.ip)
        .collect();
    addresses
        .iter()
        .copied()
        .filter(|ip| !named.contains(&IpAddr::V4(*ip)))
        .collect()
}

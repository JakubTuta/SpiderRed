# Local Network Monitor: Project Plan

**Status:** Draft v1 · **Date:** 2026-12-01
**One-liner:** A Windows app that shows ordinary people what is happening on their home network (which devices exist, who talks to whom) in plain language, and later lets them control it.

> **How to use this plan.** The first milestones are detailed; later ones are deliberately rough. Expand each milestone into tasks when you reach it, and record changes in a short `DECISIONS.md` in the repo. Time estimates are guesses for evenings and weekends. Revise them after M1.

---

## 1. Scope and decisions

| Topic | Decision |
|---|---|
| Platform | Windows 10/11 only. Linux and macOS are far future and are not designed for now. Keep Windows-specific code in one crate so porting stays possible. |
| Backend | Rust |
| Frontend | React + TypeScript, served by the backend on localhost |
| Audience | Many ordinary users: no extra hardware, no command line |
| Data | Local only. No cloud, no telemetry, no packet payloads stored |
| Order of work | Look → Discover → See the whole network → Aggregate → Translate → Ship → Manage |

**Non-goals for now:** Linux/macOS, decrypting HTTPS traffic, cloud sync, a mobile app, running as a router, anything that actively interferes with other devices (before M7).

**Ground rules**
- **Observe first.** Nothing blocks or changes anything until M7.
- **When managing arrives, fail open.** A crash or a bad rule must never take the household offline.
- **Own network only.** The app is for networks the user owns or administers. Say so in the UI and docs.
- **Metadata, not content.** Store who talked to whom, when and how much. Never store payloads.

---

## 2. What one Windows PC can actually see

This is the main constraint, and it shapes the milestone order. On a normal switched home network, a PC sees its own traffic plus broadcasts and multicasts, not other devices' private traffic. There are several ways to widen the view without extra hardware:

| Source | What it gives | Limits | Milestone |
|---|---|---|---|
| Packet capture on this PC (Npcap) | All of this PC's traffic: IPs, ports, volume, DNS, TLS server names. LAN broadcasts and multicasts | Other devices' unicast traffic is invisible | M1 |
| Windows APIs (IP Helper, ETW) | Which program owns each connection and DNS lookup on this PC | This PC only | M1 |
| LAN discovery (ARP, mDNS, SSDP, DHCP, NetBIOS) | Which devices exist, their names, vendors, types, online/offline | No traffic or volume | M2 |
| DNS sensor (this PC is the network's DNS server) | Every domain lookup from every device that uses it | No byte counts. Bypassed by hardcoded or encrypted DNS. The PC must stay on | M3 |
| Router integrations (vendor APIs, SNMP, TR-064, UPnP) | Client lists, per-device traffic counters, ability to block | Per-router work. Not every router has an API | M7 |
| Mirror port or flow export (NetFlow/IPFIX) | Full visibility | Needs prosumer hardware | M8+ |
| ARP-based interception | Everything, without router access | Fragile, flagged by antivirus, can break networks, ethically sensitive. **Not planned for the main build** | Parking lot |

---

## 3. Architecture

```
 Sources                     Core pipeline                                    Delivery
 ┌─────────────────┐
 │ Packet capture  │──┐
 │ (Npcap)         │  │   ┌────────┐   ┌───────┐   ┌───────────┐   ┌────────┐   ┌──────────┐
 ├─────────────────┤  ├──▶│Parsers │──▶│ Event │──▶│ Enrich +  │──▶│ SQLite │──▶│ HTTP API │──▶ React UI
 │ Windows ETW /   │  │   └────────┘   │  bus  │   │ correlate │   │ store  │   │ + SSE    │
 │ IP Helper       │──┤                └───────┘   └───────────┘   └────────┘   └──────────┘
 ├─────────────────┤  │                    │
 │ LAN discovery   │──┤                    ▼
 ├─────────────────┤  │             Insights engine ──▶ notifications (tray helper)
 │ DNS sensor      │──┘
 └─────────────────┘
                 (M7) Rules engine ──▶ enforcers: DNS blocking · local firewall · router connectors
```

### Runtime model on Windows
- **Service:** a Windows Service does the capture, ETW, DNS sensor and storage, and serves the API on `127.0.0.1`.
- **Tray helper:** runs in the user's session and handles the tray icon and toast notifications. Services cannot show UI because of session 0 isolation.
- **Browser tab:** the React UI.
- **Dev mode:** run the backend as a console app with `cargo run`, and use the Vite dev server with a proxy.

### Tech stack
| Layer | Choice |
|---|---|
| Async/web | `tokio`, `axum`, `tower-http`, `serde`, `tracing` |
| Capture | `pcap` crate (Npcap), hidden behind a `PacketSource` trait with a pcap-file implementation for tests |
| Parsing | `etherparse` for Ethernet/IP/TCP/UDP. **Write the DNS, TLS ClientHello, DHCP and mDNS parsers yourself** (best way to learn) |
| DNS sensor | `hickory-server` / `hickory-proto` |
| Windows | `windows` crate (IP Helper, Firewall/WFP), `ferrisetw` (ETW), `windows-service` |
| Storage | SQLite via `rusqlite` in WAL mode, with migrations. Swap for your own engine much later if you want that project |
| API types | OpenAPI via `utoipa` → generated TypeScript types (or `ts-rs`) |
| Frontend | React, Vite, bun (already in your Nuxt repos), TanStack Query, Tailwind + shadcn/ui, ECharts or uPlot for dense time series, `react-i18next` (EN + PL). Live updates via SSE |
| Quality | GitHub Actions on `windows-latest`, `clippy`, `rustfmt`, `cargo audit`, `cargo deny`, `proptest`, `criterion` |

### Repo layout (monorepo, working name `netmon`)
```
netmon/
  Cargo.toml                 # workspace
  crates/
    core/                    # domain types: Device, Flow, DnsQuery, Insight. No I/O
    capture/                 # PacketSource trait, Npcap + pcap-file backends
    parse/                   # Ethernet/IP/TCP/UDP/DNS/TLS/DHCP/mDNS/SSDP parsers (pure, portable)
    winnet/                  # ALL Windows-specific code: IP Helper, ETW, firewall, service
    discovery/               # ARP/mDNS/SSDP/NetBIOS, OUI lookup, fingerprinting
    dns-sensor/              # DNS forwarder/server (blocking added in M7)
    store/                   # SQLite, migrations, rollups, retention
    enrich/                  # GeoIP/ASN, service directory, categories
    insights/                # rules → plain-language findings
    api/                     # axum HTTP + SSE
    app/                     # service binary and CLI
    tray/                    # tray helper
  web/                       # React app
  fixtures/                  # sample .pcap files (sanitized)
  docs/
```

### Core data model
- **Device:** MACs, IPs, hostnames, vendor, type, user-given name, first/last seen, "private MAC" flag
- **Process** (this PC only): name, path, PID
- **DnsQuery:** time, client device, name, type, answers, upstream, blocked or not
- **Flow:** start/end, device or process, remote IP and port, protocol, bytes up/down, domain (via DNS correlation), SNI
- **Service directory entry:** domain pattern → service, company, category, icon
- **Insight:** time, severity, kind, device, message template + parameters, evidence, status
- **Rollups:** per device × service × time bucket

### API and local security
- REST JSON: `/api/devices`, `/api/devices/{id}`, `/api/activity`, `/api/insights`, `/api/settings`. SSE stream at `/api/stream`.
- Bind to `127.0.0.1` only. Use a per-install token. **Validate `Host` and `Origin` headers** so web pages in the user's browser cannot talk to the local API (cross-site and DNS-rebinding attacks). LAN access with login and TLS comes later, if ever.

---

## 4. Roadmap

Estimates assume part-time work. Public beta (M0–M6) is roughly **5–8 months**. That is a guess.

### M0: Setup and learning (1–2 weeks)
**Goal:** Understand what a page load looks like on the wire, and have a working Rust and CI setup.
- **Learn:** the layers (Ethernet → IP → TCP/UDP → application), DNS, the TCP handshake, TLS.
- **Build**
  - [ ] Install Wireshark (it includes Npcap). Capture your own browsing and find: the DNS query and answer, the TCP handshake, the TLS ClientHello with the site name.
  - [ ] Create the repo, Cargo workspace, license, CI (fmt, clippy, test on `windows-latest`).
  - [ ] "Hello" program: list network adapters with the `pcap` crate; read a `.pcap` file and print packet counts per protocol.
  - [ ] Decide a project name and write the first `DECISIONS.md`.
- **Done when:** you can point at every step of "load a web page" in a capture, and your Rust program prints parsed packet counts.

### M1: Look. Monitor this PC (4–6 weeks)
**Goal:** See live what this PC talks to, per program, with domain names. Usable on its own, like a small GlassWire.
- **Learn:** Ethernet/IP/TCP/UDP headers, the DNS message format, TLS ClientHello and SNI, how Windows maps sockets to processes.
- **Build**
  - [ ] `capture`: adapter selection, live capture with a BPF filter and small snaplen, save `.pcap` fixtures.
  - [ ] `PacketSource` trait with a live (Npcap) and an offline (pcap file) implementation.
  - [ ] `parse`: Ethernet → IPv4/IPv6 → TCP/UDP with `etherparse`. Hand-write the DNS parser (queries and responses) and the TLS ClientHello SNI parser.
  - [ ] Handle a ClientHello split across packets (post-quantum key shares made it large). This needs minimal TCP stream reassembly of the first bytes.
  - [ ] `winnet`: connection → process mapping via the IP Helper tables (polling), then ETW providers (Kernel-Network, DNS-Client) via `ferrisetw` for accurate, event-driven attribution.
  - [ ] Event model plus an in-memory ring buffer. Correlate DNS answers with later connections so IP-only flows get a domain name.
  - [ ] CLI `watch`: a live line per connection (`chrome.exe → youtube.com · 1.2 MB`).
  - [ ] axum + SSE endpoint and a throwaway React page with a live table.
- **Done when:** the live page shows per-process connections with domains. Replaying a fixture pcap produces the same events in a test. Idle CPU and RAM are measured and noted.

### M2: Discover. Find the devices (3–5 weeks)
**Goal:** A device inventory of the whole LAN, with names, vendors and types.
- **Learn:** ARP, DHCP, mDNS, SSDP/UPnP, NetBIOS, MAC address structure and OUI vendor lookup, **MAC randomization** (private addresses have the "locally administered" bit set).
- **Build**
  - [ ] Passive listeners for ARP, DHCP broadcasts, mDNS, SSDP and NetBIOS/LLMNR.
  - [ ] Active discovery, rate-limited and opt-in: ARP sweep of the local subnet, ICMP echo, mDNS/SSDP queries, NetBIOS name queries, reverse DNS. Keep port probing minimal because it triggers security software.
  - [ ] OUI vendor lookup (embed the IEEE registry) and a "private MAC" flag.
  - [ ] Type heuristics: mDNS service names (`_airplay._tcp`, `_ipp._tcp`), SSDP descriptions, DHCP fingerprints (check each database's license).
  - [ ] Stable device identity: merge sightings by MAC, hostname and behavior. Let the user rename and merge.
  - [ ] Presence tracking: first/last seen, online/offline, "new device joined" toast via the tray helper.
  - [ ] UI: device list, device detail page, presence timeline.
- **Done when:** your home devices appear with sensible names and types, and a new device joining triggers a notification.

### M3: See the whole network. DNS sensor, log-only (3–4 weeks)
**Goal:** Per-device activity for every device that uses the PC as its DNS server. Still no blocking.
- **Learn:** how DNS resolution works (recursive vs forwarding, caching, TTLs), how DHCP hands out DNS settings, IPv6 router advertisements.
- **Build**
  - [ ] DNS forwarding server on the PC's LAN IP, with caching and upstream over DoH/DoT or the existing resolver. Log every query with its client device.
  - [ ] Setup wizard: detect port 53 conflicts (something else can already own it, for example Internet Connection Sharing), add a scoped firewall rule, show the PC's IP, and explain how to set the router's DHCP DNS. Recommend a static IP or DHCP reservation for the PC.
  - [ ] **Safety:** advise a secondary DNS on the router, keep the PC awake while the sensor runs, and show a health page with a clear "what happens if this PC is off" explanation.
  - [ ] IPv6: detect router-advertised DNS and show a coverage indicator ("N devices are not using the sensor").
  - [ ] Bypass detection: devices seen on the LAN with no queries. Optionally answer the Firefox DoH canary domain (`use-application-dns.net`) to discourage in-browser encrypted DNS.
- **Done when:** every device in your home shows DNS activity, and stopping the service leaves the internet working.

### M4: Aggregate (4–6 weeks)
**Goal:** Turn raw events into fast, queryable history.
- **Learn:** time-series rollups, SQLite WAL and batching, cardinality, retention.
- **Build**
  - [ ] Storage design: short-lived raw events plus 1-minute / 1-hour / 1-day rollups per device × service. Retention jobs and a database size cap.
  - [ ] Flow table (5-tuple, bytes, packets, timing) and the DNS → IP correlation map.
  - [ ] Enrichment: registrable domain via the Public Suffix List, ASN/GeoIP (check dataset licenses), CNAME-chain resolution.
  - [ ] Query API: top-N, timelines, search, comparisons.
  - [ ] Benchmarks: `criterion` for parsers, replay of a large pcap, 24-hour soak test.
  - [ ] Stretch: QUIC (HTTP/3) Initial packet parsing for server names. Much traffic is QUIC now.
- **Done when:** a week of data stays interactive in the UI, and resource use meets the targets in section 5.

### M5: Translate. Make it make sense for normal people (4–6 weeks)
**Goal:** A non-technical person can answer "what is my TV doing?" without help.
- **Build**
  - [ ] Service directory: domain → service, company, category (streaming, social, ads/trackers, smart-home telemetry, updates, gaming, unknown) with user overrides.
  - [ ] Insights engine with plain-language findings, severity and "what should I do?" text. Examples: new unknown device, tracker contacts per device today, activity at 3 AM, a device contacting a country it never has.
  - [ ] Screens: "what's using my internet right now", per-device privacy report card, daily/weekly digest.
  - [ ] Onboarding wizard, device naming, glossary tooltips, "explain this" panels.
  - [ ] English + Polish from the start, dark mode, keyboard accessibility.
- **Done when:** 3–5 non-technical people (family, friends) can install it, name their devices and explain one finding, without your help.

### M6: Ship. Public beta, monitor-only (3–5 weeks)
**Goal:** Real people on clean Windows machines.
- **Build**
  - [ ] Installer (WiX/MSI, Inno Setup or MSIX), service registration, tray helper, clean uninstall.
  - [ ] Npcap handling (see risks): detect, guide the user to install, or use another capture backend.
  - [ ] Code signing, and optionally winget or Microsoft Store distribution.
  - [ ] Update mechanism, opt-in local crash reports, documentation site, feedback channel, privacy page.
  - [ ] Hardening pass: threat model, `cargo audit`/`cargo deny`, fuzz the parsers, `SECURITY.md`.
- **Done when:** it installs without manual steps on three clean machines (Windows 10 and 11, Ethernet and Wi-Fi, different adapters).

### M7: Manage (6+ weeks, in slices)
**Goal:** Let users act on what they see. Every slice ships separately.
- **7a. Local PC control:** block a program via the Windows Firewall API / WFP (no driver needed).
- **7b. DNS filtering:** blocklists and allowlists, per-device and per-group policies, schedules ("bedtime"), "pause for 1 hour", category blocks, custom rules, bypass mitigation.
- **7c. Safety rails (build before 7b ships):** dry-run mode, rule preview, auto-revert timer ("keep these changes?"), a panic button that disables all rules, an audit log, fail-open behavior.
- **7d. Router connectors:** pick one or two based on what you and your first users own. Client list, per-device byte counters, block/unblock, DHCP reservations.
- **7e. Decisions needed later:** DHCP server mode (risky for non-experts) and ARP-based control (recommend never in the main build).
- **Done when:** a schedule blocks one device, revert works, and there is no way to lock yourself out.

### M8+: Grow (pick by value)
- MCP server so Wony (or Claude) can ask "what's eating my bandwidth?".
- Export flow stats and alerts to Ledger over OTLP.
- Detections: port scans, beaconing, DGA-like domains, ARP spoof alerts, IoT behavior baselines.
- Alert channels: Telegram, email, webhook.
- Agents for the other Windows PCs in the home, with per-program visibility on each.
- Remote access via WireGuard or Tailscale.
- Alternative capture backends (Windows packet monitor/ETW, WinDivert) to drop the Npcap dependency.
- JA3/JA4 TLS fingerprints, mirror-port/NetFlow sources, plugin system, your own storage engine, Linux/macOS.

---

## 5. Cross-cutting concerns

**Testing**
- Parsers are pure functions: unit-test them against real captured fixtures, and add `proptest` for malformed input. Parser crates are portable, so you can fuzz them in WSL or Linux CI even though the app is Windows-only.
- The `PacketSource` trait lets CI replay pcaps without Npcap.
- Integration tests: replay a pcap through the full pipeline and assert the events, devices and insights.
- Windows-specific code (ETW, service, firewall): manual test checklist plus a smoke test on `windows-latest`.

**Performance budgets** (starting targets, validate in M4): idle CPU under ~2% and RAM under ~150 MB on a typical home network. Use BPF filters, small snaplen and batched writes. Profile before optimizing.

**Security and privacy**
- Local-only API with token and `Host`/`Origin` checks. Data directory in `%ProgramData%` with a restrictive ACL.
- Defaults: raw events 7 days, rollups 1 year (decide in M4). Easy "delete all data" and "pause monitoring".
- No telemetry. Crash reports are local and opt-in.
- Show a short notice in the UI that household members' activity is visible to whoever runs the app.

**Windows specifics:** the service needs elevated rights for capture and ETW. Installer adds firewall rules scoped to the LAN. Support Windows 10 22H2 and Windows 11.

**Dev workflow:** short-lived branches, CI required, a release every milestone, `CHANGELOG.md`.

---

## 6. Risks and open questions

| Risk | Impact | Mitigation |
|---|---|---|
| **Npcap licensing.** The free edition allows 5 installs and no redistribution. Bundling needs a paid OEM license. Nmap recommends open-source authors ask users to install it themselves | You cannot silently bundle Npcap in an installer | Detect Npcap and guide the user to install it. Keep capture behind a trait. Investigate Windows' built-in packet monitor (ETW) and WinDivert as alternative backends. Contact the Nmap Project about open-source options |
| Code signing, SmartScreen, Smart App Control, antivirus false positives | Users cannot install or run it | Budget for a signing certificate. Use winget or the Store. Submit binaries to AV vendors. Keep scary techniques out of the main build |
| PC sleeps or is off while it is the DNS server | The whole home loses name resolution | Secondary DNS on the router, keep-awake while the sensor runs, health page, laptop warning, fail-open |
| Port 53 already used | Sensor cannot start | Detect the owner, give a clear message, bind to the LAN IP only |
| IPv6 DNS bypass | Blind spots | Detect advertised DNS, show a coverage indicator |
| Encrypted DNS, ECH, QUIC | Domain visibility shrinks over time | Canary domain, QUIC parsing, honest "unknown" labels, DNS sensor as the main source |
| MAC randomization | Duplicate devices | Detect the private-MAC bit, merge heuristics, manual merge |
| Dataset licenses (GeoIP, tracker lists, fingerprint databases) | Cannot bundle data | Check each license before bundling, prefer permissive ones, allow user-supplied databases |
| Privacy and legal (guests, household members, EU data protection) | Liability and trust | Local-only storage, minimal retention, no payloads, visible notice. Get real legal advice before a wide release (this plan is not legal advice) |
| Resource use | Users uninstall a laggy monitor | Budgets and soak tests from M4 |
| Scope creep | Project stalls | Done-criteria per milestone, a parking lot for ideas |

**Open decisions:** project name · open-source license or closed source · monetization (none or a paid tier) · which router(s) to support first · long-term capture backend · installer technology · update mechanism · retention defaults.

---

## 7. Learning track

| Milestone | Concepts | Hands-on |
|---|---|---|
| M0 | Layers, Ethernet, IP, TCP/UDP | Wireshark on your own browsing |
| M1 | DNS format, TCP handshake, TLS ClientHello/SNI, socket → process mapping | Parse a pcap by hand, then with code |
| M2 | ARP, DHCP, mDNS, SSDP, OUI, MAC randomization | `arp -a`, watch DHCP and mDNS in Wireshark |
| M3 | Recursive vs forwarding DNS, TTL, EDNS, DHCP option 6, IPv6 RA | Run your sensor and watch a phone's queries |
| M4 | Rollups, SQLite WAL, retention | Replay a large pcap, measure |
| M5 | UX for non-experts | Usability tests with family |
| M7 | DNS filtering, firewall APIs, router APIs | Dry-run before enforcement |

**Reading:** *Computer Networking: A Top-Down Approach* (Kurose & Ross), Julia Evans' networking and DNS zines, and RFCs only when a step needs them: 826 (ARP), 1035 (DNS), 2131 (DHCP), 6762 (mDNS), 8446 (TLS 1.3), 9000 (QUIC), 9293 (TCP).

---

## 8. First week

1. Install Wireshark. Capture a page load and find DNS, the TCP handshake and the TLS ClientHello.
2. Create the repo and workspace, add CI, and write `DECISIONS.md` with section 1 of this plan.
3. List adapters with the `pcap` crate.
4. Read a `.pcap` file and print per-protocol counts.
5. Parse one DNS packet by hand (header, question, answer) and print the query name.
6. Pick a working name and a license.

---

## 9. References

- Npcap licensing: <https://npcap.com/oem/redist>, <https://npcap.com/>
- RFCs: <https://www.rfc-editor.org/>

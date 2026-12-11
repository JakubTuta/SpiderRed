# SpiderRed: Roadmap

**Status:** v2 (validated and reordered) · **Date:** 2026-12-01
**One-liner:** A Windows app that shows ordinary people what is happening on their home network (which devices exist, which programs talk to whom) in plain words, and later lets them control it.

The original draft is kept in git history (commit `5f47b5d`, file `network-monitor-plan.md`, later moved to this path). This version replaces it. Why things changed is recorded in [DECISIONS.md](DECISIONS.md).

Milestones are detailed only when they are next. Expand a milestone into tasks when you reach it. Time estimates are guesses for evenings and weekends: expect roughly double.

---

## 1. Scope and ground rules

| Topic | Decision |
|---|---|
| Platform | Windows 10 22H2 / 11 only. Windows-specific code lives in one crate (`spiderred-winnet`) so a later port stays possible. |
| Stack | Rust backend (axum + SQLite), React + TypeScript UI, packed as a Tauri v2 desktop app. |
| Data sources | **Operating-system APIs only** (IP Helper now, ETW later). No packet capture unless a feature truly needs it (needs an ADR). |
| Audience | Ordinary people: no extra hardware, no command line. |
| Language | English only (UI and docs). |
| Data | Local only. No cloud, no telemetry, no packet payloads stored. |

**Ground rules**

- **Observe first.** Nothing blocks or changes anything unless a Windows administrator asks for it (M7). Every rule can be watched first, paused and undone.
- **Fail open.** A crash or a bad rule must never take the household offline.
- **Own network only.** The app is for networks the user owns or administers. Say so in the UI and docs.
- **Metadata, not content.** Store who talked to whom, when and how much. Never payloads.

**Non-goals for now:** Linux/macOS, decrypting HTTPS, cloud sync, a mobile app, acting as a router, anything that actively interferes with other devices (ARP tricks and the like, never in the main build).

---

## 2. What one Windows PC can actually see

On a normal switched home network a PC sees its own traffic, plus broadcasts and multicasts. It does not see other devices' private traffic. Ways to widen the view without extra hardware:

| Source | What it gives | Limits | Milestone |
|---|---|---|---|
| IP Helper APIs (neighbor table, adapters, TCP table) | Devices seen by this PC, this PC's connections per program | Own connections only; neighbors are only those the PC talked to recently | M0 |
| Active discovery (SendARP sweep, mDNS, SSDP, NetBIOS over UDP sockets) | Full device list, names, vendors, types | No traffic volume | M1 |
| UPnP IGD on the router | Whole-home WAN byte counters | Many routers disable UPnP | M1 |
| ETW (Kernel-Network, DNS-Client) | Bytes and domains per program on this PC | Own PC only; needs admin (hence a service) | M2 |
| DNS sensor (this PC is the network's DNS server) | Every domain lookup from every device that uses it | No byte counts; bypassed by hardcoded or encrypted DNS; PC must stay on; many ISP routers lock DHCP DNS | M5 (opt-in) |
| Router integrations (vendor APIs, SNMP, TR-064) | Client lists with names, cable or Wi-Fi, signal. Read-only | Per-router work; many routers and most provider routers keep the interface closed. Only Halny so far | M8 |
| Packet capture (pktmon / Npcap) | SNI, DHCP fingerprints, ARP-spoof detection | Npcap free license: 5 installs, no redistribution; SNI value shrinks with ECH | Parking lot |
| ARP-based interception | Everything, without router access | Fragile, flagged by antivirus, can break networks, ethically sensitive | **Never in the main build** |

---

## 3. Milestones

### M0: Foundation (done)

Repo, CI, standards, and the thinnest end-to-end slice: Tauri window → React UI → HTTP/SSE → axum → SQLite + Windows IP Helper.

- [x] Repo, licenses, docs, CLAUDE.md, README
- [x] Rust workspace (`core`, `winnet`, `store`, `server`, `service`) and Tauri desktop crate
- [x] Network summary (adapter, this PC's IP, router, DNS)
- [x] LAN devices from the neighbor table, saved in SQLite, rename persists
- [x] This PC's connections grouped by program
- [x] Live updates through SSE
- [x] Tray icon, close-to-tray, single instance
- [x] CI green (fmt, clippy, tests, cargo-deny, web lint/typecheck/tests/build)

### M1: Discover (done)

- [x] SendARP sweep of the local subnet (opt-in, rate-limited)
- [x] mDNS, SSDP, NetBIOS name discovery over UDP sockets (SSDP descriptions also use LAN HTTP, ADR-017)
- [x] Reverse DNS, IEEE OUI vendor lookup (bundled, license-checked), device type heuristics
- [x] UPnP IGD: whole-home WAN counters
- [x] Presence (online/offline) and a tray toast for a new device
- [x] Device merge for MAC randomization (private-MAC bit detection, manual merge)

### M2: This PC in depth (4–6 weeks)

Order is forced by ADR-010: the token comes before anything runs elevated, the service before ETW.

- [x] Local API token (ADR-019): every request carries `Authorization: Bearer`, fetch-based live updates
- [x] Backend as a Windows Service (ADR-020): LocalSystem, per-machine installer, desktop connects to it and falls back to an in-process backend. `bun run smoke:install` passed on a real PC on 2026-12-04 (install, service running and answering, data folder closed to users, uninstall). The release workflow repeats it on a clean runner (M6)
- [x] ETW Kernel-Network (ADR-021): bytes per program. `ferrisetw` evaluated and rejected, raw `windows` crate. The elevated test passed against real traffic on 2026-12-04, remote address direction included (ADR-023)
- [x] ETW DNS-Client: domains per program
- [x] DNS → IP correlation so connections show names, not addresses

### M3: History (4–6 weeks)

- [x] Rollups (1 minute / 1 hour / 1 day), retention settings, database size cap
- [x] Timelines and top-N views
- [x] Soak tests; budgets: under ~2% CPU and ~150 MB RAM on a typical home network. 30 minutes not elevated: 0.14% of one core and 17.6 MB. 30 minutes elevated, with ETW: 0.17% of one core and 24.0 MB. A simulated busy year uses 58 MB of the 105 MB cap

### M4: Translate polish (done)

Plain language starts in M0 and continues every milestone. This milestone adds:

- [x] Service directory (what is "Microsoft Edge Update"? what is a CDN?): hand-written lists of programs and websites, plus what a program file says about itself (ADR-025)
- [x] Insights engine, report cards, weekly digest: "Your week" at the top of Home, "Worth a look", and a weekly Windows notification that is off by default (ADR-026)
- [x] Onboarding and glossary: a welcome for each Windows user and a Help page with the words explained

Not yet seen on a real PC: the Monday notification with the desktop app in the tray, and file descriptions of programs from several vendors. The rules and the Windows calls are tested.

### M5: DNS sensor, opt-in and advanced (built, not yet tried on a real network)

- [x] DNS forwarder, log-only: a hand-written relay, no `hickory` (ADR-027)
- [x] Router-compatibility wizard: a four-step setup that says what to set in the router and checks that a device asked. It cannot read the router, so "my router cannot do this" is a button, not a test
- [x] Safety rails: fail open, backup name server, a warning when the PC sleeps (no keep-awake, ADR-027), health page
- [x] Coverage indicator: devices that asked and did not ask, devices that look up an encrypted-lookup service, and an IPv6 name server on this PC

Seen on a real PC on 2026-12-04: the firewall rules (the elevated test passes, and the installed service added and removed both rules and the listener on port 53 with the switch), and `nslookup` against this PC. Not yet seen on a real network: a router that hands out this PC, and a phone that asks through it. The relay, the limits and the counting are tested against a fake name server.

### M6: Ship (3–5 weeks)

- [x] Tauri NSIS installer (per-user, desktop icon, optional autostart) built early in M0; M6 extends it to install the service
- [ ] Updater (ADR-028): built. A daily look and **Check now** in Settings, install only on a click, every installer checked against a public key in the app, a release workflow that makes a draft release with `latest.json`. Not yet tried against a real release: it needs the update key (public key in `apps/desktop/tauri.conf.json`, private key in the GitHub secrets) and two published versions
- [ ] Code signing: wired through `SPIDERRED_SIGN_COMMAND`, waiting for a certificate (Azure Artifact Signing is **not** available to EU individuals: use an OV certificate or a registered organization; EV no longer bypasses SmartScreen). Releases are unsigned until then
- [ ] AV submissions: the steps are in `docs/DEVELOPMENT.md` (**Antivirus submissions**). Done for each release, so none yet
- [ ] First public release: repository public, private vulnerability reporting on, dry run of the release workflow green (it runs `bun run smoke:install` on a clean runner), draft published
- [x] Hardening review, `SECURITY.md` (ADR-029): the service no longer needs the Visual C++ runtime, the data folder and the service are checked before they are trusted, updates keep autostart, actions are pinned, `bun audit` is part of the check

### M7: Manage (built, tried on one real PC, not yet on a real network)

- [x] Safety rails first: watch-only rules, a preview from history, pause (15 minutes, an hour, until switched on; also in the tray), undo of the newest change, programs and names that are never blocked, a crash-loop guard, limits on the number of rules, and administrators only (ADR-030)
- [x] Per-program blocking with the Windows Filtering Platform in a dynamic session, so a crash, a kill or an uninstall drops every block (ADR-031). A rule is by program name and covers every copy. Timers and weekly schedules
- [x] DNS filtering in the home name server: a rule for every device or one device, always-allow rules, watch-only counts (ADR-032)
- [x] Block lists: a fixed catalog of three, downloaded by the service, license shown, watch first (ADR-033)

Seen on a real PC on 2026-12-04, from an elevated shell, with the installed service (details in `docs/DEVELOPMENT.md`): the elevated test `cargo test -p spiderred-winnet --test wfp -- --ignored` passes, a connection that was open before a rule is cut within about a second, a program rule blocks under the service account and lifts at once when the service is killed, the crash-loop guard starts blocking paused after real crashes, pause, resume and undo work, an account that is not an administrator is read-only, an administrator account that is not elevated is accepted, the three real lists pass the strict reader and filter real `nslookup` questions (`0.0.0.0` and `::`), and a website rule blocks and is undone.

Not yet seen: the administrator check from the app's real window (WebView2) rather than a plain program with the same token, a real router with a phone that asks this PC, how a third-party firewall interacts with the blocks, and the blocks under a second signed-in user. The rest is tested against fakes.

### M8: Devices and routers (built, not tried on a real router or phone)

- [x] Block the whole internet of one device through the home name server, as a rule that can be watched first, timed, paused and undone like the others. It works with any router (ADR-034)
- [x] Set a device's name server by hand, with steps for Windows, Android, iPhone and iPad, Mac, and TVs and consoles, for routers that do not let the name server be changed
- [x] An ADR for the router connector, its credentials and where they are kept (ADR-035)
- [x] A read-only connector framework with one connector, Halny (REST API v2): client list with names, cable or Wi-Fi, band and signal. The password is sealed with Windows data protection
- [ ] **Try the Halny connector on a real Halny that answers on port 48626.** The author's router is managed by the internet provider and answers only name lookups, so only the failure path was seen
- [ ] Try a device rule on a real phone that uses this PC for names

Dropped from the first plan: per-device counters from the router (the Halny interface has none for a device). Blocking at the router moved to the parking lot.

### M9: See it live

Chosen after the review of 2026-12-09. Order is by value to the person at the PC. Every slice has its own tests and ADR where a rule moves.

- [x] Live speed of this PC and the whole home, every 2 seconds, last 10 minutes, on Home (ADR-040)
- [x] Connection quality: delay, jitter and lost packets to the router and to the name server this PC uses (ADR-041)
- [x] Speed test from the app, on a click (ADR-042)
- [x] Live feed of what is happening, metadata only, in memory (ADR-043)
- [x] Device page: every name and address of one device, and a **Search now** button (ADR-044)
- [x] Ad blocker as one switch, with counts per day and "Why is this blocked?" (ADR-045)
- [x] A larger directory of services, website names grouped by owner, and ads named from the block lists (ADR-046)

### M10: New look

The web app rebuilt from a Claude Design handoff (ADR-047). Behavior and ground rules are the same.

- [x] Design tokens, Segoe UI Variable, own icon set and a kit of reusable parts (`components/kit/`)
- [x] New shell: menu, bottom status bar with theme toggle and alerts, helper card, redirects for old paths
- [x] `Connection.service` and `BlockedStats.buckets` for the new screens
- [x] Home, Devices (map and list, device page), Programs, Speed and quality, Live feed, The past
- [x] Blocking: one page, one three-step rule window, setup guide as a window
- [x] Learn, the welcome tour, Settings
- [x] Charts drawn by hand; `recharts` removed

### Parking lot

A flat tray icon (16 to 32 px), then switch the app and installer icon to the new mask · Wi-Fi signal and link speed of this PC in the connection quality card (`WlanQueryInterface`) · Read the router's uptime (`GetStatusInfo`) so a router restart is never mistaken for a counter wrap · Split a merged device again (undo for **Same device as…**) · Suggest merges automatically · Name the services that run inside `svchost` · Check that a program named like a Windows program runs from the Windows folder before trusting its name · A "this week so far" card (today is left out of Your week) · Pause monitoring · Per-device data use (needs the router or packet capture) · Packet capture (pktmon / Npcap) for SNI, DHCP fingerprints and ARP-spoof detection · Linux/macOS · MCP server · OTLP export · ARP interception (never in the main build). From M7: rules by directory service ("block all games") · Blocked counts for programs from WFP net events · Who changed what, for a PC that several people run · Redo after an undo · Change the timing of a rule that exists · Custom list addresses and lists of your own (needs its own ADR) · **Block…** from the Past view of Usage. From M8: more router connectors, each with its own fixture and the rules of ADR-035 (FRITZ!Box TR-064 · MikroTik REST · OpenWrt ubus · TP-Link · Orange Funbox · Netgear · ASUS) · A connector that offers `https` and pins the certificate it saw · Block a device at the router (survives a crash of SpiderRed, so it needs its own ADR about ground rule 2, "fail open").

---

## 4. Validation notes (why the order changed)

- Npcap-first was unnecessary: OS APIs give programs, bytes and domains. Npcap is a kernel NDIS driver with no process attribution and a restrictive free license (5 installs, no redistribution, OEM about 60–80k USD).
- Storage moves earlier: a device inventory needs persistence from the start.
- "Translate" is the product's differentiator against GlassWire, Portmaster, Fing, Pi-hole and AdGuard Home, so it runs through every milestone instead of waiting for month 5.
- The DNS sensor is fragile (ISP routers, single point of failure, bypasses), so it is opt-in and later.
- TLS SNI is losing value (ECH on by default in Chrome and Firefox, most Cloudflare sites).
- 5–8 months to a public beta is optimistic. Expect about twice that.

---

## 5. Cross-cutting concerns

- **Testing:** pure logic in `spiderred-core` is unit-tested; the OS layer is behind small traits (`NetReader`, `LanProbe`, `DnsHost`, …) with one fake for tests; Windows-specific code gets a smoke test on `windows-latest`.
- **Performance budgets:** see M3.
- **Security and privacy:** loopback-only API with `Host`/`Origin` checks; token before any elevated service; retention defaults decided in M3; easy "delete all data" and "pause monitoring"; no telemetry; a visible notice that household activity is visible to whoever runs the app.
- **Windows specifics:** support Windows 10 22H2 and 11; WebView2 is required (present on 11, installer bootstraps it on 10).
- **Dev workflow:** Conventional Commits, CI required, a release per milestone, `CHANGELOG.md`.

---

## 6. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| Code signing, SmartScreen, Smart App Control, antivirus false positives | Users cannot install or run it | Budget for an OV certificate, winget, AV submissions, keep scary techniques out of the main build |
| PC sleeps while it is the DNS server (M5) | Whole home loses name resolution | Opt-in only, secondary DNS, sleep and battery warnings, fail open (a lookup nobody answers gets "server failure" at once) |
| Encrypted DNS, ECH, QUIC | Domain visibility shrinks | ETW DNS-Client on this PC, honest "unknown" labels |
| MAC randomization | Duplicate devices | Private-MAC detection, merge heuristics, manual merge |
| Dataset licenses (vendor lists, GeoIP, tracker lists) | Cannot bundle data | Check each license; prefer permissive; allow user-supplied data |
| Privacy and legal (guests, household, EU data protection) | Liability and trust | Local-only, minimal retention, no payloads, visible notice. Get legal advice before a wide release (this is not legal advice) |
| Resource use | Users uninstall a laggy monitor | Budgets and soak tests from M3 |
| Scope creep | Project stalls | Done-criteria per milestone, parking lot |

**Open decisions:** project name (SpiderRed is a working name) · monetization · which router to support first · update mechanism. (Retention default decided in M3: 30 days, ADR-022.)

---

## 7. Learning track

| Milestone | Concepts | Hands-on |
|---|---|---|
| M0 | IP, ARP, TCP, Windows IP Helper | Compare `arp -a` and `netstat -ano` with the app |
| M1 | mDNS, SSDP, DHCP, OUI, MAC randomization | Watch discovery in Wireshark |
| M2 | ETW providers, services, token auth | `logman query providers` |
| M3 | Rollups, SQLite WAL, retention | Replay a day of data, measure |
| M5 | Recursive vs forwarding DNS, TTL, DHCP option 6, IPv6 RA | Run the sensor and watch a phone |
| M7 | Firewall APIs (WFP), DNS filtering | Watch a rule first, pause it, undo it |
| M8 | Router APIs, DNS-based device blocks | Try it with `curl` first, then watch before enforcing |
| M9 | Interface counters, ICMP echo, live charts | Download a large file and watch the chart; compare with Task Manager |

**Reading:** *Computer Networking: A Top-Down Approach* (Kurose and Ross), Julia Evans' networking and DNS zines, RFCs only when a step needs them: 826 (ARP), 1035 (DNS), 2131 (DHCP), 6762 (mDNS), 9293 (TCP).

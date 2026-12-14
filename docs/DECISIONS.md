# Decisions (ADRs)

One entry per decision, in technical language. To change a decision, add a new ADR and mark the old one `Superseded by ADR-NNN`. Numbers are stable: code and docs cite them. There is no ADR-038.

The log was condensed once (ADR-036). The full original text, with all context and amendments, is in git history at commit `89b1269`.

---

## ADR-001: Rust backend, React frontend, bun

**Accepted.** Backend in Rust (edition 2024, pinned toolchain). Frontend in React 19 and TypeScript (Vite, TanStack Router and Query, Tailwind v4, shadcn/ui). Bun is the package manager and script runner; root `package.json` scripts are the task runner. Two toolchains, one command (`bun run check`).

## ADR-002: Tauri v2 shell; the backend speaks HTTP and SSE on 127.0.0.1

**Accepted.** The UI is a Tauri app. `spiderred-server` (axum) serves JSON and Server-Sent Events on loopback, so there is one API for the app, browser development and tests, and no Tauri IPC for data. It runs in the app process, in the console binary `spiderred-service`, or as the Windows Service (ADR-020). Needs `Host` and `Origin` checks (ADR-010).

## ADR-003: OS APIs only, no packet capture

**Accepted.** Npcap is a driver, has no process attribution, and its free license allows 5 installs and no redistribution. IP Helper and ETW give programs, bytes and names. Packet capture (pktmon, Npcap, WinDivert) needs a new ADR. Cost: no SNI, no other devices' unicast traffic.

## ADR-004: English only

**Accepted.** UI, docs, code and commits are English. No i18n library.

## ADR-005: License MIT OR Apache-2.0

**Accepted.** Dual license, the Rust default. Dependencies must pass `cargo deny` (`deny.toml`).

## ADR-006: SQLite with rusqlite, embedded migrations

**Accepted.** `rusqlite` (bundled) and `rusqlite_migration` with SQL files in the binary. WAL, `foreign_keys=ON`, `busy_timeout=5000`, `STRICT` tables, append-only migrations. Async code goes through `spawn_blocking`.

**Amended.** The store has one writer connection and one read-only connection (`SQLITE_OPEN_READ_ONLY`). Reads (a year of history, `list_devices`) no longer wait for the minute flush or for trimming.

## ADR-007: Wire types are generated from Rust with ts-rs

**Accepted.** Every API type is defined once in `spiderred-core::api` with `#[derive(Serialize, TS)]`. TypeScript goes to `web/src/api/generated/` (`bun run gen:types`) and is checked in. CI fails on drift. No hand-written API types.

## ADR-008: SSE invalidates, REST is the source of truth

**Accepted.** `GET /api/v1/events` sends `<resource>.changed` events with no data. The UI invalidates the matching queries and refetches. Reconnecting just refetches. `live.changed` carries a small payload (ADR-040).

## ADR-009: Device identity is the MAC address

**Accepted.** A device is keyed by its lowercase MAC. IPv4 and IPv6 neighbors with one MAC are one device. A locally administered MAC (`mac[0] & 0x02`) is shown as a "private address". "Same device as…" merges devices that rotate MACs.

## ADR-010: Loopback, `Host` and `Origin` checks

**Accepted.** The API binds to loopback only. `Host` must be `127.0.0.1:<port>` or `localhost:<port>` (against DNS rebinding). `Origin` must be on an allowlist (`http://tauri.localhost`, plus `http://localhost:5173` in debug builds). The "no token" part is superseded by ADR-019.

## ADR-011: New listeners and outbound calls need an ADR

**Accepted.** The app listens on `127.0.0.1` and calls no outside address without an ADR. Exceptions so far: LAN discovery (ADR-015, ADR-017), the DNS sensor listener (ADR-027), the version check by the app (ADR-028), block list downloads by the service (ADR-033), and the router connector (ADR-035).

## ADR-012: Windows FFI is confined to one crate

**Accepted.** `unsafe` and the `windows` crate live only in `spiderred-winnet/src/ffi/`, each block with a `// SAFETY:` comment. Every other crate has `#![forbid(unsafe_code)]`. `spiderred-server` gets the OS layer as a `core::host::Host` and never imports `spiderred-winnet`.

**Amended.** The OS layer is six small traits (`NetReader`, `LanProbe`, `DnsHost`, `CallerCheck`, `SecretBox`, `ProgramBlocker`), not one. `Host` holds `NetReader` and `LanProbe` always and a `ServiceHost` (`DnsHost`, `SecretBox`, `ProgramBlocker`, `CallerCheck`, `HttpsFetch`) only inside the Windows Service. A part that needs the service checks `host.service.is_none()`, so there is no mode flag to keep in step. Errors are typed (`NetSourceError`, `StoreError`, one `TaskFailed` variant for a dead blocking thread), never strings. Tests that need real Windows are `#[ignore]` and run on every push in the `elevated` CI job (a hosted runner is an administrator).

## ADR-013: Time with jiff, not chrono

**Accepted.** `jiff::Timestamp` in code, integer Unix milliseconds in SQLite, RFC 3339 on the wire. `chrono` is unmaintained (RUSTSEC-2026-0543) and stays out of the tree.

## ADR-014: Installer, and autostart is opt-in

**Accepted.** A Tauri NSIS installer with the WebView2 bootstrapper, a desktop shortcut option, and a wizard checkbox "Start SpiderRed when I sign in" (off on a first install) that writes a `Run` entry starting the app with `--minimized`. Silent installs never add autostart. The per-user mode is superseded by ADR-020 (per machine). Signing is wired and waits for a certificate (ADR-028).

## ADR-015: LAN-only active discovery

**Accepted.** One setting, "Search my network", gates all active discovery.

- **Destinations:** only the primary adapter's private IPv4 subnet, the mDNS and SSDP multicast groups, the subnet broadcast (NetBIOS), the router, and LAN DNS servers. The code checks `ip_scope(..) == IpScope::Lan` before each send.
- **Methods:** ARP (`SendARP`), mDNS, SSDP and NetBIOS name queries, reverse DNS to LAN servers only, UPnP IGD to the router.
- **Sockets:** UDP on ephemeral ports, closed after the query window. No listener beyond loopback.
- **Limits:** 8 probes in flight, 20 ms between probes, at most 1,024 addresses per sweep (a subnet wider than /22 is swept in this PC's /24 only, and Settings says so), one sweep per 5 minutes. A sweep starts on the off-to-on edge of the setting, then on the timer, and on a press of **Search now**, once a minute at most (ADR-044). Gateway, counters and "who may ask the DNS sensor" use the whole subnet, not the swept /24.
- **Home network only:** a sweep runs only where the default gateway's MAC equals the remembered one (`home_network`). The first network swept is remembered. On another router nothing is swept and the UI offers "This is my network" (`POST /api/v1/network/home`, open to every user).
- **Data:** metadata only, nothing leaves the LAN.

A /24 sweep is about 254 ARP packets per 5 minutes. A new discovery method or destination class needs an ADR. Default is on for a new install (ADR-039).

## ADR-016: Work directly on main

**Accepted.** One developer. Commit to `main` only when `bun run check` passes, one logical change per commit, no feature branches, push as a separate step. Revert with `git revert`.

## ADR-017: LAN HTTP for UPnP

**Accepted.** Amends ADR-015: "Search my network" may open short outbound HTTP/1.1 connections.

- **Destinations:** the `LOCATION` of a device that answered SSDP, when its host is the address that answered and is in this PC's private subnet; and the router's UPnP control URL when its host is the default gateway. IPv4 literals only, scheme `http`, so no name lookups.
- **Requests:** `GET` of a description; for the router, the standard "get total bytes received/sent" `POST`. Nothing is ever changed on a device.
- **Limits:** no redirects, 64 KB per answer, 3 s per exchange, 4 at once, a description cached for 1 hour (10 minutes after a failure).
- **Router counters** are 32-bit on many routers. A drop from the top half of the range counts as a wrap only when the implied speed is at most 4× the last speed plus 50 Mbit/s and never above 10 Gbit/s; otherwise it is a router reset.

A malicious description can only fill its own name field (cleaned, 64 characters).

## ADR-018: Bundled IEEE OUI list (MA-L)

**Accepted.** `crates/core/data/oui.tsv` holds the MA-L assignments (public domain per IEEE), read with `include_str!`. `bun run data:oui` refreshes it by hand before a release; the app never downloads it. Used only for display and kind guessing. Private and group addresses get no maker. IEEE names are shortened for display ("Samsung"). About 2 MB. A maker is a hint: the UI says "Made by" about the chip.

## ADR-019: Local API token

**Accepted.** Supersedes the "no token" part of ADR-010.

- 256 random bits from the OS, 64 hex characters, new on every backend start, never stored, logged or put in a URL.
- Every `/api/v1` request needs `Authorization: Bearer <token>`, except the CORS preflight. Missing or wrong: 401 problem+json. Constant-time compare.
- Layers, outside in: `Host`/`Origin` guard, CORS, token, routes.
- `EventSource` cannot send headers, so the UI reads the SSE stream with `fetch`.
- The desktop app that runs its own backend hands the token over through a Tauri command. A backend without the app writes `endpoint.json` (port, token); its permissions decide who may read it.

It stops web pages, other accounts (by file permission) and remote sessions. It does not stop a program running as the signed-in user, which can already read what the app shows.

## ADR-020: The backend runs as a Windows Service

**Accepted.** Supersedes the per-user installer of ADR-014.

- **Why:** per-program traffic (ETW Kernel-Network) needs administrator rights. A service starts with Windows, has no window and can hold them.
- **The service:** `SpiderRed`, `spiderred-service.exe service`, `LocalSystem`, automatic start, restart after 5, 15 and 60 s, only `SeChangeNotifyPrivilege` kept. Loopback only (ADR-011). It writes `endpoint.json` with a DACL that lets interactive users read that one file.
- **Data and log:** in `<install folder>\data` (ADR-037). The log rotates at 5 MB, at start and while running.
- **Alerts:** a service in session 0 cannot show notifications. New-device alerts sit in a short list behind `GET /api/v1/alerts?after=<id>` and the desktop app polls it.
  - *Amendment:* an alert carries `link` (`AlertLink`: a device, the device list, Blocking or The past). The app puts it on the toast and, when Windows reports a click (`tap`, only while the toast is on screen), shows the window and dispatches the `spiderred:open-page` DOM event with a path that the web app checks against a short list before it navigates.
- **The desktop app** finds the service from `endpoint.json` and `GET /api/v1/health`. If the service is installed but silent, the app does not start a second backend: the window shows "the background helper is not running" and asks again, so it comes back to the same data. Only when the service is not installed does the app run the backend in its own process, with its own database in `%LOCALAPPDATA%` (fail open, without per-program traffic). Debug builds always run in process unless `SPIDERRED_USE_SERVICE=1`. `/health` says `service` or `inProcess`.
- **Installer:** per machine, one administrator prompt, installs and starts the service, uninstall removes it.
- **Dependency:** `windows-service` (MIT OR Apache-2.0).

`endpoint.json` is readable by every signed-in user of the PC (one household); the token keeps out web pages and remote sessions.

## ADR-021: Per-program traffic from ETW

**Accepted.** No packet contents: sizes, addresses and owning process only.

- **Providers:** `Microsoft-Windows-Kernel-Network` `{7DD42A49-5329-4832-8DFD-43D979153A88}` for bytes (events 10, 11, 26, 27, 42, 43, 58, 59: TCP and UDP, v4 and v6; UDP covers QUIC) and `Microsoft-Windows-DNS-Client` `{1C95126E-7EEA-49A9-A3FE-A378B03DDB4D}` event 3008 for names (process, name, answers).
- **One real-time session** named `SpiderRed`, started with the backend, stopped with it, nothing on disk. A stale session from a crash is stopped first.
- **No ETW crate.** `ferrisetw` was rejected (last release June 2024, `unimplemented!()` in its parsing, release profile aborts on panic). The code calls `StartTraceW`, `EnableTraceEx2`, `OpenTraceW`, `ProcessTrace`, `ControlTraceW` through the `windows` crate in `ffi/`. Parsing is pure and bounds-checked in `spiderred-core`; unknown events are skipped; the callback never panics.
- **Kept in memory:** bytes per process and remote address since the last reading, and an address-to-name table for 1 hour (10,000 entries). Loopback is not counted. Names are a guess, and the UI says so.
- **Rights:** Kernel-Network needs administrator rights (Performance Log Users is not enough). DNS-Client does not. They are enabled one by one, so a non-elevated in-process backend still gets names.
- **Fail open:** if the session cannot start, traffic is "unavailable" and nothing else changes.

## ADR-022: History: write-through rollups, retention, size cap

**Accepted.**

- **Kept per bucket:** bytes for this PC, the internet part of it and the whole home (router counters); bytes per program and website name (ADR-023); online time per device; how long SpiderRed itself measured, so "not measured" is never "zero". Never kept: addresses, ports, contents, single connections.
- **Write-through:** the monitor buffers one minute at a time and writes minute, hour and day rows in one transaction, each added to what is there, so the resolutions always agree.
- **Buckets** follow the PC's time zone (read again every hour; UTC with a warning when unknown). A day with a clock change has 23 or 25 hours.
- **Retention:** minute rows 48 hours, hour rows 31 days (or shorter), day rows as the user chooses: 1 week, 1 month (default), 3 months, 1 year. Whole days: "1 week" is the seven days before today plus today. A shorter choice deletes at once.
- **Size cap:** 100 MB of used pages; above it the finest and oldest data goes first. Devices and settings are never trimmed.
- **Names** are stored once and referenced by number. Per minute at most 100 programs and 200 websites are named; the rest counts in the totals.
- **Time per reading** is capped at twice the interval, so a sleeping PC is not "watched". Online time counts only up to the last confirmation.
- **Fail open:** a failed write keeps up to an hour of minutes and retries. **Delete history** (`DELETE /api/v1/history`) clears the buffer and the tables in one step and compacts the file.
- **Privacy:** history shows when people at home were online. The UI and README say so.

## ADR-023: Bytes per website, names on disk

**Accepted.** Amends ADR-021. The trace adds bytes per process and remote address (the destination of a send, the source of a receive; if that names a local address while the other side is on the internet, the internet address is used). At most 8,192 pairs per reading; the overflow counts under `0.0.0.0`. The monitor maps an address to a name with the in-memory table and saves the name, never the address. An address without a name counts for the program and "the internet". Totals per program are exact, per website an estimate (a CDN address goes to the name seen last).

## ADR-024: Charts with shadcn chart and recharts

**Accepted.** `recharts` (MIT) through the shadcn `chart` component, the only new web dependency. Bars for history: an empty bucket stays empty. Live data is a filled line (ADR-040). Every chart has a sentence that says the same in words, colour is never the only signal, and series are at least 3:1 against the card. Small lists are plain elements. The History route is code-split. The root `package.json` pins `react-is` to the React version with `overrides`. Charts have no size in jsdom, so tests check text and labels.

## ADR-025: A directory of common programs and websites

**Accepted.** Three hand-written TSV files in `crates/core/data/`: `services.tsv`, `programs.tsv` (exact lower-case file name), `websites.tsv` (longest ending at a dot). Our own words, MIT OR Apache-2.0, built in, never downloaded; no third-party list. Generic file names (`setup`, `update`) are never listed (a test enforces it). Title up to 40 characters, explanation up to 200 and two sentences, tested for form; a person checks facts. For an unlisted program the Windows layer reads `FileDescription` and `CompanyName` (cleaned, 64 characters) and the UI shows "describes itself as…, SpiderRed has not checked this". If one file name has two descriptions, none is shown. Descriptions live with history and are deleted with it. A sentence can be wrong, so wording stays cautious.

## ADR-026: Insights and the weekly summary

**Accepted.**

- **Rules, not scores:** pure functions in `spiderred-core::insights`, at most five items, named thresholds, no learning. Tone is `news` or `tip`, never a warning. An item links to one fixed page. Wording is built in Rust (`plain`), so the card and the notification agree.
- **The week:** the 7 whole local days before today, compared with the 7 before **per measured hour**. A comparison needs at least 2 watched days in both weeks and this PC measured; otherwise the report says why (`notKept`, `tooLittleMeasured`). No invented percentages.
- `GET /api/v1/insights` answers `{ week, items }`. It shows as "Your week" and "Worth a look" on Home.
- **Weekly notification:** a Settings switch, off by default. At most once per week (Monday 00:00 local start), between 09:00 and 21:00, only while the desktop app polls alerts. The week is marked sent before the notification is queued (a lost one beats a repeated one). Switching on marks the current week. A week watched less than a day is skipped. No new listener or call.

## ADR-027: The DNS sensor

**Accepted.** The PC becomes the home's DNS server so it can see which names each device asks for. Opt-in and advanced.

- **Switch** in Settings, off by default, with a wizard. SpiderRed never changes the router; the user does, and the wizard shows how to undo it. Switching it needs a Windows administrator (ADR-030).
- **Service only.** In-process answers 422 `needs-service`.
- **Listener:** UDP and TCP port 53 on this PC's private IPv4 address of the primary adapter, bound exclusively. Never `0.0.0.0`, IPv6 or loopback. Rebound when the address changes, closed when offline or off.
- **Who may ask:** this PC and the devices of its own private subnet. Everything else is dropped, so it is never an open resolver.
- **A relay, not a resolver.** No cache. The question goes on and the answer comes back unchanged except for the message id (new random id per UDP lookup, answer accepted only from that upstream with the same id and question). A TC bit goes back as it is.
- **Upstream:** the IPv4 DNS servers this PC uses, minus its own addresses, at most four; the next is asked after 400 ms, the first valid answer wins, after 2 s the device gets SERVFAIL. If none, the router. Nothing is configured.
- **Fail open:** no upstream answers means SERVFAIL at once, never silence. Limits: 256 lookups in flight, 32 per client, 16 TCP connections, 4 TCP per client. Broken packets are dropped; an oversized datagram does not stall the loop. Nothing waits for the database or UI.
- **Firewall:** two inbound rules (UDP and TCP 53) for the service program, local subnet, Private and Domain profiles, removed when off and on uninstall. A Public network gets a warning.
- **Self-test:** at start and every 5 minutes it asks its own address for `spiderred-check.invalid`; it restarts after 2 failures. Never counted.
- **Kept:** counts only. Per hour and day, lookups per device and name (500 pairs per minute; `*.arpa`, dotless names and the self-test are not named); per minute, hour and day, how long the sensor ran. Never the time of a lookup, answers, record types. Names are never logged. Same retention as history.
- **Coverage:** the UI shows which online devices asked in the last 24 hours and which did not (own DNS server, no renewed lease, encrypted DNS from `encrypted_dns.tsv`, or an IPv6 DNS server on the PC). It never claims to see everything.
- **No keep-awake.** Windows sleep is not changed; the UI warns when the PC has a battery or sleeps and says devices use their backup DNS meanwhile.
- **No `hickory`:** it re-resolves instead of relaying. The relay is hand-written on `tokio`.

The PC must stay on. The router's own setting is the only way to send devices here, and many ISP routers lock it (a by-hand guide per device exists). Port 53 may be taken (Internet Connection Sharing, hotspot, VM networks).

## ADR-028: Looking for new versions

**Accepted.** Amends ADR-011.

- **Who:** only the desktop app, as the signed-in user. The service makes no call for this.
- **What:** one HTTPS `GET` of `https://github.com/JakubTuta/SpiderRed/releases/latest/download/latest.json`; **Install** downloads the named installer from the same releases. No other address.
- **When:** 2 minutes after start, then every 24 hours, and on **Check now**. Failures are silent. **Check for new versions** in Settings is on by default; off means no call by itself. Debug builds do not look unless `SPIDERRED_CHECK_UPDATES=1` (and `SPIDERRED_UPDATE_ENDPOINT` for a fake server).
- **Sent:** an ordinary request for a fixed address, no cookies, nothing about the PC.
- **Never by itself:** one notification per version and a card in Settings. Installing needs a click and Windows asks for administrator permission.
- **Trust:** every installer carries a minisign signature checked against the public key in `tauri.conf.json`; TLS is required; the version must be newer and the signature must name it (`requireSignedVersion`); the installer must come from this project's GitHub releases. This is separate from Authenticode (SmartScreen). The private key lives outside the repository; if lost, people download the next version by hand.
- An update stops the service before replacing the file, restarts it, and keeps autostart. Fail open: a failed check, download or signature changes nothing.
- Dependency: `tauri-plugin-updater`.

## ADR-029: Check the listener before sending the token

**Accepted.** After reading `endpoint.json` the app asks Windows which process listens on that loopback port and which process the `SpiderRed` service is, and sends the token only when they are the same. Otherwise it ignores the file and stays in process (ADR-020). A program running as the signed-in user can still read the token (ADR-019). The `%ProgramData%` folder handling of this ADR is superseded by ADR-037; of it, only the owner and reparse-point check of the data folder remains.

## ADR-030: Control is opt-in and reversible

**Accepted.** Replaces the old "observe only" rule. Ground rule 1: nothing blocks or changes network behavior unless a Windows administrator asked for it. Every rule can be watched first, paused and undone.

- **Administrators only.** Every request that makes, changes or removes a rule, pauses, undoes, changes a list or switches the DNS sensor needs the sender to be a Windows administrator. The service finds the sender from the loopback connection (peer address and port, owning process, token groups). Members of Administrators pass, including an unelevated administrator whose group is "deny only". Everybody else, and anything unknown, gets 403 `needs-admin`. Reading is open. The token (ADR-019) is not proof of rights.
- **Service only.** The in-process backend answers 422 `needs-service`.
- **Watch first.** A rule can be watch-only: it counts what it would have done. A preview from existing history ("used 4.2 GB last week") comes with it.
- **Pause** for 15 minutes, an hour or until switched on; it removes every block and keeps the rules.
- **Undo** works on the newest of the last 50 changes only; changes are written in plain words. Pauses are not undone, they have **Switch on**.
- **Timing:** always, until a moment, or weekly days and a time window (also over midnight), on this PC's clock.
- **Protected programs** are never blocked: Windows, security and updates programs from the directory, a fixed list (`svchost`, `lsass`, `csrss`, `winlogon`, `dwm`, Defender, Windows Update, SpiderRed itself, WebView2), the three non-program names, files in the Windows folder or SpiderRed's folder. Answer: 422 `protected`.
- **Never-blocked names** (`crates/core/data/never_block.tsv`: connectivity checks, time, updates, list hosts), dotless names and reverse lookups. A rule naming one is refused; a list naming one is applied without it. A name that many owners share (public suffix, ADR-033) is refused too.
- **Caps:** 200 rules, 50 program rules, 50 device rules, 8 names per rule, 16 files per program name.
- **Crash-loop guard:** the service writes a mark at start and removes it on a clean stop. Two unclean starts within ten minutes start blocking **paused**, with an alert.
- **Fail open:** program blocks end with the service (ADR-031); the name filter is in memory and relays unchanged if it cannot be built (ADR-032); a failure to set a block is shown and retried, never half-kept.

A program rule matches the file name, so a renamed program escapes it. A file never seen is not blocked until it uses the network once.

## ADR-031: Program blocks use WFP in a dynamic session

**Accepted.** The Windows Firewall API stores rules that survive a dead service, which breaks fail open. A driver is out of scope (ADR-003). So: the Windows Filtering Platform with `FWPM_SESSION_FLAG_DYNAMIC`.

- The session's provider, sublayer and filters vanish when the session ends: service stop, kill, crash, uninstall, or an empty set of blocks. Nothing is written for good.
- Four filters per file (`ALE_AUTH_CONNECT` and `ALE_AUTH_RECV_ACCEPT`, IPv4 and IPv6), action block, conditions: the file's application id and "not loopback", so a program's own helpers keep working.
- A rule on a name covers every file seen with that name (at most 16). A file in the Windows or SpiderRed folder is never sent to WFP (`path_is_protected`). Results: blocked, protected, missing (retried each minute), failed.
- One `FwpmTransactionBegin0`/`Commit0` per change; on any failure the old blocks stay and the Blocker shows "Blocking is not working" and retries after a minute.
- Highest sublayer weight. A third-party firewall with a hard permit can still win: blocks are best effort and the page says so.
- Needs administrator rights (the service has them). `windows` features `Win32_NetworkManagement_WindowsFilteringPlatform` and `Win32_System_Rpc`; no new crate. `blocks.rs` plans changes in safe code over an `Engine` trait tested with a fake; `ffi/wfp.rs` makes the calls.

A watch-only rule on a program blocks nothing and shows the last week's use (counting would need WFP net events and more rights). Killing the service lifts every block at once.

## ADR-032: The DNS sensor answers "no" for a blocked website

**Accepted.** Amends ADR-027: the relay no longer passes every lookup unchanged. Works only where the sensor works, in the service.

- **A website rule** has up to 8 names, a scope (home or one device), an action (block or allow), a mode (watch or on) and a timing. A name covers itself and every name below it, except hosts-file lines (ADR-033), which name one host.
- **Verdict order, first match decides:** never-blocked name → relay; allow rule for the device, then home → relay; block rule for the device, then home → block; block list → block (a list's `@@` exceptions free a name from that list only); else relay.
- **Watch-only** rules and lists never change the answer; if nothing else blocks, each matching watched rule or list counts one "would have blocked".
- **Blocked answer:** `A` is `0.0.0.0`, `AAAA` is `::`, TTL 60 s; other types get "no such record" with no data. Not `NXDOMAIN`, because some programs react by trying another DNS server. The answer echoes a minimal OPT record when the query had one (RFC 6891).
- **Nothing waits for the filter.** The verdict is a few binary searches on sorted names (about 25 bytes a name, 400,000 names about 10 MB). A blocked lookup is answered at once, takes no queue place and never reaches an upstream. It still counts as a lookup.
- **Fail open.** The filter is a snapshot the Blocker builds and swaps in whole through a channel. If it cannot be built the old one stays; if an answer cannot be built the lookup is relayed. Pause and the crash guard swap in an empty filter.
- **Counted:** per rule and list, lookups blocked and would-have-blocked, in memory, saved once a minute and at stop. No name, device or time. How many lookups were blocked is also kept in the lookup rows (ADR-045).
- **Honest limits:** a device with its own DNS server, encrypted DNS, an app connecting to a fixed address, or a phone with a new private MAC is not stopped. The UI says "blocks names for devices that ask this PC", never "blocks the internet".

## ADR-033: Block lists are downloaded by the service

**Accepted.** Amends ADR-011 and ADR-028.

- **Who:** only the service, through WinHTTP (`HttpsFetch` trait in `spiderred-core`; `WinHttpFetch` in `spiderred-winnet`; a fake in tests; feature `Win32_Networking_WinHttp`, no new crate). The app uploads nothing (the first version did, and lists refreshed only while an administrator had the app open).
- **Which:** a fixed catalog in `spiderred-core::blocklists`: StevenBlack unified hosts (MIT), HaGeZi Multi Light (GPL-3.0), AdGuard DNS filter (GPL-3.0), each at one fixed `https` address. No custom addresses: a request never carries an address or text. Custom lists need their own ADR.
- **Opt-in:** a list is off until an administrator switches it on; nothing is downloaded for an off list. A list can be watched first.
- **When:** one minute after the service starts, then every six hours, for a list that is on and has no copy or a copy older than 7 days; within a minute of switching on; and on **Update now** (`POST /api/v1/block-lists/refresh`, 202, administrator). A failure changes nothing and is retried six hours later. A copy older than 30 days shows as old and is still used.
- **How:** HTTPS only, no redirects, no cookies, no credentials, Windows proxy settings, 60 s total, body refused past 16 MiB. Nothing about the PC or network is sent; the list host sees this PC's address and the time.
- **Strict reading** (`blocklists::parse`): hosts lines, plain names, `||name^` and `@@||name^`. Over 16 MiB, 1,000,000 lines or 400,000 names, or mostly not names, is refused whole and the old copy stays. A byte-order mark is skipped and duplicates count once.
- **Hosts lines name one host** (`0.0.0.0 ads.example.com` blocks that name only). Plain names, `*.name`, `.name` and `||name^` also cover subdomains. A public suffix (`com`, `co.uk`; bundled ICANN section of the Public Suffix List, MPL-2.0 data, `bun run data:psl`) is skipped in lists and refused in rules.
- **Kept:** cleaned names in `<data>/blocklists/<id>.<ms>.txt` (never overwritten; the database row says which is current; a copy that cannot be read is retried after a minute) and a row with state and counts. Names stay out of SQLite. About 9 MB for all three lists.
- **License:** the GPL lists are data the user asks the app to fetch to their own PC, not bundled, not in the repository or installer. The page shows license and makers. This is the author's reasoning, not legal advice. Never bundled because a bundled list is stale the day after release.
- The list hosts are on the never-blocked list.

## ADR-034: A rule can block a device's whole internet, through the DNS sensor

**Accepted.** Amends ADR-030 and ADR-032.

- `RuleSubject::Device { deviceId }` blocks every name the device asks this PC for, as a `NameRule` covering all names (`NameSet::everything`). Allow rules and never-blocked names still win. Watch first, pause, undo, timing and the crash guard apply unchanged.
- The router and This PC are refused (422 `protected`). An unknown device, a second rule for one device, and "allow" for a device are 422 `invalid-rule`. Protection and room are checked inside the store transaction, also on merge and undo.
- Merging devices moves the absorbed device's rules to the kept one, cannot be undone, and needs an administrator when either device has a rule. The router and This PC cannot be merged.
- **Preview:** `GET /api/v1/rules/preview?deviceId=` gives lookups and days seen last week, or says the DNS sensor was not listening.
- **Limits** as ADR-032; the dialog says when a device does not ask this PC, so the block would do nothing yet. SpiderRed does not write to the router: a router-side block survives a crash and needs its own ADR about fail open.

## ADR-035: A router connector reads devices, and only reads

**Accepted.** Amends ADR-017 and ADR-020, and CLAUDE.md section 6 (a write-only field).

- `GET` of one page, never a setting change, reboot or other page. One connector now: Halny REST API v2 (`GET http://<router>:48626/api/v2/lan_hosts_info`, Basic auth, default user `apiuser`), written from the maker's public papers and **not tried on a real Halny**. New kinds add a `ConnectorKind` variant, a module in `spiderred-core::router`, a fixture and a line in each function of `router.rs`.
- **Only from the service, only to the default gateway, only while its MAC equals the one saved at connect time.** Otherwise "another router" and nothing is sent. The reader accepts only the documented array; any other 200 JSON is refused, so a wrong endpoint gets no password saved.
- **Careful with the login:** one try per **Connect**; 401 or 403 stops all asking until reconnect; three other failures park it for ten minutes (backoff resets after success); one read a minute, 5 s, 256 KB. No answer body is ever logged.
- **The password is write-only.** `POST /api/v1/router/connect` tries it once and saves it only if accepted. No endpoint returns it, no log has it, `Debug` hides it. Stored with DPAPI as the service account (feature `Win32_Security_Cryptography`, no new crate). An unreadable secret says "Connect again", not "router refused". An administrator can run as SYSTEM and open it; the claim is that a copy of the data folder is not enough. The factory login hint is shown only to administrators.
- Each entry is a sighting, a hint with source `router`, and a live link (cable or Wi-Fi, band, signal); none of it is history. Connecting and forgetting need an administrator.
- Basic auth over plain `http` can be read by other devices at home; the UI and SECURITY.md say so.

## ADR-036: The ADR log is condensed

**Accepted** (2026-12-10). The earlier log had grown to 16,000 words, with plain-language wording meant for users, and long histories inside each entry. Developer text (ADRs, comments, `DEVELOPMENT.md`) uses normal technical terms; section 9 of CLAUDE.md applies to text users read. Each ADR is now a short statement of what is decided and why, with later amendments folded in. This is the one exception to "never rewrite an accepted ADR"; the original text is in git history (commit `89b1269`).

## ADR-037: Data lives in the install folder, and the folder is closed

**Accepted.** Supersedes the `%ProgramData%` folder of ADR-029 and the data paths of ADR-020.

- **Problem:** the installer never set permissions on the install folder. A folder picked on a data drive inherits "Authenticated Users: Modify", so any account could replace `spiderred-service.exe`, which runs as SYSTEM (shown with a basic-user token in `D:\SpiderRed`).
- **The installer closes the folder before copying** (`NSIS_HOOK_PREINSTALL`): owner Administrators, protected DACL with SYSTEM and Administrators full control and Users read and run, inherited (`icacls /reset /T /C /L` by SID, so it works in every language), except `data`. A folder with other files aborts the install before any change. After copying, ownership goes to Administrators again before the service is installed.
- **All data is in `<install folder>\data\`:** database, logs, block list copies, `endpoint.json`. `data` is SYSTEM and Administrators only; `endpoint.json` also grants read to interactive users. Service and desktop find it as `data` beside their executable (`data_dir_beside`).
- **The service checks the lock at every start, and `install` checks it too:** folder and executable must be owned by SYSTEM, Administrators or TrustedInstaller and no other account may hold a right to change them (DACL read as SDDL, parsed in safe Rust, `winnet::files::check_install_is_locked`). A right that cannot be read counts as a right to change. Fails closed. Debug builds skip it.
- **Data of earlier versions moves in once** with `spiderred-service.exe move-data <folder>` (from `%ProgramData%\SpiderRed`, or the previous install's `data`): copy under a temporary name, rename with the database last, clean up. Skipped when the new data already has a database or the source is not a real folder owned by a trusted account.
- An update keeps `data`; uninstall removes it only when "Delete the application data" is ticked. Moving the install folder moves the data and removes the old program files. The data folder keeps the reparse-point and owner check of ADR-029.
- The in-process backend keeps its database in `%LOCALAPPDATA%`.

A service started from a folder someone later opened up exits with code 1 and logs nothing; the installer reports the same problem at install time.

## ADR-039: "Search my network" is on for a new install

**Accepted.** Amends ADR-015. Finding every device is what people install SpiderRed for, and a sweep is about 250 ARP packets per 5 minutes inside the person's own subnet, only on the remembered home network.

- Migration `0018_search_on_by_default.sql` turns the switch on when the database has no device yet. An install that has run keeps its choice.
- The welcome shows the switch first and already on, with the words that it can be turned off. Devices shows a button whenever it is off.
- `Settings::default()` stays off: it is the fallback when settings cannot be read (fail open).
- The first sweep can start before the welcome is read. The home network check keeps it to one network, and the installer and README say SpiderRed is for your own network.

## ADR-040: Live speed, and events that carry data

**Accepted.** Amends ADR-008 and ADR-024.

- **This PC:** the server reads the counters of the adapter that holds the default route (`GetIfEntry2`, no rights, so it works in every backend) every 2 seconds. `core::live_rates::SpeedReader` turns two readings into bytes per second. It starts again when the adapter changes, a counter goes down or the PC is offline, and never reports a speed from a gap of less than 100 ms.
- **Whole home:** the last router reading (ADR-017) at the time of the tick, so it repeats between router polls. It is empty when the router does not share counters.
- **Kept in memory only:** the last 300 points (10 minutes). Nothing is written to disk. Counters for errors and discards are read for the quality check (planned) and not yet shown.
- `GET /api/v1/live` returns `{ intervalMs, points }`, oldest first. `live.changed` on the event stream carries the new point as JSON (`LivePoint`), the one event with data. Refetching 300 points every 2 seconds for each window would be waste. A reader that missed points (a lagging stream skips them, a reconnection refetches) draws a gap, not a wrong line.
- The web app appends the point to the cached list and keeps 300. It validates the shape, because the text comes from the network.
- Live data is drawn as a filled line. History keeps bars, where an empty bucket must look empty.

*Amendment (10 Dec 2026):* the time between readings is the setting `liveIntervalSecs` (1, 2, 5 or 10 seconds, 2 by default, migration 0022; other values are 422 `invalid_setting`), not a constant of `ServerConfig`. The sampler listens to the settings and, when the time changes, empties the ring and starts a new reading, because points of two different spacings do not make one line. The ring holds ten minutes whatever the spacing (`600 / seconds` points), and the window keeps the same number (`livePointsKept`). The window shows speeds in bytes or in bits; that is a flag of the screen (`screen-flags.ts`), not a setting.

## ADR-041: Connection quality from echo requests

**Accepted.** Amends ADR-011 (a new outbound call) and ADR-015.

- **What is sent:** one ICMP echo request (`IcmpSendEcho`, 32 zero bytes, 1 second timeout, no rights needed, any backend) every 5 seconds to (a) the default gateway and (b) the first IPv4 name server of the adapter that is on the internet. Nothing else is ever asked. When every name server is at home (the router), only (a) is sent. A PC set to a public name server pings that company; the packet carries nothing about the person and the server already sees this PC's address in every lookup.
- **Switch:** `Settings::quality_check`, on by default. Off sends nothing and forgets the window. Open to every user: it reveals nothing and changes no network behavior.
- **Kept:** the last 120 requests per link in memory (10 minutes), and per-minute counts (requests, lost, sum of times, slowest) in `quality_history` as minute, hour and day rows. They follow the history retention, trimming and "Delete history". The writer takes the same gate as the history flush, so a delete is never followed by an older write.
- **Judging** (`core::quality`): at least 6 requests, then loss of 2 % is poor and 10 % bad; the slowest answer of 20 (95th percentile) over 40 / 100 ms is poor / bad for the router and over 120 / 400 ms for the internet. The summary blames the home network first, because the path to the internet includes it.
- **Silent addresses:** an address that never answered since the window started is "silent", not bad, because some routers and servers ignore echo requests. A link that answered and then stopped is bad.
- **Not done:** Wi-Fi signal and link speed of this PC (`WlanQueryInterface`), and the uptime read of ADR-017; both are in the parking lot.

## ADR-042: Speed test from the app, on a click

**Accepted.** Amends ADR-011 (a new outbound call) and ADR-028 (the app makes the calls that a person starts).

- **Who and when:** only the desktop app, only when the person presses **Test my speed**. The service and the in-process backend never run it, and no HTTP endpoint starts it: `speed_test_status` and `start_speed_test` are Tauri commands, as for updates. Nothing runs by itself.
- **What is sent:** `GET https://speed.cloudflare.com/__down?bytes=N` and `POST /__up` with zeros (`application/octet-stream`). No cookie, no account, no identifier, user agent `SpiderRed`. Redirects are not followed. The PC's proxy settings apply.
- **Steps** (`core::speed_test`): the delay is the median of 10 round trips of `bytes=0`, after one that opens the connection, less the time the server says it spent (`cfSpeedEdge` and `cfSpeedWorker` in `Server-Timing`, about 25 ms, which would otherwise show as delay). Download and upload start at 100 kB, and each next step is sized for about 2 seconds on the speed just seen, up to 25 MB. A direction stops after 8 steps, or when its steps took 7 seconds, or at 100 MB, so a test moves at most 200 MB. The speed is the best of the steps that took at least 250 ms, because shorter ones measure the first packets.
- **Risk:** Cloudflare documents these endpoints with a token per request, issued from an account through a server, which a local app cannot have. Without a token they work today (tried on 2026-12-10, downloads of 0 to 25 MB and uploads of 100 B to 1 MB) and open tools use them, but Cloudflare does not promise it. So the provider is one trait (`SpeedProvider`). A refusal (any status that is not 2xx, including 429), a redirect or a file of the wrong size ends the test with "not available right now", and nothing is retried or repeated by itself. If Cloudflare closes the endpoints, the card shows that message until another provider is added behind the trait, with its own ADR.
- **Kept:** table `speed_tests` (migration 0020): time, download, upload, delay and the place of the server (header `colo` or `cf-meta-colo`, only 1 to 8 letters or digits). The same answers carry this PC's public address and city; they are not read. The newest 500, pruned with the day history and removed by **Delete history**. The app gives the result to `POST /api/v1/speed-tests`, which any user may call: it changes no network behavior. The server checks the ranges and uses its own clock. `speed-tests.changed` tells the window.
- **Words:** `core::speed_test::summary` says what the speed is good for, at 5 Mbit/s per screen in HD and 25 Mbit/s in 4K, and adds a line for slow sending and for a slow delay.
- **Debug:** a debug build asks the server named by `SPIDERRED_SPEED_ENDPOINT` instead, with the PC's proxy off.

*Amendment (11 Dec 2026):* a request that got no answer at all (a lost connection, not a refusal) is asked once more after 500 ms. The first request of a test also looks up the name, finds the proxy and sets up the secure connection, and a test that ended after a second or two on the first press worked on the second. A refusal, a redirect or a file of the wrong size is still never asked again. The cause of a lost request is logged at `warn` (the error and its source, no addresses of this PC).

## ADR-043: Live feed, in memory only

**Accepted.** The "simpler Wireshark" of the plan: a line for each thing that happens, with who, what and where in plain words. Metadata only; ADR-003 (no capture) and ground rule 4 stand. Amends ADR-027, which kept lookup counts without a time.

- **Memory only.** `core::feed::Feed` keeps the newest 2,000 lines in a ring. Nothing is written to the database or a file, nothing is logged, and a restart or **Delete history** empties it. A test reads the database file after a lookup and finds no trace. The ids keep growing after a delete, so a window that was paused is not confused.
- **Sources, all read already:** a new connection (the monitor, once per poll, from the list it shows on Usage), the names programs on this PC looked up (ETW DNS-Client, `ProgramLookup`), what a program moved with a place (ETW network counters, added up per program and place), the lookups of other devices (`DnsSensor::count_lookup`, so only while the home name server is on; the self-test name is skipped, a blocked lookup is its own kind) and a device that came or went (`Device::online`). Names come from the same `RemoteNamer` as Usage, so the feed and Usage never name one address two ways.
- **Not a flood.** The first look at connections and at devices only learns what is there. The same program to the same place is one line a minute, the same program lookup one every 30 s, the same device lookup one every 10 s (a blocked one counts apart). Data is added up for 10 s and told only when it is at least 100 kB. The first traffic reading after a start is skipped, as on Usage. The window is told with `feed.changed` at most twice a second; the event has no data, so the page asks `GET /api/v1/feed` again (ADR-040 allows data in an event, but a list of 300 lines is not worth a second code path).
- **API.** `GET /api/v1/feed?after=<id>` answers `{ items, latestId, about }`: at most the newest 300 lines after `id`, oldest first, the id of the newest line there is, and the words of `about` for the programs and websites in the lines, once per name (as `ConnectionList`). Reading is open to every user, as for the lists on Usage. Another query parameter, or an `after` that is not a number, is 400.
- **What it shows that nothing else does:** the time of each lookup of each device, and the address of the other side of a connection. The address shows only in the details of a line. This is more than ADR-027 kept, so it stays in memory and is said so in the privacy text. Ports are named from `core/data/ports.tsv`, 34 well known ones; any other port has no name, never a guess.
- **Not done:** no filter by device on the server (the page filters the 300 lines it has), no export, no packet sizes or flags. A line is a fact the OS already told SpiderRed.

## ADR-044: Device page and "Search now"

**Accepted.** Amends ADR-015 (one more way to start a sweep). The list shows what is short; the page of one device shows everything SpiderRed knows, so a person can tell why a device has its name and trust or merge it.

- **Page:** `/devices/{id}`, from **Details** on a device. It shows the name and where it came from, model, maker, kind, link (router connector), first and last seen, every address and hardware address (also the merged ones), what each source said (`mdns`, `ssdp`, `netbios`, `dns`, `router`, one entry per source, as saved in `device_details`) and the services it offers (`_googlecast._tcp` and so on, in words when known, as they are when not), when it was online (`presence_history`) and the websites it asked for (`lookup_history`, ADR-027). The router and this PC have no history parts. Rename, block and combine work from the page.
- **API:** `GET /api/v1/devices/{id}` answers `{ device, sources, services }`: the device as the list has it (from the live state), the rest read from the database for that one device (`Store::device`). 404 for an id that does not exist or was merged into another device, 400 for an id that is not a number. Read-only, open to every user. `devices.changed` makes the page stale like the list.
- **Not stored:** how a device was first seen (neighbor table, ARP or a sweep) is not kept; the page says only what the sources said, which is what is saved.
- **Search now:** `POST /api/v1/discovery/scan` wakes the sweeper, which runs one sweep at once and resets its timer. Open to every user (searching is not control, as for the switch). At most one press a minute (`SearchNow`, on the injected clock): 429 `too-soon` with the seconds to wait. 422 `cannot-search` when "Search my network" is off or the network is not the home network, so the limits of ADR-015 about where and what to ask stand. While a sweep runs the press is accepted and does nothing. The answer is 202 with the network summary, sent before the sweep starts; the window sees `searching` through `network.changed`. This adds at most one sweep a minute of about 250 ARP packets inside the home subnet to the one every 5 minutes.

## ADR-045: Ad blocker as one switch

**Accepted.** Amends ADR-027 (what is counted), ADR-032 (answers of the filter) and ADR-033 (undo). Ground rules 1 and 2 stand: it is opt-in, reversible and fails open.

- **One switch.** **Block ads for the whole home** on Protection turns on the home name server, if it is off (`PATCH /api/v1/settings`), and the StevenBlack list as acting (`PATCH /api/v1/block-lists/stevenblack`). Both need a Windows administrator. Off switches the list off and leaves the name server, which has its own switch and may serve other rules. There is no new endpoint for the switch. It does not set up devices: the setup steps of ADR-027 stay, and the card says how many online devices ask this PC.
- **Blocked counts.** Migration 0021 adds `blocked` to `lookup_history` (per device and name, hour and day) and `sensor_history` (all devices, also those that match no device). The rows, the retention and **Delete history** are those of ADR-027, so SpiderRed keeps one more number per row and still no time of a single lookup. The per-rule and per-list counters of ADR-032 are unchanged. `GET /api/v1/history/blocked?range=day|week|month|year` answers blocked and total lookups, the seconds the name server listened, and the names blocked most grouped by service as on Usage, with no device. `NamedLookup.blocked` marks the names in a device's lookups. A blocked lookup from an address that matches no device is in the totals and not in the list of names.
- **Why is this blocked?** `GET /api/v1/rules/check?name=&deviceId=` asks the filter that is in place (`DnsFilter::decide`) and answers `blocked`, `watched`, `allowed`, `spared` (a rule or list names it but it is never blocked, ADR-032) or `open`, with the id of the rule or list that decides. A pasted address is cut to its host. Without `deviceId` it is the answer for a device with no rule of its own. Reading is open. **Always allow** is the allow rule of ADR-032 and needs an administrator. The check does not resolve the name, so it does not see an alias that leads to a blocked name.
- **Aliases.** The relay reads the `CNAME` records of the answer it passes on and judges each target as a lookup of the same device. A blocked target gets the blocked answer of ADR-032 for the name that was asked. An allow rule for the asked name ends the check. The lookup counts as blocked, for the rule or list that blocked the target. Otherwise the answer goes back as it came, and a parse that fails changes nothing. This costs one parse per answer while a filter has anything to ask. A lookup is now counted when it is answered, not when it arrives.
- **Canaries.** While a rule or list that acts applies to the device, `use-application-dns.net`, `mask.icloud.com` and `mask-h2.icloud.com` are answered `NXDOMAIN` without asking a name server. Firefox then keeps its encrypted lookups off on this network, and iCloud Private Relay is off for it. Nothing changes on other networks. A rule or list that only watches, a pause and an empty filter answer nothing. These lookups are not counted as blocked. The page says so. A device that was set to an encrypted name server by hand is not affected.
- **Undo.** A change to a list is written with an undo (`RestoreList`), as a change to a rule is. Only the newest change can be undone, as before.
- **Not done:** custom lists; an ad blocker per device (a rule for the device does it); setting up the router or the devices.

## ADR-046: Names grouped by owner, and ads marked from the block lists

**Accepted.** Amends ADR-025 (a website that the directory does not know stays as it is) and reads the lists of ADR-033. No new call, listener or stored data.

- **Directory.** 480 services (was 115), 239 file names (was 122) and 1113 website endings (was 257), hand-written as before. Adding one needs only the three files and the tests of ADR-025. Services in the categories Windows, Security and Updates make their programs protected (ADR-030), so the new ones were put in a category on purpose.
- **Owner groups.** Websites that the directory does not know and that share a registrable domain become one row named after the domain (`a.cdn.example.com` and `b.cdn.example.com` are `example.com`), with their names in `includes` as for a service. The domain is the public suffix of the bundled ICANN list (`crates/core/data/public_suffixes.txt`, MPL-2.0, ADR-034) plus one label (`registrable_domain`). A single website, a name that is a suffix and a name with one label stay as they are. Private suffixes such as `github.io` are not in the list, so they group under their own name. Grouping applies to the top websites of Usage, the names of a device, the blocked names and the weekly report.
- **Ads or tracking.** When a name is unknown to the directory and every name of its row is held by a block list that is switched on (watching counts, a name that is never blocked does not), its words are `category: ads` with `source: blockList` and the sentence "This name is on a list of ads and trackers that you switched on". The UI says SpiderRed does not know the name itself and that a list can be wrong. The directory wins when it knows the name. The answer of `GET /api/v1/connections` and `GET /api/v1/feed` gets these words for names that have none, from the filter that is in place; the lists are read, never changed.
- **Kinds.** `GET /api/v1/history/programs` and `.../websites` add `kinds`: bytes by category of the rows read (the 100 busiest programs, the 500 busiest websites, before they are cut to ten), biggest first, names with no category left out. Usage › Past shows them as "What it was used for". The programs read grew from 10 to 100 for this, and the lists still show ten.

## ADR-047: New look

**Accepted.** Supersedes ADR-024 (charts) and changes how the web app looks, not what it does. The data layer (`api/`, the query hooks, the pure `*-text.ts` helpers, `lib/format.ts`) and every ground rule stand. The design came from a Claude Design prototype built on `docs/DESIGN-BRIEF.md`.

- **Tokens.** `web/src/index.css` holds the design tokens (`--bg`, `--surface`, `--brand`, `--brand-text`, `--good`, `--warn`, `--chart` and the rest), light and `.dark`. The shadcn variables point at them, so shadcn parts follow the design. Brand `#F78B8B` is a fill with the dark `--on-brand` text, never with white. Links and active labels use `--brand-text`. Warnings are amber with an icon and words, never red.
- **Font.** `Segoe UI Variable`, then `Segoe UI`, then the system font. No font file and no outbound call: the CSP blocks external fonts (ground rule 6) and a bundled Inter would add a licence. The design's Inter is not used.
- **Window.** The native Windows title bar stays. The logo moves to the top of the side menu. The theme toggle sits in the bottom status bar next to alerts.
- **Own components.** `components/kit/` holds the app's reusable parts on top of shadcn and Radix (button, card, chip, segmented control, switch, notice, modal, toast, charts and so on). Pages are built from the kit. `components/ui/` stays shadcn-only.
- **Icons.** The app's own 24-unit line icons (`components/kit/icon-paths.ts`, 1.8 stroke), ported from the prototype. No feature imports `lucide-react`; it stays for shadcn parts. The shadcn parts that nothing used any more (alert, alert-dialog, card, dialog, input, label, switch and others) are deleted; the kit builds on Radix directly.
- **Charts** are drawn by hand from SVG and divs. `recharts` and `components/ui/chart.tsx` are removed. Each chart says what it shows in an `aria-label`, uses thin marks, and a stripe means "not measured", which is not zero (ADR-024's rules about empty buckets and sentences stand).
- **Screen flags.** `lib/screen-flags.ts` replaces `lib/welcome.ts` and also keeps the theme choice (`system`, `light`, `dark`) and the narrow menu. Still only flags about the screen.
- **Pages.** Home, Devices (map and list, device page), Programs, Speed and quality, Live feed, The past, Blocking, Learn, Settings. Old paths redirect (`/usage` to `/programs`, `/usage/past` and `/history` to `/past`, `/protection` and `/lookups` to `/blocking`, `/help` to `/learn`, `/activity` to `/programs`).
- **API additions.** `Connection.service` (the plain name of the remote port, from the table the feed uses) and `BlockedStats.buckets` (blocked and total lookups per bucket, for the seven-day bars of the ad blocker). No new endpoint, no new stored data.

## ADR-048: Open connections, in memory only

**Accepted.** Amends ADR-043: the live feed also answers "what is connected now". Metadata only; ground rules 4 and 5 stand.

- **Where.** `core::open_connections::OpenTracker`, owned by `Feed`. `Feed::observe` gives it the connection list of every look at the network, `Feed::moved` the bytes per program and address. Nothing is stored or logged. A restart empties it. **Delete history** does not, because an open connection is not history.
- **Rows.** One row per program and remote address (`GET /api/v1/connections` has one per connection). The oldest connection of a row tells when it opened. Ports break ties, so the order never depends on a map. The port shown is the one of the oldest connection.
- **Honest times.** A connection that is open at the first look only teaches what is there: its row has `openedBeforeStart`, and the page says "Before 14:02" and "At least 25 minutes", never a made-up opening time.
- **Data.** The bytes of the row since SpiderRed saw it open, from the same per-process and address counters as the feed's data lines (ETW Kernel-Network, so only in the service). Bytes of a place with no open connection are kept for one more look, because the data of a poll can come before the look that sees the connection. Without per-program traffic the rows carry `null` and `usageMeasured` is `false`. Not per connection: ETW counts per process and address, and a row says so.
- **Names.** From ADR-021, unchanged. A website name is not swapped for "Internet" while the connection stays open, because lookups are forgotten after an hour and a connection can last days. Only TCP is listed (`GetExtendedTcpTable`): QUIC (UDP) has no connection table, so a browser's Google and video traffic can be missing, though its bytes still count in the speed.
- **API.** `GET /api/v1/feed/open` answers `{ items, usageMeasured, about }`, the busiest rows first, with `about` as for `FeedList`. Open to every user. A connection closing is not an event, so the page asks again every 3 s and on `feed.changed`.
- **Programs that resolve names themselves** (Chromium browsers, Electron apps) have no names, because Windows never hears their lookups (ADR-021: "a program's own resolver leaves nothing to remember"). The page says so for a program whose new connections are all unnamed, and does not blame HTTPS: SpiderRed learns names from lookups, never from traffic.

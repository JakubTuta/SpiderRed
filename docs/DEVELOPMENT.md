# Development

Standards live in [CLAUDE.md](../CLAUDE.md). Decisions live in [DECISIONS.md](DECISIONS.md). This file is about getting set up.

## Requirements

| Tool | Version | Notes |
|---|---|---|
| Windows | 10 22H2 or 11 | The OS layer is Windows only |
| Rust | pinned in `rust-toolchain.toml` | Installed automatically by `rustup` on first `cargo` call |
| MSVC build tools | Visual Studio 2022 Build Tools, "Desktop development with C++" | Required by Rust and Tauri |
| WebView2 | any recent | Preinstalled on Windows 11 |
| bun | 1.3 or newer | Package manager and script runner |
| cargo-deny | latest | `cargo install --locked cargo-deny` |

## First run

```powershell
bun install
bun run dev
```

`bun run dev` starts the Tauri desktop app. The backend runs inside it on a random loopback port.

### Browser mode (no Tauri)

Two terminals:

```powershell
bun run dev:server   # backend on 127.0.0.1:47821
bun run dev:web      # UI on http://localhost:5173, proxies /api to the backend
```

Every API request needs a token (ADR-019). `dev:server` makes a new one on each start and writes it with the port to `%LOCALAPPDATA%\SpiderRed\endpoint.json`. The Vite proxy reads that file for each request and adds the `Authorization` header, so restarting the backend needs no reload. To call the API by hand, send `Authorization: Bearer <token>` with the token from that file.

## Everyday commands

See the table in CLAUDE.md, section 3. The one to remember is:

```powershell
bun run check
```

It is exactly what CI runs.

## Layout

See CLAUDE.md, section 4.

## API types

Rust types in `crates/core/src/api/` are the source. After changing one:

```powershell
bun run gen:types
```

Commit the regenerated files in `web/src/api/generated/`. CI fails if they are stale.

## New-device notifications

The desktop app shows them with `tauri-plugin-notification`. In `bun run dev` Windows shows the sender as PowerShell, because the dev build has no installed app identity. To see the real look, run `bun run build`, install the result and connect a phone. SpiderRed stays quiet about the first poll and the first search, so turn on **Search my network**, wait for the first search to finish, then connect the phone.

## Vendor list

The list of hardware-address makers lives in `crates/core/data/oui.tsv` (IEEE MA-L, ADR-018). To refresh it, run `bun run data:oui` (it downloads from the IEEE, so it needs internet) and commit the file. Do it before a release (see **Releasing**). The app never downloads this list: it is part of the program. The only thing the app fetches by itself is the version check (ADR-028).

## Public suffix list

Website rules and block lists refuse names that many owners share, such as `com` or `co.uk`: blocking one would block a whole country or company. The names come from `crates/core/data/public_suffixes.txt`, the ICANN section of the Public Suffix List (MPL-2.0, read as data). To refresh it, run `bun run data:psl` (needs internet) and commit the file. Do it before a release. The app never downloads it.

## Service directory

The "What is this?" texts come from three hand-written lists in `crates/core/data/` (ADR-025). They are our own words, released under MIT OR Apache-2.0. Never copy text from another list and never download one.

| File | Line format |
|---|---|
| `services.tsv` | id, category, made by (may be empty), title, explanation, separated by tabs |
| `programs.tsv` | program file name without `.exe`, lower case, then the service id |
| `websites.tsv` | ending of a website name, lower case, then the service id |

To add an entry, add a service line if the service is new, then the file name in `programs.tsv` and the name endings in `websites.tsv`. A website name matches the longest ending at a dot boundary (`googlevideo.com` matches `rr3---sn.googlevideo.com`, not `notgooglevideo.com`). Then run `cargo test -p spiderred-core directory`. The tests check the form: unique keys, every reference exists, every service is used, title up to 40 characters, explanation up to 200 characters and two sentences, a calm tone with no fear words, and no generic file names such as `setup`, `update` or `helper` (one name, many programs).

For a program that is not in `programs.tsv`, the Windows layer reads `FileDescription` and `CompanyName` from the program file (`crates/winnet/src/ffi/version_info.rs`). They are cleaned, saved with the history in the `program_files` table and deleted with it. If two files of one name disagree, SpiderRed shows nothing for that name. The UI always words this as "describes itself as", because any program can claim anything.

## Weekly summary

`crates/server/src/digest.rs` sends the weekly notification (ADR-026). It checks every 10 minutes (`ServerConfig::digest_check_interval`) and sends only when all of these hold: the switch is on, it is between 09:00 and 21:00 on this PC, the desktop app asked for `/api/v1/alerts` in the last 10 seconds, and the week that started on Monday at midnight is not done. The week is marked done (`settings.digest_week_ms`) before the alert is queued. Switching the setting on marks the current week done, so the first note comes the next Monday.

Tests: `cargo test -p spiderred-server --test digest` moves a fake clock through all of that. To see a real one, open the database with any SQLite tool while the app is closed, run `UPDATE settings SET weekly_digest = 1, digest_week_ms = NULL`, start the desktop app between 09:00 and 21:00 and wait up to 10 minutes. The text is built by `digest_text` in `crates/core/src/insights.rs`, from the same report as the "Your week" card.

## Welcome

The welcome shows once for each Windows user. The flag is `spiderred.welcome.v1` in the browser storage of the app (`web/src/lib/welcome.ts`). To see it again, press **Show the welcome again** on the Help page, or remove the key in the developer tools of the browser.

## Where data lives

| Mode | Database path |
|---|---|
| Desktop app, backend inside the app (debug builds, or no service) | `%LOCALAPPDATA%\dev.spiderred.app\spiderred.db` (Tauri app local data dir) |
| `spiderred-service` in the console (`bun run dev:server`) | `--db <path>`, default `%LOCALAPPDATA%\SpiderRed\spiderred.db` |
| Windows Service | `<install folder>\data\spiderred.db` (ADR-037), readable by SYSTEM and administrators only |

Delete the file to reset all data. The service also keeps `logs\service.log` and `endpoint.json` (port and token) in its folder.

## History

History is written once a minute by the monitor (`HistoryBuffer` in `spiderred-core`) and rolled up into minute, hour and day rows as it is written (ADR-022). The tables are in `crates/store/migrations/0006_history.sql`:

| Table | Holds |
|---|---|
| `usage_history` | Bytes and measured time per bucket and scope (`watch`, `pc`, `internet`, `home`) |
| `name_history` | Bytes per program or website name per bucket. `history_names` holds the names, never an address |
| `presence_history` | Online time per device per bucket |

Minute rows are kept 48 hours, hour rows up to 31 days, day rows as long as **Keep history for** says. Over 100 MB the oldest day goes first. To look at what was saved, call the API with the token from `endpoint.json`, for example `GET /api/v1/history/usage?range=hour`. **Delete history** in Settings (or `DELETE /api/v1/history`) empties the tables and runs `VACUUM`.

### Soak tests and budgets

The budget is about **2% of one CPU core and 150 MB of memory** for the backend (M3). Three checks, none of them part of `bun run check`:

| Command | What it proves |
|---|---|
| `cargo test -p spiderred-store --test soak` | Runs with every `cargo test`. Three days, minute by minute: row counts stay bounded, totals are exact after pruning |
| `cargo test --release -p spiderred-store --test soak -- --ignored --nocapture` | A year of a busy home (30 programs, 3 000 websites, 20 devices). Prints the database size and how long each History view takes to read. Takes about 8 minutes |
| `cargo test --release -p spiderred-core --lib -- --ignored judges_fast` | Times one lookup against three block lists of 400 000 names each. Must stay far below a millisecond (about 2 µs on the development PC) |
| `bun run soak` (`--minutes N`, default 30) | Builds and runs `spiderred-service` in the console with a scratch database, samples CPU and memory every 10 seconds, reads back the history it recorded, and exits 1 when a budget is broken |
| `cargo llvm-cov --workspace --summary-only` and `bun run --cwd web test --coverage` | Coverage by hand, to find code no test reaches. The first needs `cargo install cargo-llvm-cov`. There is no coverage gate and neither is part of `check` |

Measured on a 16-core PC:

| Run | Result | Budget |
|---|---|---|
| `bun run soak` (30 minutes), 2026-12-02, **not elevated**, so no per-program traffic | 0.14% of one core, 17.6 MB peak working set, 1 795 s of history recorded in 1 800 s | 2% and 150 MB |
| `bun run soak` (30 minutes), 2026-12-04, **elevated**, so ETW runs | 0.17% of one core, 24.0 MB peak working set (9.4 MB private), 1 795 s of history recorded, database 1.84 MB | 2% and 150 MB |
| Year simulation (busy home) | 57.9 MB in use, every History view read in 124 ms or less | 105 MB cap |
| Installed service with the three block lists on (about 360 000 names), 2026-12-04 | 29.7 MB working set (18.7 MB private) after the lists were loaded and some lookups were answered. A short look, not a soak | 150 MB |

CPU is counted after a one-minute warm-up and is a percent of **one core** (the stricter way to count). Run `bun run soak` from a normal shell and from an **elevated** one: per-program traffic (ETW) only runs when elevated, and that is the expensive part. The script says which one it was.

## The Windows Service

The installed app talks to a Windows Service called `SpiderRed` (ADR-020). Debug builds (`bun run dev`) run the backend inside the app instead, so you never touch the service while developing. To make a debug build use an installed service, set `SPIDERRED_USE_SERVICE=1` before `bun run dev`.

| Command | Does |
|---|---|
| `spiderred-service.exe install` | Registers the service (start with Windows, restart after a crash) and starts it. Needs an administrator shell |
| `spiderred-service.exe uninstall` | Stops and removes it |
| `spiderred-service.exe stop` | Stops it |
| `sc query SpiderRed` | State of the service |

The installer runs these. To try the service without the installer, build it (`cargo build -p spiderred-service`) and run `install` from an elevated shell: Windows then runs that exact file, so run `uninstall` before you move or rebuild it. Its data and log are in `data\` beside the file (`data\logs\service.log`; set `RUST_LOG=debug` in the machine environment for more). A debug build skips the check that the install folder is closed to other accounts (ADR-037); a release build refuses to run from a folder that users can change, so try that one only through the installer (`bun run smoke:install`).

Per-program data (ETW, ADR-021) needs the rights of the service. To work on it without installing, run `bun run dev:server` from an **elevated** shell. Name lookups (DNS-Client) work without elevation, bytes per program (Kernel-Network) do not.

Two tests need the real Windows event system and are skipped by default. Run them from an **elevated** shell with internet access:

```powershell
cargo test -p spiderred-winnet --test etw -- --ignored
```

`counts_the_bytes_this_test_moves` needs elevation; `sees_the_name_lookups_this_test_makes` works without it. Both start the trace session `SpiderRed`, which has one fixed name, and a source that finds a session by that name stops it. The tests therefore take a lock and run one after the other, so no `--test-threads=1` is needed. The first test asks `example.com` up to three times, because that server now and then answers nothing. Both passed on a real PC on 2026-12-04, including the check that the remote address of a flow is the server for sent and received bytes alike (ADR-023). CI runs these, the firewall test below and the WFP test on every push, in the `elevated` job of `ci.yml`: a hosted runner is an administrator. A failure there turns the run red like any other test. To run the whole set by hand from an elevated shell, `cargo test -p spiderred-winnet --lib --tests -- --ignored --test-threads=1` (the `WinHttpFetch` tests among them need the internet).

## The home name server (DNS sensor)

ADR-027. A hand-written relay in `crates/server/src/dns_sensor.rs`. The rules (who may ask, which name servers are used, which names are counted, coverage) are pure code in `crates/core/src/dns_sensor.rs`. The sockets, the two firewall rules (`INetFwPolicy2`) and the power facts are in `crates/winnet/src/ffi/` behind `DnsHost`. It only runs in the Windows Service: with `bun run dev:server` or `bun run dev` the backend is in-process and answers `422 needs-service` when the switch is turned on.

Tests need no Windows rights. `cargo test -p spiderred-server --test dns_sensor` and `--test lookup_history` run the relay against a fake name server on loopback, with `FakeNetSource` standing in for the sockets and the firewall. `cargo test -p spiderred-winnet --test dns_sensor` binds loopback with the exclusive-address option. Changing the real firewall needs an **elevated** shell:

```powershell
cargo test -p spiderred-winnet --test dns_sensor -- --ignored
```

It adds the two rules, checks that `INetFwRules` lists them, and removes them again.

The elevated test passed on 2026-12-04. With the installed service, switching the name server on opened `192.168.18.110:53` and added the two rules, `nslookup` against that address answered, and switching it off removed the rules and the listener. Not yet done with a real router that hands out this PC, or with a phone.

To try it by hand:

1. Build and install the service from an elevated shell (`cargo build --release -p spiderred-service`, then `spiderred-service.exe install`), and start the app.
2. In Settings, press **Set up…** and turn the home name server on. `Get-NetFirewallRule -DisplayName "SpiderRed*"` shows two rules. `netstat -ano -p udp | findstr :53` shows the PC's address.
3. From this PC: `nslookup example.com <the PC's address>` answers, and the lookup is counted for **This PC**. From a phone on the same Wi-Fi, set its DNS to the PC's address by hand. A minute later the phone shows under **Lookups**.
4. Turn the switch off. The rules are gone and nothing listens on port 53 any more. `spiderred-service.exe uninstall` removes the rules too.

Counts are saved with the minute flush (`HistoryBuffer::add_lookups`, migration `0010_lookup_history.sql`): per device and name by the hour and the day, and the time the sensor listened by the minute, hour and day. A client address that belongs to no known device only counts in the total.

## Program blocks (Windows Filtering Platform)

ADR-030 and ADR-031. A rule on a program name is turned into blocks on the files that were seen with that name. The rules, the timing, the protection lists and the choice of files are pure code in `crates/core/src/control/`. The server's `Blocker` task (`crates/server/src/blocking.rs`) looks at them every 2 seconds and when a rule changes, and calls `ProgramBlocker::set_program_blocks` only when the set of files changes. In `crates/winnet`, `blocks.rs` plans the change (safe code, tested with a fake engine) and `ffi/wfp.rs` makes the calls. It only runs in the Windows Service: with `bun run dev:server` or `bun run dev` the backend is in-process, and changing a rule answers `422 needs-service`.

Tests: `cargo test -p spiderred-server --test rules --test program_blocking --test blocking` need no Windows rights (`FakeNetSource`, a clock the test moves by hand, and `MockConnectInfo` for who is asking). `cargo test -p spiderred-winnet --test wfp` checks that without administrator rights Windows refuses and the source says so. The real thing needs an **elevated** shell and the internet:

```powershell
cargo test -p spiderred-winnet --test wfp -- --ignored --test-threads=1
```

It blocks a copy of `curl.exe` by its file, checks that a connection to the internet is refused at once and one to this PC is not, lets go, blocks again and drops the source (the block must end with the session). CI runs it too (see above).

To look at the real filters while a rule is on (from an elevated shell, with the service running):

```powershell
netsh wfp show filters file=filters.xml     # look for the provider "SpiderRed"
```

To check that nothing stays blocked when the service dies: make a rule, see the program refused, then `taskkill /F /IM spiderred-service.exe`. The program works again at once, because Windows removes everything a dynamic session added. The service restarts (ADR-020) and, after two such stops within ten minutes, starts with blocking **paused** (the crash-loop guard).

Tried on a real PC on 2026-12-04:

- The elevated test above passes. Its last test, `cuts_a_connection_that_was_open_before_the_block_came`, starts a slow download with a copy of `curl.exe`, blocks that file, and the download ends about a second later. Without the block it keeps going. So Windows does re-check a connection that was open.
- With the installed service (which runs as the system, not as the person), a rule on a program name blocked a copy of `curl.exe` (exit 7) and not the real one. `taskkill /F` on the service lifted the block at once. After two such stops the service came back **paused** with the reason `crashes`, and the change list said so. A pause of 15 minutes, **Resume** and **Undo** all took effect within the 4 seconds the check waited.
- An account that is not an administrator reads everything and gets 403 `needs-admin` on every change. An administrator account that is **not elevated** (its groups show as "deny only", which is what the app's window has) is accepted. That check used a plain PowerShell started that way, not the window itself.

Not yet tried: the same from the app's real window (WebView2), a program started by another user, and how a third-party firewall interacts with the blocks.

## Block lists

ADR-033. The catalog and the reader are pure code in `crates/core/src/blocklists.rs`. The service keeps a copy as `blocklists/<id>.txt` beside its database (`<install folder>\data\blocklists` for the installed service) and a row in `block_lists`. The `Blocker` reads the copies of the lists that are on into the name filter, again only when a new copy arrives. The service downloads (`crates/server/src/list_fetcher.rs`): one minute after it starts, then every six hours, and when a list is switched on or **Update now** is pressed (`POST /api/v1/block-lists/refresh`). It uses only the addresses of the catalog, through the `HttpsFetch` trait of `spiderred-core`: `WinHttpFetch` (`crates/winnet/src/https.rs`) in the service, a fake in tests.

Tests need no network and no rights:

```powershell
cargo test -p spiderred-core blocklists
cargo test -p spiderred-store lists
cargo test -p spiderred-server --test block_lists
cargo test -p spiderred-desktop block_lists
```

The last one starts a small web server on this PC and checks the size limit, the refusal of redirects and of plain HTTP, and a whole look against a real service backend.

Tried on 2026-12-04 with the installed service: the three catalog addresses were fetched by hand (2.5 MB, 1.8 MB and 4.8 MB) and given to the service. The strict reader accepted all three (80 608, 80 883 and 198 484 names). Since 2026-12-09 the service downloads them itself. With the lists on, `nslookup` of a listed name answered `0.0.0.0` for A and `::` for AAAA, a name that is not listed answered as before, **Only watch** let the listed name through, and the card counted it. The schedule was not watched for a week; it is tested with short intervals.

To try it for real, with the service and the home name server on (see **DNS sensor** above):

1. In the app, open **Blocking**, and switch a list on. The copy arrives within a minute or two, with the app open or closed: its card shows how many websites it has.
2. Open `<install folder>\data\blocklists\<id>.txt` (from an elevated shell), and take any name from it.
3. `nslookup <that name> <this PC's address>` must answer `0.0.0.0`. A name that is not on the list must answer as before.
4. Press **Only watch** on the card: the same question must answer as before, and the card counts it a minute later.

`bun run dev:server` runs the service in console mode and downloads like the installed service. The in-process backend of `bun run dev` has no name server and no downloads, and the page says so.

## Router connectors

ADR-035. A connector reads the list of devices from a router and never writes to it. The pure parts are in `crates/core/src/router.rs` and one module for each kind of router (`router/halny.rs`): the request bytes, the reader of the answer, the usual login, and the fixture `crates/core/tests/fixtures/halny_lan_hosts.json`. The poller (`crates/server/src/router.rs`) sends the request with `NetSource::tcp_exchange`, only to the default gateway, only while its hardware address is the saved one, once a minute. The routes are in `crates/server/src/router_routes.rs`. The password is sealed by `NetSource::protect_secret` (Windows data protection in `crates/winnet/src/ffi/dpapi.rs`) and saved in `router_connection` (migration `0016_router.sql`).

Tests need no router and no rights:

```powershell
cargo test -p spiderred-core router
cargo test -p spiderred-store router
cargo test -p spiderred-server --test router
cargo test -p spiderred-winnet --test dpapi
```

The server test puts a fake Halny on the address and port of a real one (`set_tcp_responder`) and checks what the PC may and may not send.

### Adding a router connector

1. Add a variant to `ConnectorKind` in `crates/core/src/api.rs` and run `bun run gen:types`.
2. Add a module under `crates/core/src/router/` with the request, the reader (`parse_hosts`), the usual login if the maker documents one, and a fixture file in `crates/core/tests/fixtures/` that has the shape of the maker's documented example. **No secrets in a fixture.**
3. Add one line for the new kind in each function of `router.rs` (`port`, `default_user`, `request`, `target`, `read_answer`, `suggest`, `password_hint`, and `ConnectorKind::as_str` and `parse`). The compiler lists them.
4. Keep the rules of the ADR: `GET` only, one page, plain `http` or a pinned certificate, a refusal stops all asking, and never log an answer.
5. Add the kind to the Connect form (`web/src/features/settings/router-setting.tsx`) and to the roadmap.

### Trying a Halny by hand

The router has to answer on port 48626 from the home network. Many do not, and the ISP-managed ones are locked. From a PC on the same network, with `<router>` its address (the default gateway):

```powershell
curl.exe -u apiuser:<LAST4OFMAC>APIpass http://<router>:48626/api/v2/lan_hosts_info
```

`<LAST4OFMAC>` is the last four characters of the router's hardware address, as the maker's documents say. If curl answers with a list, **Connect…** in Settings can read it. If it times out, the router keeps the API closed and no program on this PC can change that. This is the only way the connector can be checked without a Halny: the author's router answers only name lookups.

## Building the installer

```powershell
bun run build
```

`bun run build` (`scripts/build.ts`) builds `spiderred-service.exe` in release mode first and bundles it as a resource (`apps/desktop/tauri.bundle.conf.json`; the normal config has no resources, so `bun run dev` and the checks do not need the file). The installer is per-machine: it asks for administrator rights, installs and starts the service, and copies the database of an older per-user install over once, only when the data folder does not exist yet (`apps/desktop/windows/hooks.nsh`, ADR-029). It is written to `target/release/bundle/nsis/SpiderRed_<version>_x64-setup.exe`. The first build downloads the NSIS tooling. Do not run `target\debug\spiderred-desktop.exe` directly for normal work: debug builds expect the Vite dev server (`bun run dev`).

With no setting at all, `bun run build` makes an **unsigned** installer, and Windows SmartScreen warns when someone runs it. Two optional environment variables switch on what a release needs. Empty values count as not set.

| Variable | Effect |
|---|---|
| `SPIDERRED_SIGN_COMMAND` | Code-signs `spiderred-service.exe`, the app and the installer with this command. `%1` stands for the file. See **Signing** |
| `TAURI_SIGNING_PRIVATE_KEY` (and `_PASSWORD`) | Makes the build write the update signature next to the installer (`*-setup.exe.sig`). See **The update key**. The build stops when `plugins.updater.pubkey` in `tauri.conf.json` is still the placeholder |

The build writes what it adds to `tauri.conf.json` into `target/build-overlay.json`, so secrets never end up in a commit.

### Trying the installer

```powershell
bun run smoke:install                       # uses target/release/bundle/nsis
bun run smoke:install --installer <path>
bun run smoke:install --dir D:\SpiderRedSmoke   # the install folder; its name must contain "smoke"
```

It installs the installer quietly into a folder on the D: drive (or the system drive when there is none), and checks, in this order (ADR-037):

- the service runs from that folder and answers `/api/v1/health` with the token from `endpoint.json` (mode `service`, and 401 without the token); neither program needs `VCRUNTIME140.dll`
- the install folder is owned by the administrators and closed to other accounts, `data` is closed further, `endpoint.json` is readable by signed-in users
- as a standard user (a `runas /trustlevel:0x20000` token): cannot add a file, change or delete the service program, list `data` or read the database; can still read the program and `endpoint.json`
- the data of an earlier version in `%ProgramData%\SpiderRed` moved in; an update keeps `data`; an install into another folder takes it along; a folder with other files is refused and left alone
- an uninstall keeps `data`, and an uninstall with the box ticked deletes it and the folder

It **changes this PC**, deletes the folders it uses (and `%ProgramData%\SpiderRed`), and needs an **elevated** shell. It refuses to run when SpiderRed is installed, unless you pass `--force`: it then uninstalls that installation first, data included. The release workflow runs it on a clean runner.

## Releasing

A release is a tag. The workflow (`.github/workflows/release.yml`) builds, tests, installs the result on a clean runner and makes a **draft** release. Nothing is public until you press **Publish release**.

1. Run `bun run data:oui` and `bun run data:psl`, look at the diffs and commit them. Add the programs and websites you learned about to the service lists if you have time (see **Service directory**).
2. Raise the version in `[workspace.package]` of `Cargo.toml`. It is the only place: the crates and Tauri take it from there. Run `cargo check` so `Cargo.lock` follows.
3. In `CHANGELOG.md`, turn the `Unreleased` lines into a section `## [x.y.z] - YYYY-MM-DD` and leave a new empty `Unreleased` above it. The workflow refuses a tag that has no such section, and uses it as the release notes (and as the text the app shows in Settings, so write it for users).
4. `bun run check` must be green. Commit as `chore: release x.y.z`.
5. **Dry run.** On GitHub, Actions, Release, **Run workflow** on `main`. It does everything except make a release. Read the log (the installer test must be green) and keep the `release` artifact if you want to look at the files.
6. Tag and push: `git tag vX.Y.Z` and `git push origin main vX.Y.Z`. A tag with a dash (`v0.3.0-beta.1`) makes a pre-release: the app never offers it, because GitHub's `latest` skips pre-releases.
7. Open the draft release on GitHub. It must hold the installer, its `.sig` and `latest.json`. Do the **antivirus submissions** below with the installer.
8. Press **Publish release**. From then on, `releases/latest/download/latest.json` names this version and installed apps will offer it within a day.
9. The first time, and after any change to the installer: install the previous release on a PC and press **Check now** in Settings. It must offer the new version, install it, and open again with the service running and **Start SpiderRed when I sign in** still set.

The workflow also has a job that runs the tests that need administrator rights (the ETW and DNS-sensor tests marked `#[ignore]`). A hosted runner is an administrator. A red job there does not stop a release, but read it.

## Signing

There are two different signatures. Do not mix them up.

| Signature | Made by | What it is for |
|---|---|---|
| **Update signature** (minisign) | The update key, always | The app checks it before it starts an installer it downloaded (ADR-028) |
| **Code signature** (Authenticode) | A code-signing certificate, when there is one | Windows SmartScreen and antivirus tools use it to decide how much to trust a new file |

Releases are **unsigned** (no code signature) until a certificate is bought. Everything is ready for it. To switch it on, set `SPIDERRED_SIGN_COMMAND` (as a repository secret for the workflow, or in your shell for a local build). No code changes. An example, with `%1` where the file goes (a certificate in your PC's store, found by its thumbprint):

```text
signtool sign /fd sha256 /tr http://timestamp.digicert.com /td sha256 /sha1 <certificate thumbprint> %1
```

Notes for when you choose (see also the M6 line in `docs/ROADMAP.md`):

- **Which certificate.** An OV certificate, or a registered organization. Azure Artifact Signing is not available to EU individuals, and EV no longer bypasses SmartScreen.
- **Where the key lives decides where you can sign.** Since 2023 a certificate authority must keep the key of a new code-signing certificate on hardware. You get either a USB token, which works on your own PC only (build and sign there with `bun run build`, then upload the files to the draft release by hand), or a cloud key, which can work from CI. For a cloud key the authority gives you a signing tool or a `signtool` plug-in. Its command goes into `SPIDERRED_SIGN_COMMAND`.
- A new certificate starts without reputation. SmartScreen may warn for a while even for a signed installer. The warning fades as more people install it. Do not promise otherwise in the README.
- The command is run once for each of the three files. It must sign the file in place and exit with 0.

## The update key

The app trusts one public key, written in `plugins.updater.pubkey` in `apps/desktop/tauri.conf.json`. Until the real key is there, the file holds the placeholder `REPLACE_WITH_THE_UPDATER_PUBLIC_KEY`, and a build with a private key set stops.

Make the key once, on your own PC:

```powershell
bun tauri signer generate -w "$env:USERPROFILE\.tauri\spiderred-updater.key"
```

- Choose a password. It prints the public key and writes it next to the key as `spiderred-updater.key.pub`. Put the text of the **public** key in `plugins.updater.pubkey` and commit it.
- Add two repository secrets (Settings, Secrets and variables, Actions): `TAURI_SIGNING_PRIVATE_KEY` (the contents of the `.key` file) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. A tag build stops with a clear message when the first one is missing.
- **Back the key up** in two places that are not this repository (a password manager, an encrypted drive). Never commit it.
- **If the key is lost,** installed copies can never verify another update. The only way out is a new key, a new public key in a new version, and people downloading that version by hand. **If the key leaks,** do the same at once, delete the old secret, and say so in the release notes.

To try the look for a new version without a release, run a **debug** build with a fake server on this PC (debug builds ignore the daily timer unless told, and may talk to loopback):

```powershell
$env:SPIDERRED_CHECK_UPDATES = "1"
$env:SPIDERRED_UPDATE_ENDPOINT = "http://127.0.0.1:47999/latest.json"
cargo run -p spiderred-desktop
```

Serve a `latest.json` with a higher version (for example `python -m http.server 47999 --bind 127.0.0.1` in the folder that holds it). The first look comes two minutes after the start and the log says `a newer version of SpiderRed exists`. Pressing **Install** on such a fake fails, as it must: the fake has no valid update signature.

## Antivirus submissions

A program that installs a service and reads network activity looks, to a scanner, like some malware does. Before you publish each release:

1. Upload the installer to <https://www.virustotal.com> and read the list. A few engines flagging a new unsigned file is common. Note which.
2. Send the installer to Microsoft at <https://www.microsoft.com/en-us/wdsi/filesubmission>, as a software developer, and say what it is: an open-source network monitor, with the link to the repository and to the release. Microsoft Defender is what most users have, and SmartScreen takes its verdict from the same place.
3. For any other engine that flags it, use that vendor's false-positive form. They want the file, the link to the source and a sentence on what the program does.

Keep a short list of what was sent and the answers in the release's issue or discussion, so the next release can refer to it.

## Adding a UI component

```powershell
cd web
bunx --bun shadcn@latest add <name>
```

The CLI may write `from "cn"`; change it to `from "@/lib/utils"` (see CLAUDE.md, section 8).

## Troubleshooting

- **`link.exe` not found:** install the MSVC build tools (see Requirements).
- **Tauri build fails with "frontendDist doesn't exist":** run `bun run --cwd web build` once. Tauri's compile-time context needs `web/dist`.
- **Every request answers 401:** the token changed because the backend restarted, or the page does not go through the Vite proxy. Open the UI at `http://localhost:5173`, not at the backend's own port.
- **The installed app shows no program details, or the service is not running:** run `sc query SpiderRed` and read `<install folder>\data\logs\service.log` (from an elevated shell). If the service is missing, run the installer again. If it fails to start, the log says why (a locked database, a bad folder permission). A service that stops at once with no log line may have refused to run because its install folder is open to other accounts: run `icacls <install folder>` and compare with ADR-037, or install again. The app still works without it: `GET /api/v1/health` says `inProcess` then.
- **A trace session named `SpiderRed` is stuck** (`logman query -ets` lists it after the backend stopped, or the backend says it cannot start it): stop it with `logman stop SpiderRed -ets`. The backend also stops a stale one by itself when it starts.
- **Port 47821 in use:** another `spiderred-service` is running. Pass `--port` or stop it.
- **Devices list is short:** the neighbor table only holds devices this PC talked to recently. "Search my network" sweeps the subnet (ADR-015). It is on for a new install (ADR-039), so check that it was not turned off in Settings. A search takes about two minutes because Windows waits about 3 seconds for each address that does not answer. After the sweep the namer asks mDNS (multicast), NetBIOS (UDP 137) and the router's DNS (reverse lookups). A device that never shows a name probably does not answer those; check with Wireshark (`udp.port in {53 137 1900 5353} or http`). Every destination must be inside your own subnet or one of the two multicast groups. Whole-home use needs the router's UPnP to be on; if the Overview says the router does not share it, check the router settings for "UPnP" and look for a `POST` to the router in Wireshark.
- **Connections list is missing some programs:** protected programs show as "Protected program (needs admin)". Expected.

## CI

GitHub Actions on `windows-latest`. Private repositories are billed 2x for Windows minutes, so CI cancels superseded runs and skips documentation-only changes. Every action is pinned to a commit, with its tag in a comment. When you raise one, look up the new commit (`git ls-remote https://github.com/<owner>/<action> <tag>`) and read what changed. `bun run check:web` includes `bun audit --audit-level=high`, so a known serious problem in a web dependency fails the check. The `elevated` job runs the tests that need administrator rights. The release workflow is described under **Releasing**.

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

The list of hardware-address makers lives in `crates/core/data/oui.tsv` (IEEE MA-L, ADR-018). To refresh it, run `bun run data:oui` (it downloads from the IEEE, so it needs internet) and commit the file. Do it before a release. The app itself never downloads anything.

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
| Windows Service | `%ProgramData%\SpiderRed\spiderred.db`, readable by SYSTEM and administrators only |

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
| `bun run soak` (`--minutes N`, default 30) | Builds and runs `spiderred-service` in the console with a scratch database, samples CPU and memory every 10 seconds, reads back the history it recorded, and exits 1 when a budget is broken |

Measured on 2026-12-02 (16-core PC, **not elevated**, so no per-program traffic):

| Run | Result | Budget |
|---|---|---|
| `bun run soak` (30 minutes) | 0.14% of one core, 17.6 MB peak working set, 1 795 s of history recorded in 1 800 s | 2% and 150 MB |
| Year simulation (busy home) | 57.9 MB in use, every History view read in 124 ms or less | 105 MB cap |

The elevated run has **not** been done yet. Until it is, the budgets are proven only for the case without ETW.

CPU is counted after a one-minute warm-up and is a percent of **one core** (the stricter way to count). Run `bun run soak` from a normal shell and from an **elevated** one: per-program traffic (ETW) only runs when elevated, and that is the expensive part. The script says which one it was.

## The Windows Service

The installed app talks to a Windows Service called `SpiderRed` (ADR-020). Debug builds (`bun run dev`) run the backend inside the app instead, so you never touch the service while developing. To make a debug build use an installed service, set `SPIDERRED_USE_SERVICE=1` before `bun run dev`.

| Command | Does |
|---|---|
| `spiderred-service.exe install` | Registers the service (start with Windows, restart after a crash) and starts it. Needs an administrator shell |
| `spiderred-service.exe uninstall` | Stops and removes it |
| `spiderred-service.exe stop` | Stops it |
| `sc query SpiderRed` | State of the service |

The installer runs these. To try the service without the installer, build it (`cargo build --release -p spiderred-service`) and run `install` from an elevated shell: Windows then runs that exact file, so run `uninstall` before you move or rebuild it. Its log is `%ProgramData%\SpiderRed\logs\service.log` (set `RUST_LOG=debug` in the machine environment for more).

Per-program data (ETW, ADR-021) needs the rights of the service. To work on it without installing, run `bun run dev:server` from an **elevated** shell. Name lookups (DNS-Client) work without elevation, bytes per program (Kernel-Network) do not.

Two tests need the real Windows event system and are skipped by default. Run them from an **elevated** shell with internet access:

```powershell
cargo test -p spiderred-winnet --test etw -- --ignored
```

`counts_the_bytes_this_test_moves` needs elevation; `sees_the_name_lookups_this_test_makes` works without it.

## The home name server (DNS sensor)

ADR-027. A hand-written relay in `crates/server/src/dns_sensor.rs`. The rules (who may ask, which name servers are used, which names are counted, coverage) are pure code in `crates/core/src/dns_sensor.rs`. The sockets, the two firewall rules (`INetFwPolicy2`) and the power facts are in `crates/winnet/src/ffi/` behind `NetSource`. It only runs in the Windows Service: with `bun run dev:server` or `bun run dev` the backend is in-process and answers `422 needs-service` when the switch is turned on.

Tests need no Windows rights. `cargo test -p spiderred-server --test dns_sensor` and `--test lookup_history` run the relay against a fake name server on loopback, with `FakeNetSource` standing in for the sockets and the firewall. `cargo test -p spiderred-winnet --test dns_sensor` binds loopback with the exclusive-address option. Changing the real firewall needs an **elevated** shell:

```powershell
cargo test -p spiderred-winnet --test dns_sensor -- --ignored
```

It adds the two rules, checks that `INetFwRules` lists them, and removes them again.

To try it by hand (**not yet done on a real router**, see the roadmap):

1. Build and install the service from an elevated shell (`cargo build --release -p spiderred-service`, then `spiderred-service.exe install`), and start the app.
2. In Settings, press **Set up…** and turn the home name server on. `Get-NetFirewallRule -DisplayName "SpiderRed*"` shows two rules. `netstat -ano -p udp | findstr :53` shows the PC's address.
3. From this PC: `nslookup example.com <the PC's address>` answers, and the lookup is counted for **This PC**. From a phone on the same Wi-Fi, set its DNS to the PC's address by hand. A minute later the phone shows under **Lookups**.
4. Turn the switch off. The rules are gone and nothing listens on port 53 any more. `spiderred-service.exe uninstall` removes the rules too.

Counts are saved with the minute flush (`HistoryBuffer::add_lookups`, migration `0010_lookup_history.sql`): per device and name by the hour and the day, and the time the sensor listened by the minute, hour and day. A client address that belongs to no known device only counts in the total.

## Building the installer

```powershell
bun run build
```

`bun run build` builds `spiderred-service.exe` in release mode first and bundles it as a resource (`apps/desktop/tauri.bundle.conf.json`; the normal config has no resources, so `bun run dev` and the checks do not need the file). The installer is per-machine: it asks for administrator rights, installs and starts the service, and copies the database of an older per-user install over once (`apps/desktop/windows/hooks.nsh`). It is written to `target/release/bundle/nsis/SpiderRed_<version>_x64-setup.exe`. The first build downloads the NSIS tooling. The installer is unsigned, so Windows SmartScreen shows a warning until signing is set up (M6). Do not run `target\debug\spiderred-desktop.exe` directly: debug builds expect the Vite dev server (`bun run dev`).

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
- **The installed app shows no program details, or the service is not running:** run `sc query SpiderRed` and read `%ProgramData%\SpiderRed\logs\service.log`. If the service is missing, run the installer again. If it fails to start, the log says why (a locked database, a bad folder permission). The app still works without it: `GET /api/v1/health` says `inProcess` then.
- **A trace session named `SpiderRed` is stuck** (`logman query -ets` lists it after the backend stopped, or the backend says it cannot start it): stop it with `logman stop SpiderRed -ets`. The backend also stops a stale one by itself when it starts.
- **Port 47821 in use:** another `spiderred-service` is running. Pass `--port` or stop it.
- **Devices list is short:** the neighbor table only holds devices this PC talked to recently. Turn on Settings, "Search my network", to sweep the subnet (ADR-015). A search takes about two minutes because Windows waits about 3 seconds for each address that does not answer. After the sweep the namer asks mDNS (multicast), NetBIOS (UDP 137) and the router's DNS (reverse lookups). A device that never shows a name probably does not answer those; check with Wireshark (`udp.port in {53 137 1900 5353} or http`). Every destination must be inside your own subnet or one of the two multicast groups. Whole-home use needs the router's UPnP to be on; if the Overview says the router does not share it, check the router settings for "UPnP" and look for a `POST` to the router in Wireshark.
- **Connections list is missing some programs:** protected programs show as "Protected program (needs admin)". Expected.

## CI

GitHub Actions on `windows-latest`. Private repositories are billed 2x for Windows minutes, so CI cancels superseded runs and skips documentation-only changes.

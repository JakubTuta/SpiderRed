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

## Where data lives

| Mode | Database path |
|---|---|
| Desktop app, backend inside the app (debug builds, or no service) | `%LOCALAPPDATA%\dev.spiderred.app\spiderred.db` (Tauri app local data dir) |
| `spiderred-service` in the console (`bun run dev:server`) | `--db <path>`, default `%LOCALAPPDATA%\SpiderRed\spiderred.db` |
| Windows Service | `%ProgramData%\SpiderRed\spiderred.db`, readable by SYSTEM and administrators only |

Delete the file to reset all data. The service also keeps `logs\service.log` and `endpoint.json` (port and token) in its folder.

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

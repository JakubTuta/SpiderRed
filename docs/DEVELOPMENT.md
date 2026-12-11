# Development

Standards: [CLAUDE.md](../CLAUDE.md). Decisions: [DECISIONS.md](DECISIONS.md). This file is about setup, testing by hand and releasing.

## Requirements

| Tool | Version | Notes |
|---|---|---|
| Windows | 10 22H2 or 11 | The OS layer is Windows only |
| Rust | pinned in `rust-toolchain.toml` | Installed by `rustup` on the first `cargo` call |
| MSVC build tools | Visual Studio 2022 Build Tools, "Desktop development with C++" | Required by Rust and Tauri |
| WebView2 | any recent | Preinstalled on Windows 11 |
| bun | 1.3 or newer | Package manager and script runner |
| cargo-deny | latest | `cargo install --locked cargo-deny` |

## First run

```powershell
bun install
bun run dev
```

`bun run dev` starts the Tauri app. The backend runs inside it on a random loopback port.

**Browser mode** (no Tauri), two terminals:

```powershell
bun run dev:server   # backend on 127.0.0.1:47821
bun run dev:web      # UI on http://localhost:5173, proxies /api to the backend
```

Every request needs a token (ADR-019). `dev:server` writes a new one with the port to `%LOCALAPPDATA%\SpiderRed\endpoint.json` on each start. The Vite proxy reads that file for each request, so restarting the backend needs no reload. To call the API by hand, send `Authorization: Bearer <token>`.

The command table is in CLAUDE.md section 3 and the layout in section 4. Run `bun run check` before every commit: it is what CI runs.

## API types

Rust types in `crates/core/src/api/` are the source. After changing one, run `bun run gen:types` and commit `web/src/api/generated/`. CI fails if it is stale.

## Bundled data

Hand-written or public lists in `crates/core/data/`. The app never downloads them.

| File | Source | Refresh |
|---|---|---|
| `oui.tsv` | IEEE MA-L vendor list (ADR-018) | `bun run data:oui` |
| `public_suffixes.txt` | ICANN section of the Public Suffix List (MPL-2.0, used as data) | `bun run data:psl` |
| `services.tsv`, `programs.tsv`, `websites.tsv` | Our own words (ADR-025), MIT OR Apache-2.0 | By hand |

Refresh the first two before a release and commit the diff. Never copy text from another list into the third group.

| File | Line format (tab separated) |
|---|---|
| `services.tsv` | id, category, made by (may be empty), title, explanation |
| `programs.tsv` | program file name without `.exe`, lower case, service id |
| `websites.tsv` | ending of a website name, lower case, service id |

A website name matches the longest ending at a dot boundary. Names it does not match are grouped by registrable domain (ADR-046); try it with `cargo test -p spiderred-core directory`. Choose the category with care: Windows, Security and Updates protect a program from being blocked (`control/protection.rs`). After an edit run `cargo test -p spiderred-core directory`: it checks unique keys, valid references, every service used, title up to 40 characters, explanation up to 200 characters and two sentences, a calm tone, and no generic file names such as `setup` or `helper`. A program that is not listed shows what its own file says about itself (`FileDescription`, `CompanyName`), worded "describes itself as".

## Where data lives

| Mode | Database |
|---|---|
| Desktop app, backend inside the app (debug builds, or no service) | `%LOCALAPPDATA%\dev.spiderred.app\spiderred.db` |
| `spiderred-service` in the console (`bun run dev:server`) | `--db <path>`, default `%LOCALAPPDATA%\SpiderRed\spiderred.db` |
| Windows Service | `<install folder>\data\spiderred.db` (ADR-037), readable by SYSTEM and administrators only |

Delete the file to reset all data. The service keeps `logs\service.log`, `blocklists\` and `endpoint.json` beside it.

## History and budgets

The monitor writes history once a minute and rolls it into minute, hour and day rows (ADR-022; tables in `crates/store/migrations/0006_history.sql`). Minute rows are kept 48 hours, hour rows 31 days, day rows as long as **Keep history for** says. Over 100 MB the oldest day goes first. **Delete history** empties the tables and runs `VACUUM`.

The budget for the backend is about **2% of one CPU core and 150 MB** (M3). None of these is part of `bun run check`:

| Command | What it proves |
|---|---|
| `cargo test -p spiderred-store --test soak` | Runs with every `cargo test`. Three days minute by minute: rows stay bounded, totals exact after pruning |
| `cargo test --release -p spiderred-store --test soak -- --ignored --nocapture` | A year of a busy home. Prints the database size and the time of each History view. About 8 minutes |
| `cargo test --release -p spiderred-core --lib -- --ignored judges_fast` | One lookup against three lists of 400 000 names must stay far below a millisecond |
| `bun run soak` (`--minutes N`, default 30) | Runs `spiderred-service` in the console, samples CPU and memory every 10 s, exits 1 when a budget breaks. Run it normal and **elevated**: per-program traffic (ETW) only runs elevated and is the expensive part |
| `cargo llvm-cov --workspace --summary-only` and `bun run --cwd web test --coverage` | Coverage by hand. No gate. The first needs `cargo install cargo-llvm-cov` |

Last measured (30 minutes, 16-core PC, elevated, 2026-12-04): 0.17% of one core, 24 MB peak working set. A year of a busy home: 58 MB on disk, every History view read in under 125 ms.

## The Windows Service

The installed app talks to a Windows Service called `SpiderRed` (ADR-020). Debug builds run the backend inside the app, so you never touch the service while developing. To make a debug build use an installed service, set `SPIDERRED_USE_SERVICE=1`.

| Command | Does |
|---|---|
| `spiderred-service.exe install` | Registers the service (starts with Windows, restarts after a crash) and starts it. Elevated shell |
| `spiderred-service.exe uninstall` / `stop` | Removes / stops it |
| `sc query SpiderRed` | State |

The installer runs these. To try the service without the installer, `cargo build -p spiderred-service` and run `install` from an elevated shell. Windows then runs that exact file, so `uninstall` before you move or rebuild it. Its data and log are in `data\` beside the file (`RUST_LOG=debug` in the machine environment for more). A debug build skips the check that the install folder is closed to other accounts (ADR-037). A release build refuses to run from a folder users can change, so try that one only through the installer.

Per-program traffic (ETW, ADR-021) needs the service's rights. To work on it without installing, run `bun run dev:server` from an **elevated** shell. Name lookups (DNS-Client) work without elevation, bytes per program (Kernel-Network) do not.

## Tests that need real Windows

Most tests run on a fake (`FakeNetSource`, a clock the test moves) with no rights. A few touch the real system and are `#[ignore]`. CI runs them on every push in the `elevated` job of `ci.yml`, because a hosted runner is an administrator. To run them by hand from an **elevated** shell with internet:

```powershell
cargo test -p spiderred-winnet --lib --tests -- --ignored --test-threads=1
```

| Test | What it does |
|---|---|
| `--test etw` | Starts the trace session `SpiderRed` (one fixed name; a source stops a session it finds by that name, so the tests take a lock) and checks per-program bytes and DNS-Client lookups |
| `--test dns_sensor` | Adds the two firewall rules, checks `INetFwRules` lists them, removes them |
| `--test wfp` | Blocks a copy of `curl.exe` by its file, checks a connection to the internet is refused at once and one to this PC is not, checks a connection opened before the block is cut, then drops the source: the block must end with the session |

Without administrator rights the same tests check that Windows refuses and the source says so.

### Trying features by hand

**Home name server** (ADR-027; `crates/server/src/dns_sensor.rs`, pure rules in `crates/core/src/dns_sensor.rs`). Service only: in-process answers `422 needs-service`.

1. Install the service from an elevated shell and start the app. On Protection press **Set up…** and turn it on.
2. `Get-NetFirewallRule -DisplayName "SpiderRed*"` shows two rules. `netstat -ano -p udp | findstr :53` shows the PC's address.
3. `nslookup example.com <the PC's address>` answers and is counted for **This PC**. Set a phone's DNS to that address by hand: a minute later it shows under **Lookups**.
4. Turn it off. The rules are gone and nothing listens on port 53.

**Program blocks** (ADR-030, ADR-031; `crates/server/src/blocking.rs`, WFP in `crates/winnet/src/ffi/wfp.rs`). Look at the real filters with `netsh wfp show filters file=filters.xml` (provider "SpiderRed"). To check that nothing stays blocked when the service dies: make a rule, see the program refused, `taskkill /F /IM spiderred-service.exe`. The program works again at once, and after two such stops within ten minutes the service starts with blocking **paused**.

**Block lists** (ADR-033; `crates/core/src/blocklists.rs`, `crates/server/src/list_fetcher.rs`). The service downloads the catalog addresses itself (`HttpsFetch`; `WinHttpFetch` in the service, a fake in tests): one minute after it starts, every six hours, when a list is switched on, and on **Update now**. With the service and the name server on, switch a list on, take a name from `<install folder>\data\blocklists\<id>.txt`, and `nslookup <name> <this PC's address>` must answer `0.0.0.0`. **Only watch** must let it through and count it. `bun run dev:server` downloads like the service; the in-process backend has no name server and no downloads.

**Ad blocker** (ADR-045; `crates/core/src/filter.rs` `decide`, `judge_aliases`, `answers_canary`; `crates/server/src/dns_sensor.rs` `answer()`). With the service and the name server on, switch on **Block ads for the whole home**, then from a device that uses this PC: `nslookup use-application-dns.net <this PC's address>` must answer NXDOMAIN while a list or rule acts for it, and resolve again when blocking is paused or only watches. `GET /api/v1/rules/check?name=<site>` says which rule or list matches without a lookup. The sensor counts a lookup after it answered, so a blocked one is counted in the same row as the others (`blocked` column, migration 0021). An alias chain in an answer is read for blocked targets only; the answer is never changed except to replace it with the blocked one.

**Router connectors** (ADR-035; `crates/core/src/router.rs`, `crates/server/src/router.rs`). A connector only reads (`GET`), once a minute, only from the default gateway while its hardware address is the saved one. The password is sealed with Windows data protection (`ffi/dpapi.rs`). To add a kind: a variant in `ConnectorKind` (`bun run gen:types`); a module under `crates/core/src/router/` with the request, the reader, the usual login and a fixture with no secrets in `crates/core/tests/fixtures/`; one line in each function of `router.rs` (the compiler lists them); the kind in `web/src/features/settings/router-setting.tsx`. To try a Halny without the app: `curl.exe -u apiuser:<LAST4OFMAC>APIpass http://<router>:48626/api/v2/lan_hosts_info` from a PC on the network. If it answers with a list, **Connect…** can read it. The author's router answers only name lookups, so this has not been tried on a real Halny.

**Speed test** (ADR-042; `apps/desktop/src/speed_test.rs`, pure parts in `crates/core/src/speed_test.rs`). Desktop app only, so `bun run dev:web` shows "runs in the SpiderRed app". In `bun run dev` press **Test my speed** on Home: about 20 seconds, up to 200 MB, and the result appears under **Usage › Past**. To try the failure paths without Cloudflare, serve any HTTP server on this PC that answers `429` and set `$env:SPIDERRED_SPEED_ENDPOINT = "http://127.0.0.1:47998"` before `cargo run -p spiderred-desktop` (debug builds only). The test must end with "not available right now" and send no second request. `cargo test -p spiderred-desktop speed_test -- --ignored --nocapture` runs one real test against Cloudflare and prints the numbers, to check that the endpoints still work.

**Live feed** (ADR-043; `crates/core/src/feed.rs`, `crates/server/src/feed.rs`). In `bun run dev` open **Live**, then a web page in a browser: a lookup line and a connection line show in about two seconds, and a transfer line ten seconds after a download. Lines about other devices need the home name server (see above): `nslookup example.com <this PC's address>` from another PC adds one. Nothing is saved: `sqlite3 data\spiderred.db .dump` shows no website name from it, and restarting the app empties the page. Port names are in `crates/core/data/ports.tsv`.

**Device page and Search now** (ADR-044). In `bun run dev` open **Devices**, press **Details** on a device: sources and services show once a search has run and the device answered (an Apple TV, Chromecast or printer usually does). **Search now** starts a search at once; press it twice and the second answer says to wait. `curl.exe -X POST -H "Authorization: Bearer <token>" http://127.0.0.1:47821/api/v1/discovery/scan` does the same.

**New-device notifications.** `tauri-plugin-notification`. In `bun run dev` Windows shows the sender as PowerShell. To see the real look, install a build and connect a phone. SpiderRed stays quiet about the first poll and first search, so wait for the first search to finish.

**Weekly summary** (`crates/server/src/digest.rs`, ADR-026). Sends only when the switch is on, it is 09:00 to 21:00, the app asked for `/api/v1/alerts` in the last 10 seconds, and the week is not done. `cargo test -p spiderred-server --test digest` moves a fake clock through it. To see a real one, with the app closed run `UPDATE settings SET weekly_digest = 1, digest_week_ms = NULL`, start the app in the window and wait up to 10 minutes.

**Welcome.** The flag `spiderred.welcome.v1` is in the app's browser storage (`web/src/lib/welcome.ts`). **Show the welcome again** on the Help page brings it back.

## Building the installer

```powershell
bun run build
```

`scripts/build.ts` builds `spiderred-service.exe` in release mode and bundles it (`apps/desktop/tauri.bundle.conf.json`; the normal config has no resources, so `bun run dev` and checks do not need the file). The installer is per machine: it asks for administrator rights, closes the install folder to other accounts, installs and starts the service, and moves the data of an older version in once (`apps/desktop/windows/hooks.nsh`, ADR-037). Output: `target/release/bundle/nsis/SpiderRed_<version>_x64-setup.exe`. Do not run `target\debug\spiderred-desktop.exe` directly: debug builds expect the Vite dev server.

With no setting, the installer is **unsigned** and SmartScreen warns. Two optional variables switch on what a release needs (empty counts as not set):

| Variable | Effect |
|---|---|
| `SPIDERRED_SIGN_COMMAND` | Code-signs the service, the app and the installer with this command; `%1` is the file. See **Signing** |
| `TAURI_SIGNING_PRIVATE_KEY` (and `_PASSWORD`) | Writes the update signature (`*-setup.exe.sig`). The build stops while `plugins.updater.pubkey` is the placeholder. See **The update key** |

The build writes what it adds to `tauri.conf.json` into `target/build-overlay.json`, so secrets never reach a commit.

### Changing the app icon

`apps/desktop/app-icon.png` (1024 px) is the one source. The sidebar logo (`web/src/assets/icon-rounded.png`, 128 px) and the web favicon use the same picture. To change it, replace the source, then run `bunx tauri icon apps/desktop/app-icon.png -o <empty folder>` and copy only `32x32.png`, `128x128.png`, `128x128@2x.png`, `icon.icns`, `icon.ico` and `icon.png` into `apps/desktop/icons/` (the other files it writes are for Android, iOS and the Store, which SpiderRed does not ship). The window, the tray and the installer all read these files.

### Trying the installer

```powershell
bun run smoke:install                         # uses target/release/bundle/nsis
bun run smoke:install --installer <path>
bun run smoke:install --dir D:\SpiderRedSmoke # install folder; its name must contain "smoke"
```

It installs quietly into a folder on the D: drive (or the system drive) and checks:

- the service runs from that folder and answers `/api/v1/health` with the token from `endpoint.json` (401 without it); neither program needs `VCRUNTIME140.dll`
- the install folder is owned by the administrators and closed to others, `data` is closed further, `endpoint.json` is readable by signed-in users
- as a standard user (`runas /trustlevel:0x20000`): cannot add a file, change or delete the service program, list `data` or read the database; can read the program and `endpoint.json`
- data from `%ProgramData%\SpiderRed` moved in; an update keeps `data`; an install into another folder takes it along; a folder with other files is refused
- an uninstall keeps `data`; with the box ticked it deletes `data` and the folder

It **changes this PC**, deletes the folders it uses and needs an **elevated** shell. It refuses to run when SpiderRed is installed unless you pass `--force`, which uninstalls it first, data included. The release workflow runs it on a clean runner.

## Releasing

A release is a tag. The workflow (`.github/workflows/release.yml`) builds, tests, installs the result on a clean runner and makes a **draft** release. Nothing is public until you press **Publish release**.

1. Run `bun run data:oui` and `bun run data:psl`, read the diffs, commit. Add programs and websites you learned about to the service lists.
2. Raise the version in `[workspace.package]` of `Cargo.toml` (the only place). Run `cargo check` so `Cargo.lock` follows.
3. In `CHANGELOG.md`, turn the `Unreleased` lines into `## [x.y.z] - YYYY-MM-DD` and leave a new empty `Unreleased` above. The workflow refuses a tag with no such section and uses it as the release notes and as the text the app shows in Settings, so write it for users.
4. `bun run check` must be green. Commit as `chore: release x.y.z` (or `chore: release vx.y.z`; the subject is the trigger, see step 6).
5. **A dry run is optional.** Run one only after you changed the release workflow, the build or the signing key, or the dependencies or the release profile (a run on `main` is the only one that saves the Rust cache a tag build reuses; the cache key comes from `Cargo.lock`, so it also needs the `key` in the workflow changed after a profile change): GitHub, Actions, Release, **Run workflow** on `main`, or `gh workflow run release.yml --ref main` and `gh run watch <id> --exit-status` (about 10 to 15 minutes). It does everything except make a release. A normal release skips it: the tag build only makes a draft, `bun run build` stops when the update signature does not belong to the key in `tauri.conf.json`, and a failed tag build costs a deleted tag (step 6). It needs the secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (see **The update key**); check with `gh secret list`.
6. `git push origin main`. CI runs on the commit as for any push. The workflow `.github/workflows/release-on-commit.yml` sees the subject `chore: release x.y.z`, runs the tag check of `release.yml` (version equals `Cargo.toml`, `CHANGELOG.md` has the section), tags the commit `vx.y.z` and starts `release.yml` on the tag. Any other subject does nothing. A wrong version or an existing tag fails that run with a message and leaves no tag. By hand it still works: `git tag vX.Y.Z` and `git push origin vX.Y.Z`. A tag with a dash (`v0.3.0-beta.1`) makes a pre-release that the app never offers.
   - If `release.yml` fails after the tag exists, fix the cause, then re-run its failed jobs. If the fix needs a new commit, delete the tag (`git push origin :refs/tags/vX.Y.Z`) and push the release commit again.
7. Open the draft (`gh release view vX.Y.Z`). It must hold `SpiderRed_X.Y.Z_x64-setup.exe`, its `.sig` and `latest.json`. Read `latest.json`: `version` is X.Y.Z, the installer URL is `https://github.com/JakubTuta/SpiderRed/releases/download/vX.Y.Z/SpiderRed_X.Y.Z_x64-setup.exe` and `signature` is not empty (`gh release download vX.Y.Z -p latest.json -O -`). Do the **antivirus submissions** with the installer.
8. Press **Publish release**, or `gh release edit vX.Y.Z --draft=false --latest` (leave out `--latest` for a pre-release). Then check that `https://github.com/JakubTuta/SpiderRed/releases/latest/download/latest.json` names this version and that the installer URL answers 200 (PowerShell `Invoke-RestMethod`, `Invoke-WebRequest -Method Head`). Installed apps offer it within a day. Publishing is public and cannot be fully undone, so it is a person's decision.
9. The first time, and after any installer change: install the previous release, press **Check now** in Settings. It must offer the new version, install it and open again with the service running and **Start SpiderRed when I sign in** still set.

Learned from the first release (1.0.0):

- CI steps run in PowerShell 7. Windows PowerShell 5.1 started from there inherits its `PSModulePath` and cannot load `Microsoft.PowerShell.Security`, so `Get-Acl` fails and gives nothing. `scripts/smoke-install.ts` drops the variable for the child; do the same in any script that starts `powershell` in CI. A check that reads an empty text must fail, not pass.
- A failed run shows only the step name. Read the cause with `gh run view <id> --log-failed`. To see a command's real error on a runner, push a temporary `workflow_dispatch` workflow, run it, delete it.
- The tag of `release-on-commit.yml` is made with the workflow's token, so it cannot start other workflows. That is why it starts `release.yml` itself with `gh workflow run --ref <tag>`.

## Signing

Two signatures, not to be mixed up:

| Signature | Made by | For |
|---|---|---|
| **Update signature** (minisign) | The update key, always | The app checks it before it starts a downloaded installer (ADR-028) |
| **Code signature** (Authenticode) | A code-signing certificate, when there is one | SmartScreen and antivirus tools use it to trust a new file |

Releases are **unsigned** until a certificate is bought. To switch signing on, set `SPIDERRED_SIGN_COMMAND` (repository secret or shell). No code changes. Example, with `%1` for the file:

```text
signtool sign /fd sha256 /tr http://timestamp.digicert.com /td sha256 /sha1 <certificate thumbprint> %1
```

- Choose an OV certificate or a registered organization. Azure Artifact Signing is not open to EU individuals, and EV no longer bypasses SmartScreen.
- Since 2023 the key of a new certificate lives on hardware: a USB token (sign on your own PC with `bun run build`, then upload the files to the draft by hand) or a cloud key (can work from CI; its tool goes into `SPIDERRED_SIGN_COMMAND`).
- A new certificate has no reputation, so SmartScreen may warn for a while. Do not promise otherwise in the README.
- The command runs once for each of the three files and must sign in place and exit 0.

## The update key

The app trusts one public key, `plugins.updater.pubkey` in `apps/desktop/tauri.conf.json`. Until the real key is there it holds `REPLACE_WITH_THE_UPDATER_PUBLIC_KEY` and a build with a private key set stops.

```powershell
bun tauri signer generate -w "$env:USERPROFILE\.tauri\spiderred-updater.key"
```

- Choose a password. Put the **public** key (`spiderred-updater.key.pub`) in `plugins.updater.pubkey` and commit it.
- Add repository secrets `TAURI_SIGNING_PRIVATE_KEY` (the `.key` file contents) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
- `bun run build` stops when the `.sig` it wrote was made with another key than `plugins.updater.pubkey`. Without that check such an update is published and every installed app refuses it ("The new version could not be installed").
- **Back the key up** in two places that are not this repository. Never commit it.
- If the key is lost or leaks, installed copies can never verify the next update. The only way out is a new key in a new version that people download by hand. Delete the old secret and say so in the release notes.

To try the new-version look without a release, run a **debug** build against a fake server:

```powershell
$env:SPIDERRED_CHECK_UPDATES = "1"
$env:SPIDERRED_UPDATE_ENDPOINT = "http://127.0.0.1:47999/latest.json"
cargo run -p spiderred-desktop
```

Serve a `latest.json` with a higher version (`python -m http.server 47999 --bind 127.0.0.1`). The first look comes two minutes after start. **Install** on such a fake fails, as it must: it has no valid signature.

## Antivirus submissions

A program that installs a service and reads network activity looks like some malware to a scanner. Before each release:

1. Upload the installer to <https://www.virustotal.com>. A few engines flagging a new unsigned file is common. Note which.
2. Send it to Microsoft at <https://www.microsoft.com/en-us/wdsi/filesubmission> as a software developer: an open-source network monitor, with links to the repository and the release.
3. For any other engine that flags it, use that vendor's false-positive form (file, source link, one sentence on what it does).

Keep a short list of what was sent and the answers in the release's issue or discussion.

## Adding a UI component

```powershell
cd web
bunx --bun shadcn@latest add <name>
```

The CLI may write `from "cn"`; change it to `from "@/lib/utils"` (CLAUDE.md section 8).

## Troubleshooting

- **`link.exe` not found:** install the MSVC build tools.
- **Tauri build fails with "frontendDist doesn't exist":** run `bun run --cwd web build` once.
- **Every request answers 401:** the backend restarted and the token changed, or the page does not go through the Vite proxy. Open `http://localhost:5173`, not the backend's own port.
- **No program details, or the service is not running:** `sc query SpiderRed` and read `<install folder>\data\logs\service.log` from an elevated shell. If the service is missing, run the installer again. A service that stops at once with no log line may have refused to run because its install folder is open to other accounts (`icacls <install folder>`, ADR-037). The app still works without it: `GET /api/v1/health` says `inProcess`.
- **A trace session named `SpiderRed` is stuck** (`logman query -ets`): `logman stop SpiderRed -ets`. The backend also stops a stale one at start.
- **Port 47821 in use:** another `spiderred-service` is running. Pass `--port` or stop it.
- **Devices list is short:** the neighbor table only holds devices this PC talked to lately. **Search my network** sweeps the subnet (ADR-015) and is on for a new install (ADR-039), so check it was not turned off. A search takes about two minutes. Then the namer asks mDNS, NetBIOS (UDP 137) and the router's DNS. A device that never shows a name probably answers none of them; check with Wireshark (`udp.port in {53 137 1900 5353} or http`). Whole-home use needs UPnP on the router.
- **Connections list is missing some programs:** protected programs show as "Protected program (needs admin)". Expected.

## CI

GitHub Actions on `windows-latest`, plus a Linux job that builds `core`, `store` and `server` (they must build on any OS) and the `elevated` job above. Private repositories are billed 2x for Windows minutes, so CI cancels superseded runs and skips documentation-only changes. Every action is pinned to a commit with its tag in a comment: when you raise one, look up the new commit (`git ls-remote https://github.com/<owner>/<action> <tag>`) and read what changed. `bun run check:web` includes `bun audit --audit-level=high`.

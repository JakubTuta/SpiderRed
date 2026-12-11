# CLAUDE.md

Rules for working on SpiderRed. They apply to every contributor, human or AI. If a rule here conflicts with your habit, the rule wins. If a rule is wrong, propose a change through an ADR (`docs/DECISIONS.md`) instead of ignoring it.

## 1. Project and documents

SpiderRed is a Windows desktop app that shows ordinary people what happens on their home network, in plain words. Rust backend (axum + SQLite), React UI, Tauri v2 shell.

| Document | Purpose | Audience |
|---|---|---|
| `README.md` | What the app is and does | Non-technical users |
| `docs/ROADMAP.md` | Milestones and what is out of scope | Everyone |
| `docs/DECISIONS.md` | Why things are the way they are (ADRs) | Developers |
| `docs/DEVELOPMENT.md` | Setup, commands, troubleshooting, **how to release** | Developers |
| `CHANGELOG.md` | What changed per release | Everyone |
| `SECURITY.md` | How to report a problem, the security design and its limits | Everyone |
| `CLAUDE.md` (this file) | Standards | Developers and AI |

## 2. Ground rules (never break)

1. **Control is opt-in and reversible.** Nothing blocks or changes network behavior unless a Windows administrator asked for it. Every rule can be watched first, paused and undone (ADR-030).
2. **Fail open.** A crash or bad rule must never cut anyone's internet.
3. **Own network only.** The app is for networks the user owns or administers.
4. **Metadata, never payloads.** Store who talked to whom, when, how much. Never packet contents.
5. **Local only.** No telemetry, no cloud, no accounts.
6. **No new listener** beyond `127.0.0.1` and **no new outbound network call** without an ADR (ADR-011; the calls that exist are the version check of ADR-028, made by the app, the block list download of ADR-033, made by the service, the echo requests of ADR-041, and the speed test of ADR-042, made by the app on a click).
7. **OS APIs only.** No packet capture (pktmon, Npcap, WinDivert) without an ADR (ADR-003).
8. **English only** in UI, docs, code and commits (ADR-004).

## 3. Commands

Run from the repository root. Use only these; do not invent parallel ways.

| Command | What it does |
|---|---|
| `bun install` | Install web and Tauri CLI dependencies |
| `bun run dev` | Tauri desktop app with hot reload |
| `bun run dev:server` | Backend only (`spiderred-service`) on `127.0.0.1:47821` |
| `bun run dev:web` | Vite dev server on `http://localhost:5173` (proxies `/api` to the backend) |
| `bun run gen:types` | Regenerate TypeScript API types from Rust |
| `bun run data:oui` | Refresh the bundled IEEE vendor list (`crates/core/data/oui.tsv`, ADR-018). Needs internet, run by hand |
| `bun run data:psl` | Refresh the bundled public suffix list (`crates/core/data/public_suffixes.txt`, MPL-2.0 data, ICANN section). Needs internet, run by hand |
| `bun run soak` | Run the backend for 30 minutes (`--minutes N`) and check CPU and memory against the M3 budgets. Not part of `check`, run by hand |
| `bun run fmt` | Format Rust and web code |
| `bun run check` | Everything CI runs: `check:rust` + `check:web` |
| `bun run check:rust` | `cargo fmt --check`, clippy (`-D warnings`), tests, `cargo deny check`, generated-types drift check |
| `bun run check:web` | ESLint, `tsc`, Vitest, production build |
| `bun run build` | Release build with NSIS installer (`scripts/build.ts`). Signs when `SPIDERRED_SIGN_COMMAND` is set and writes the update signature when `TAURI_SIGNING_PRIVATE_KEY` is set (ADR-028) |
| `bun run smoke:install` | Installs the built installer on this PC, checks the service, uninstalls. Elevated shell only, changes the PC, run by hand and by the release workflow. Not part of `check` |

**`bun run check` must pass before you say work is done.** If you cannot run it, say so; never claim it passes.

## 4. Architecture

```
crates/core     spiderred-core     Pure: API types, domain model, the OS traits (`net_source`) and `Host`, pure logic. No I/O.
crates/winnet   spiderred-winnet   The Windows layer, ONLY crate with FFI / unsafe: the OS traits, service control, file ACLs.
crates/store    spiderred-store    SQLite, embedded migrations, repositories.
crates/server   spiderred-server   axum router, security middleware, SSE, monitor loop, run().
crates/service  spiderred-service  Binary: console mode, the Windows Service (`service`, `install`, `uninstall`, `stop`), logging.
apps/desktop    spiderred-desktop  Tauri v2 binary: window, tray, uses the service or starts the server in-process, shows alerts.
web/                               React app.
```

- **Dependency direction:** `core` ← `winnet`, `store`, `server`. `server` never imports `winnet`; it takes a `core::host::Host`: `NetReader` and `LanProbe` always, and `ServiceHost` (`DnsHost`, `SecretBox`, `ProgramBlocker`, `CallerCheck`, `HttpsFetch`) only in the Windows Service. A part that needs the service checks `host.service`, never a flag. Only the binaries (`service`, `desktop`) pick concrete types.
- **Unsafe/FFI** exists only in `crates/winnet/src/ffi/`. Every `unsafe` block has a `// SAFETY:` comment saying why it is sound. All other crates start with `#![forbid(unsafe_code)]`.
- **New crate or dependency: ask first.** Add it once in the root `Cargo.toml` under `[workspace.dependencies]`, then reference it with `workspace = true`. Web dependencies need the same approval.
- **Licenses:** `cargo deny check` must pass. Allowed: MIT, MIT-0, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Unicode-3.0, Zlib, MPL-2.0, CC0-1.0, BSL-1.0. Extending the list needs an ADR. GPL and AGPL never.
- **Windows-only code** is allowed only in `winnet` and `apps/desktop`. Other crates must compile and test on any OS.

## 5. Rust rules

- Edition 2024; toolchain pinned in `rust-toolchain.toml`. Do not change it without saying so.
- Errors: `thiserror` enums in library crates, `anyhow` only in binaries (`service`, `desktop`). Never `Box<dyn Error>` in a public API.
- No `unwrap()`, `expect()`, `panic!`, `todo!`, `unimplemented!` outside tests. Clippy denies them. Handle or propagate.
- Logging: `tracing` only (`info!`, `warn!`, `error!`, `debug!`). Never `println!`/`eprintln!`/`dbg!`. Never log MAC or IP lists at `info` level or above beyond counts.
- **Never block the async runtime.** Windows API calls and SQLite go through `tokio::task::spawn_blocking`.
- Visibility: `pub(crate)` by default. Make an item `pub` only when another crate uses it.
- Modules: `foo.rs` plus `foo/` directory. Never `mod.rs`.
- Docs: every crate starts with `//!`; every `pub` item has `///`.
- Newtypes for identifiers and MACs (`DeviceId`, `MacAddress`). No bare `String` or `i64` for domain ids.
- Time: `jiff::Timestamp` in code, integer Unix milliseconds in SQLite, RFC 3339 strings on the wire.
- Async shutdown: pass a `tokio_util::sync::CancellationToken`; every long task selects on it.
- Tests:
  - Unit tests in the same file under `#[cfg(test)] mod tests`.
  - Integration tests in the crate's `tests/` directory.
  - Name tests `does_x_when_y`.
  - Prefer hand-written fakes (`FakeNetSource`) over mock frameworks.
  - Tests may use `unwrap`/`expect`. Integration test files (`tests/*.rs`) start with `#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test helpers may panic on failure")]`.
- Formatting and lint config live in `rustfmt.toml`, `clippy.toml` and `[workspace.lints]`. Do not add `#[allow]` without a one-line reason comment.

## 6. API rules

- Base path `/api/v1`. JSON, camelCase fields.
- List responses are `{ "items": [...] }`, never a bare array.
- Partial update is `PATCH` with only the changed fields.
- An action that is not a field update is `POST /api/v1/<resource>/{id}/<verb>` with a small JSON body, for example `POST /api/v1/devices/{id}/merge`. It answers with the changed resource, 404 for an unknown id and 422 when the action is not possible.
- Deleting a whole collection is `DELETE /api/v1/<resource>` and answers 204 with no body (`DELETE /api/v1/history`).
- Making one item is `POST /api/v1/<resource>` and answers 201 with the new item (`POST /api/v1/rules`). Removing one item is `DELETE /api/v1/<resource>/{id}`: 204 with no body, 404 for an unknown id.
- Errors are RFC 9457 `application/problem+json` with `type`, `title`, `status`, `detail`. Never leak internal error text or file paths in `detail`.
- Every request carries `Authorization: Bearer <token>` (ADR-019), except the CORS preflight. The web app reads the token through `api/connection.ts`; never put it in a URL or a log.
- Plain-word explanations of programs and websites are long. A list that repeats names (`ConnectionList`) sends them once in an `about` map keyed by name; a short list (`NamedUsage`) carries `about` on each item.
- Combining two devices (`POST /api/v1/devices/{id}/merge`) needs a Windows administrator only when either device has a rule, because the rules move with it. Without a rule it is open. The router and This PC cannot be combined with another device: 422.
- Anything that changes what is blocked (rules, pause, undo, lists) needs the sender to be a Windows administrator: 403 `needs-admin` otherwise, 422 `needs-service` in the in-process backend. Reading is open. The service finds the sender from the connection (ADR-030), so a handler that changes control takes the `Caller` extractor and calls `require_admin`.
- Switching the home name server (`PATCH /api/v1/settings` with `dnsSensor`, either way) needs the same: it decides whether website and device rules work and opens a firewall rule. Other settings are open to every user.
- A field that is written and never read back, such as the router password (`POST /api/v1/router/connect`, ADR-035), is never returned by any endpoint, never logged, and hidden from `Debug`. The answer says only what is saved. A route that makes SpiderRed talk to a router needs a Windows administrator to change it: 403 `needs-admin`, 422 `needs-service` in the in-process backend. A failed try answers 422 `router-refused` or `router-unreachable` and saves nothing.
- An action on a whole collection is `POST /api/v1/<resource>/<verb>` with a small JSON body, for example `POST /api/v1/block-lists/refresh` with `{ "force": true }`. Work that takes a while answers 202 with the collection and goes on in the background, and the web app watches the collection until it is done. The block lists are downloaded by the service from the fixed addresses of the catalog (ADR-033): a request never carries an address or the text of a list, and it needs a Windows administrator.
- **Why is this blocked?** (`GET /api/v1/rules/check?name=`, ADR-045) is a read: open to every user, 422 `invalid-rule` for text that holds no website name. How many lookups were blocked is `GET /api/v1/history/blocked?range=`, with names and no devices.
- **Search now** (`POST /api/v1/discovery/scan`) is open to every user and answers 202 with the network summary. 422 `cannot-search` when search is off or the network is not home, 429 `too-soon` within a minute of the last press (ADR-044).
- Live updates: `GET /api/v1/events` (SSE). The web app reads it with `fetch`, because `EventSource` cannot send the header. Event names are `<resource>.changed`. Events carry no data (ADR-008), except `live.changed`, which carries one point of the speed chart (ADR-040).
- **Every wire type is defined in `spiderred-core::api`** with `#[derive(Serialize, TS)]` and `#[serde(rename_all = "camelCase")]`. Generated TypeScript lands in `web/src/api/generated/`. Regenerate with `bun run gen:types`. Never hand-write API types in TypeScript and never edit generated files.
- A new endpoint needs: DTO in `core::api`, route in `server`, an `oneshot` test in `crates/server/tests/`, a handler in `web/src/test/handlers.ts`, and a line in this section if it sets a new convention.

## 7. Database rules

- Migrations are files `crates/store/migrations/NNNN_name.sql`, numbered from `0001`. **Append-only: never edit a migration that is on `main`.** Add a new one.
- `STRICT` tables, snake_case names, `*_ms` suffix for Unix-millisecond integer columns.
- Multi-row writes happen in one explicit transaction.
- No SQL outside `spiderred-store`.
- Queries use bound parameters. Never build SQL with `format!`.

## 8. Frontend rules

- TypeScript: `strict`, `noUncheckedIndexedAccess`, `verbatimModuleSyntax`. (`exactOptionalPropertyTypes` stays off: it breaks shadcn/Radix generated code.)
- No `any`. No non-null `!`. `as` only at a validated boundary, with a comment.
- File names kebab-case (`device-list.tsx`). Components PascalCase, named exports only (no default exports, except where a tool requires it). Route files follow TanStack Router conventions.
- Structure: `routes/` (thin, composition only), `features/<name>/` (components + query hooks), `components/ui/` (shadcn), `components/kit/` (the app's own reusable parts, ADR-047), `components/layout/`, `api/` (client, keys, SSE), `lib/` (pure helpers).
- **Server state only through TanStack Query hooks** in `features/*/`. No `fetch` inside components. Query keys come from `api/query-keys.ts`.
- Local UI state with `useState`/`useReducer`. No global state library without an ADR.
- Browser storage (`localStorage`) only for flags about the screen, such as "the welcome was seen", and only through one helper in `lib/` (`screen-flags.ts`: welcome seen, theme, narrow menu, speed unit) that survives blocked storage. Never server data, the API token or personal data.
- React Compiler is on: do not write `useMemo`/`useCallback`/`React.memo` by hand unless a profiler shows a need, with a comment.
- Styling: Tailwind classes only, merge with `cn()`. No CSS files except the Tailwind entry. shadcn components live in `components/ui/`; add or update them with the shadcn CLI (`bunx --bun shadcn@latest add <name>`), do not hand-edit. Known CLI quirk: it may write `from "cn"`; the correct import is `from "@/lib/utils"`, fix it right after adding.
- Every query-driven view renders **loading, empty and error** states. Each route has an error boundary.
- Accessibility: use Radix/shadcn primitives, every control has an accessible name, everything is keyboard reachable, color is never the only signal.
- Tests (Vitest + Testing Library + MSW): query by role or label, never by CSS class or test id unless nothing else works. Test behavior, not implementation.
- Lint and format: ESLint (typescript-eslint strict type-checked, react-hooks, jsx-a11y, TanStack plugins) and Prettier. Do not disable a rule without a one-line reason.

## 9. Plain-language copy

All text that a user reads, in the app and in `README.md`, follows these rules. Code comments, ADRs and `DEVELOPMENT.md` are for developers: write them in normal technical terms ("DNS server", "TC bit"), short and exact. Plain-language rewrites make them longer and vaguer.

The rules for user text:

1. Short sentences. One idea each. Aim for a reader aged 12.
2. No jargon without help. If a term is unavoidable (router, IP address, MAC address), add a tooltip or a "What is this?" line that explains it.
3. Say what it means for the user, then what they can do.
4. No fear words ("threat", "attack", "dangerous") unless something is actually unsafe.
5. Human numbers and times: "2 minutes ago", "1.3 MB", not epoch values or bytes.
6. Be honest about the unknown: "Unnamed device", "We can't tell", not made-up guesses.
7. Name things by what they are to the user: "Your router", "This PC", "Programs using the network".

## 10. Git and workflow

- **Conventional Commits:** `feat(server): add devices endpoint`. Types: `feat`, `fix`, `refactor`, `perf`, `test`, `docs`, `build`, `ci`, `chore`. Subject imperative, at most 72 characters.
- Work directly on `main` (ADR-016). Commit only when `bun run check` is green. One logical change per commit.
- User-visible change → add a line to `CHANGELOG.md` (Keep a Changelog format, under `Unreleased`).
- Finishing a roadmap item → tick its checkbox in `docs/ROADMAP.md`.
- Changing a decision → new ADR in `docs/DECISIONS.md`. Do not rewrite an accepted ADR except to mark it superseded or to add a short amendment under it. Keep each ADR short: what is decided and why, in technical terms (ADR-036).
- **Releasing:** follow `docs/DEVELOPMENT.md`, section **Releasing**. A commit on `main` whose subject starts with `chore: release` plus a space tags that commit and starts the release build (`.github/workflows/release-on-commit.yml`), so never use that subject for anything else. The build makes a **draft**; publishing it is public. Do not push a release commit, push a tag or publish a release unless the user asked for that release.
- **Definition of done:** code, tests, `bun run check` green, docs/CHANGELOG updated, no `TODO` without a roadmap link, copy follows section 9.

## 11. Instructions for Claude

- Ask before adding a dependency or crate, and before changing an ADR or a ground rule.
- Never edit generated or vendored files: `web/src/api/generated/`, `web/src/routeTree.gen.ts`, `apps/desktop/gen/`. Never hand-edit `web/src/components/ui/` (use the shadcn CLI).
- Keep `README.md` non-technical: no code, no jargon without explanation.
- Do not claim something works until you ran the command that proves it. Report failures with the actual output.
- Do not add features, endpoints or UI beyond what the current task asks. Note ideas in `docs/ROADMAP.md` instead.
- Do not commit secrets, local databases (`*.db`) or `.env` files.
- Match the surrounding code's style; do not reformat unrelated code.

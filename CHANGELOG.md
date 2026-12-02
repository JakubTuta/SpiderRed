# Changelog

All notable changes are recorded here. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versioning: [Semantic Versioning](https://semver.org/) once releases start.

## [Unreleased]

### Added

- Project foundation: repository, licenses (MIT OR Apache-2.0), roadmap, decisions log, contributor standards, README.
- Desktop app (Tauri) with a tray icon, close-to-tray and single-instance behavior.
- Overview screen: how this PC is connected, its address, the router and name servers.
- Devices screen: devices seen on the network, saved between runs, with names you can set.
- Activity screen: programs on this PC that are using the network right now.
- Live updates: screens refresh by themselves when something changes.
- Windows installer (`bun run build`): per-user, no administrator prompt, desktop shortcut, optional start with Windows (tray only).
- Local-only HTTP API (`/api/v1`) with Host and Origin checks, and a standalone `spiderred-service` for development.

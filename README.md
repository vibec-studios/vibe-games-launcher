<div align="center">

# Vibe Games Launcher

**Spiele installieren, aktualisieren und starten – aus beliebigen Quellen.**<br>
*Install, update and launch games – from any source.*

[![CI](https://github.com/vibec-studios/vibe-games-launcher/actions/workflows/ci.yml/badge.svg)](https://github.com/vibec-studios/vibe-games-launcher/actions/workflows/ci.yml)
![License](https://img.shields.io/badge/license-Apache--2.0-0e7c86)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-16161a)

<img src="docs/images/launcher-detail.png" alt="Spieldetail im Vibe Games Launcher" width="100%">

</div>

**Deutsch** · [English](#english)

## Was ist das?

Dieses Repository enthält alles Öffentliche rund um **Vibe Games**:

| Teil | Ordner | |
|---|---|---|
| **Desktop-Launcher** | [`apps/launcher`](apps/launcher) | Tauri 2 (Rust) + Svelte 5. Bibliothek, Spieldetail mit Banner, Galerie, Update-Log, Dateiliste; Installieren / Aktualisieren / Spielen / Deinstallieren; fortsetzbare Downloads mit Pause und SHA-256-Prüfung; Konten; aktualisiert sich selbst. |
| **Source-Protokoll** | [`docs/PROTOCOL.md`](docs/PROTOCOL.md), [`schema/`](schema), [`crates/vibe-source-protocol`](crates/vibe-source-protocol) | Offene, versionierte Spezifikation (JSON über HTTPS), JSON-Schemas und gemeinsame Rust-Typen. |
| **Mini-Source-Server** | [`crates/vibe-source-server`](crates/vibe-source-server), [`Dockerfile`](Dockerfile) | Eigene Source selbst hosten – eine Binary bzw. ein Docker-Image mit Admin-Web-UI. Anleitung: [`docs/SELF-HOSTING.md`](docs/SELF-HOSTING.md). |
| **Source-Host-Bibliothek** | [`crates/vibe-source-host`](crates/vibe-source-host) | Katalog, Dateien mit Range-Requests, Uploads, Medien, GitHub-Release-Import (auch aus privaten Repos über ein Server-Token), Admin-API. Grundlage des Mini-Servers und des offiziellen Backends. |
| **Admin-UI** | [`admin-ui`](admin-ui) | Svelte-Oberfläche für Spiele, Banner, Galerie, Update-Logs, Versionen, Builds und Dateien. API: [`docs/ADMIN-API.md`](docs/ADMIN-API.md). |

### Screenshots

| | |
|---|---|
| <img src="docs/images/launcher-library.png" alt="Bibliothek mit zwei Sources" width="100%"> | <img src="docs/images/launcher-download.png" alt="Download pausiert" width="100%"> |
| Bibliothek mit zwei Sources · *Library with two sources* | Fortsetzbarer Download · *Resumable download* |
| <img src="docs/images/launcher-detail-dark.png" alt="Spieldetail (dunkel)" width="100%"> | <img src="docs/images/admin-versionen-dunkel.png" alt="Admin-UI des Mini-Servers" width="100%"> |
| Dunkles Farbschema · *Dark theme* | Admin-UI des Mini-Servers · *Mini server admin UI* |

### Sources

Spiele kommen aus **Sources** – das ist nur eine URL, unter der ein `source.json` liegt. Voreingestellt ist die
offizielle Source **`https://games.henny.dev`** (Konto nötig für Downloads). Weitere Sources fügt man im Launcher
unter *Einstellungen → Sources* hinzu. Eine eigene Source betreibt man mit dem Mini-Server – oder mit jedem
statischen Webserver, der Range-Requests kann ([Protokoll §7](docs/PROTOCOL.md#7-statische-sources)).

```sh
docker run -d -p 8080:8080 -v vibe-data:/data \
  -e PUBLIC_URL=https://games.example.org -e ADMIN_USERNAME=admin -e ADMIN_PASSWORD='mind. 12 Zeichen' \
  ghcr.io/vibec-studios/vibe-source-server:latest
# → https://games.example.org/admin/
```

### Launcher herunterladen

[Releases](https://github.com/vibec-studios/vibe-games-launcher/releases/latest) → `Vibe Games_<version>_x64-setup.exe`
(Windows, ohne Admin-Rechte). Linux (AppImage/deb) und macOS (dmg) werden mitgebaut.

### Entwickeln

```sh
# Rust: Protokoll, Bibliothek, Mini-Server
cargo test -p vibe-source-protocol -p vibe-source-host -p vibe-source-server

# Launcher (Details: apps/launcher/README.md)
cd apps/launcher && pnpm install && pnpm tauri dev

# Admin-UI
cd admin-ui && pnpm install && pnpm dev

# Mini-Server lokal
ADMIN_USERNAME=admin ADMIN_PASSWORD=dev-password-123 PUBLIC_URL=http://localhost:8080 \
  cargo run -p vibe-source-server
```

Das Default-Source wird zentral in [`apps/launcher/src-tauri/defaults.json`](apps/launcher/src-tauri/defaults.json)
festgelegt (Build- und Laufzeit-Override: `VIBE_GAMES_DEFAULT_SOURCE`).

### Lizenz

Quellcode: [Apache-2.0](LICENSE). Namen, Logos und Artwork sowie die offiziellen Dienste sind davon ausgenommen –
siehe [NOTICE](NOTICE). Forks verwenden bitte einen eigenen Namen und eine eigene Default-Source.

---

<a id="english"></a>

## English

This repository contains the public parts of **Vibe Games**:

- **Desktop launcher** (`apps/launcher`, Tauri 2 + Svelte 5): library, game page with banner background, gallery,
  changelog and file list; install / update / play / uninstall; resumable downloads with pause and SHA-256
  verification; accounts stored in the OS keychain; self-updating.
- **Source protocol** (`docs/PROTOCOL.md`, `schema/`, crate `vibe-source-protocol`): an open, versioned JSON-over-HTTPS
  specification with JSON schemas and shared Rust types. *(The spec is written in German; field names and the
  schemas are language-neutral.)*
- **Mini source server** (`crates/vibe-source-server`, `Dockerfile`): self-host your own source as a single binary
  or Docker image with an admin web UI – games, banners, galleries, changelogs, versions and builds (upload, URL or
  GitHub release import, including private repos via a server-side token). See `docs/SELF-HOSTING.md`.
- **Source host library** (`crates/vibe-source-host`) and **admin UI** (`admin-ui`), shared by the mini server and
  the official backend.

The launcher ships with the official source `https://games.henny.dev`; more sources can be added in
*Settings → Sources*. Source code is licensed under Apache-2.0; names, logos, artwork and access to the official
services are not (see [NOTICE](NOTICE)).

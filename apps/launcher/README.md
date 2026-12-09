# Vibe Games Launcher

Desktop-Launcher von Vibe Craft Studios. Er lädt Spiele aus beliebigen **Sources** (Protokoll:
[`docs/PROTOCOL.md`](../../docs/PROTOCOL.md), Typen: Crate `vibe-source-protocol`), installiert, aktualisiert und
startet sie.

- **Technik:** Tauri 2 (Rust) + Svelte 5 / Vite / TypeScript
- **Produkt:** „Vibe Games“, Identifier `eu.vibecraft.games`, Binary `vibe-games`
- **Plattformen:** Windows zuerst (NSIS + MSI); Linux (deb, AppImage) und macOS (app, dmg) bauen ebenfalls.

![Bibliothek](../../docs/images/launcher-library.png)

![Spieldetail (hell)](../../docs/images/launcher-detail.png)

## Schnellstart

Voraussetzungen: Rust (stable), `tauri-cli` 2 (`cargo install tauri-cli --version ^2`), Node 24, pnpm.
Unter Linux zusätzlich die [Tauri-Systempakete](https://v2.tauri.app/start/prerequisites/) (webkit2gtk 4.1 usw.).

```sh
cd apps/launcher
pnpm install

# lokale Test-Source (In-Memory-Katalog mit drei Spielen) starten
node tests/fixtures/fixture-server.mjs --port 8790 --throttle 3000
# mit Konto-API (auth.mode = account, Downloads nur angemeldet; Demo-Konto demo / demo-passwort)
node tests/fixtures/fixture-server.mjs --port 8791 --auth

# Launcher gegen die Test-Source, mit eigenem Datenordner
VIBE_GAMES_DEFAULT_SOURCE=http://127.0.0.1:8790 VIBE_GAMES_DATA_DIR=./.dev-data cargo tauri dev
```

Falls die WebView im Dev-Modus Vite-Anfragen nicht lädt (unter Windows manchmal Timeouts), geht es auch ohne
Dev-Server: `cargo tauri build --debug --no-bundle` und dann `target/debug/vibe-games(.exe)` direkt starten.

## Prüfen und testen

```sh
pnpm check          # svelte-check (0 Fehler, 0 Warnungen erwartet)
pnpm test           # Vitest (Formatierung, Status-Logik, Filter, Markdown-Sanitizing)
pnpm build          # Frontend nach dist/

cargo fmt -p vibe-games-launcher --check
cargo clippy -p vibe-games-launcher --all-targets -- -D warnings
cargo test -p vibe-games-launcher   # Unit-Tests + Engine-Tests gegen lokalen axum-Server
```

Die Engine-Tests (`src-tauri/tests/engine.rs`) starten pro Test einen lokalen HTTP-Server
(`src-tauri/tests/common/mod.rs`) mit Range, ETag/304, absichtlich defekten Dateien, Drosselung, geschützten
Pfaden und einer Konto-API-Attrappe. Sie decken Dateilisten- und Archiv-Installation, Update, Resume per Range,
Pause/Fortsetzen/Abbrechen, SHA-Neuversuch, böswillige ZIP-Pfade, Reparieren, Token-Refresh, `same_origin`,
Offline-Cache, Protokollversion und Auto-Update ab. `src-tauri/tests/early_access.rs` prüft persönliche Kataloge
(Early Access): `source.json` mit Anmeldung, Spiele erscheinen nach dem Anmelden und verschwinden nach dem
Abmelden.

### E2E

Alle wichtigen Elemente tragen stabile `data-testid`s (z. B. `game-tile`, `action-install`, `download-panel`
mit `data-state`/`data-phase`, `source-add-input`, `login-form`). Für manuelle oder skriptgesteuerte Tests lässt
sich die WebView2 unter Windows per CDP steuern:

```sh
WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333 target/debug/vibe-games.exe
# danach z. B. http://127.0.0.1:9333/json → webSocketDebuggerUrl → Runtime.evaluate / Page.captureScreenshot
```

## Release-Build

```sh
# signierte Updater-Artefakte (Schlüssel liegt NICHT im Repo)
export TAURI_SIGNING_PRIVATE_KEY=~/.tauri/vibe-games-launcher.key   # Pfad oder Inhalt des Schlüssels
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""
cargo tauri build                      # Windows: NSIS + MSI (+ .sig-Dateien)

# ohne Schlüssel: Updater-Artefakte abschalten
cargo tauri build --config '{"bundle":{"createUpdaterArtifacts":false}}'
```

`tauri-cli` 2.11 wertet `TAURI_SIGNING_PRIVATE_KEY_PATH` nicht aus (Fehler „A public key has been found, but no
private key“); `TAURI_SIGNING_PRIVATE_KEY` akzeptiert aber auch einen Dateipfad.

Ergebnis unter `target/release/bundle/{nsis,msi}/`. Der Launcher aktualisiert sich selbst über
`tauri-plugin-updater` (Endpoint: `latest.json` des neuesten GitHub-Releases von
`vibec-studios/vibe-games-launcher`, Signaturprüfung mit dem Pubkey in `tauri.conf.json`). In Debug-Builds und
mit `VIBE_GAMES_NO_SELF_UPDATE=1` sucht er beim Start nicht automatisch nach Launcher-Updates.

Das Icon wird aus `app-icon.svg` erzeugt: `cargo tauri icon app-icon.svg` (danach `icons/android` und `icons/ios`
löschen).

## Konfiguration

| Variable | Wirkung |
|---|---|
| `VIBE_GAMES_DATA_DIR` | Datenordner statt des System-Standards |
| `VIBE_GAMES_DEFAULT_SOURCE` | Default-Source(s), kommagetrennt – zur **Build-Zeit** eingebrannt und zur **Laufzeit** überschreibbar |
| `VIBE_GAMES_SECRETS` | `file` (unverschlüsselt in `secrets.json`, nur für Tests/Entwicklung) oder `memory`; Standard: Schlüsselbund |
| `VIBE_GAMES_LOG` | Log-Filter (`tracing`-Syntax, z. B. `debug` oder `vibe_games_launcher_lib=trace`) |
| `VIBE_GAMES_NO_SELF_UPDATE` | gesetzt: keine automatische Launcher-Update-Prüfung |

Default-Sources: Laufzeit-Env → Build-Env → `src-tauri/defaults.json`
(`{"defaultSources":["https://games.henny.dev"]}`). Nutzer:innen können Default-Sources deaktivieren und
später wiederherstellen; eigene Sources werden zusätzlich gespeichert.

### Datenablage

Standard-Datenordner: Windows `%APPDATA%\eu.vibecraft.games`, Linux `~/.local/share/eu.vibecraft.games`,
macOS `~/Library/Application Support/eu.vibecraft.games`.

| Pfad | Inhalt |
|---|---|
| `settings.json` | Sources, deaktivierte Defaults, Installationsordner, Theme, Kanal, Auto-Update, Install-ID |
| `installed.json` | installierte Spiele inkl. Liste der verwalteten Dateien (Pfad, Größe, SHA-256) |
| `queue.json` | Download-Warteschlange (überlebt Neustarts; Teil-Downloads werden fortgesetzt) |
| `accounts.json` | angezeigte Kontodaten je Source (keine Tokens) |
| `cache/sources/` | `source.json`/Manifeste mit ETag (Offline-Betrieb) |
| `cache/media/` | Medien-Cache (24 h, ETag) |
| `logs/launcher.log` | Log |
| `games/<spiel>/` | Standard-Installationsordner; `.vibe-staging/` darin = Teil-Downloads |

Refresh-Tokens und Zugangsschlüssel liegen im **Schlüsselbund** des Systems (Dienst `eu.vibecraft.games`),
Access-Tokens nur im Speicher.

## Architektur

```
src/                    Svelte-Frontend
  lib/api.ts            Typen + invoke-Wrapper + Events
  lib/state.svelte.ts   App-Zustand (Runes), reagiert auf Events
  lib/markdown.ts       marked + DOMPurify (kein Roh-HTML, Links nur http/https/mailto → System-Browser)
  views/                Bibliothek, Spieldetail, Einstellungen
src-tauri/src/
  lib.rs                Tauri-Setup, Plugins, vgmedia://-Protokoll, Command-Registrierung
  commands.rs           dünne Tauri-Commands → Core
  core.rs               Kern ohne Tauri-Abhängigkeit (Events über EventSink, dadurch testbar)
  catalog.rs            source.json/Manifeste: ETag, Offline-Cache, Protokollprüfung, Validierung;
                        source.json mit Anmeldung (persönlicher Katalog, z. B. Early Access)
  auth.rs               Konto-API, Token-Refresh (pro Source serialisiert), same_origin
  install/              Warteschlange, Downloads (Range-Resume, SHA), ZIP-Entpacken, Installieren/Reparieren
  launch.rs             Spielstart ohne Shell, Pfadprüfung, Umgebungsvariablen (§3)
  media.rs              Medien-Proxy mit Cache und Token bei auth.required = all
```

**Sicherheit:** strikte CSP (keine externen Ressourcen; Medien laufen über das eigene `vgmedia:`-Protokoll),
minimale Capabilities, Pfade aus Manifesten werden mit `safe_relative_path`/`join_safe` geprüft und nie direkt
aus dem Frontend übernommen; das Frontend übergibt nur Schlüssel (`<sourceKey>:<gameId>`).

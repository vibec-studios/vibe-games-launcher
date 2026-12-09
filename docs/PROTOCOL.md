# Vibe Games Source-Protokoll – Version 1

Eine **Source** ist ein HTTPS-Server, der einen Spielekatalog als JSON ausliefert. Der Vibe Games Launcher
liest beliebig viele Sources; die offizielle Source ist `https://games.henny.dev`. Jede:r kann mit dem
Mini-Source-Server aus diesem Repository ([SELF-HOSTING.md](SELF-HOSTING.md)) oder mit einem beliebigen
statischen Webserver eine eigene Source betreiben.

Normative Typen: Rust-Crate [`vibe-source-protocol`](../crates/vibe-source-protocol) ·
JSON-Schemas: [`schema/`](../schema) (aus der Crate erzeugt).

> Die Schlüsselwörter MUSS, SOLL und KANN sind im Sinne von RFC 2119 zu lesen.

## 1. Grundlagen

- Transport: HTTPS. `http://` ist nur für `localhost`/`127.0.0.1`/`[::1]`/`*.localhost` zulässig (Entwicklung).
- Kodierung: UTF-8, `Content-Type: application/json`. Feldnamen in `camelCase`.
- **Basis-URL**: Die Adresse der Source, normalisiert mit abschließendem `/` (z. B. `https://games.henny.dev/`).
  Gibt jemand `https://example.org/spiele/source.json` ein, ist die Basis `https://example.org/spiele/`.
- **URLs** in Dokumenten DÜRFEN absolut oder relativ sein; relative URLs werden nach RFC 3986 gegen die Basis
  aufgelöst. Nur `http(s)` ist erlaubt.
- **Zeitstempel**: RFC 3339 (`2026-12-03T12:33:55Z`).
- **IDs** (Source, Spiel): `[a-z0-9][a-z0-9._-]{0,63}`. **Versionen**: `[A-Za-z0-9][A-Za-z0-9._+-]{0,63}`
  (empfohlen SemVer ohne `v`).
- **Vorwärtskompatibilität**: Clients MÜSSEN unbekannte Felder ignorieren. `protocol` wird nur bei
  inkompatiblen Änderungen erhöht; ein Client lehnt Dokumente mit höherer `protocol`-Version ab und zeigt
  „Source benötigt neueren Launcher“.
- **Fehler** aller JSON-Endpunkte: `{ "error": { "code": "…", "message": "…" } }` (siehe §6).
- **Caching**: Server SOLLEN `ETag`/`Last-Modified` setzen; Clients SOLLEN bedingte Anfragen stellen.
  Inhaltsadressierte Dateien (`files/<sha256>`) sind unveränderlich (`Cache-Control: public, max-age=31536000, immutable`).

## 2. `GET /source.json`

```json
{
  "protocol": 1,
  "id": "henny-games",
  "name": "Vibe Games",
  "description": "Offizielle Spiele von Vibe Craft Studios",
  "icon": "media/source-icon.png",
  "homepage": "https://games.henny.dev",
  "auth": {
    "mode": "account",
    "required": "downloads",
    "api": "api/v1",
    "registration": true,
    "gameTokens": true
  },
  "services": { "multiplayer": "https://mp.henny.dev" },
  "updatedAt": "2026-12-03T13:00:00Z",
  "games": [
    {
      "id": "salzwind",
      "title": "Salzwind – Die Insel Möwenfels",
      "summary": "3D-Open-World-Piratenabenteuer für bis zu 8 Leute.",
      "icon": "media/salzwind/icon.png",
      "banner": "media/salzwind/banner.jpg",
      "latestVersion": "0.3.0",
      "updatedAt": "2026-12-03T12:33:55Z",
      "tags": ["Abenteuer", "Multiplayer"],
      "platforms": ["windows-x86_64"],
      "manifest": "games/salzwind/manifest.json"
    }
  ]
}
```

| Feld | Pflicht | Bedeutung |
|---|---|---|
| `protocol` | ja | `1` |
| `id`, `name` | ja | Kennung und Anzeigename der Source |
| `description`, `icon`, `homepage` | nein | |
| `auth` | nein | siehe §5; fehlt es, ist alles öffentlich |
| `services.multiplayer` | nein | Basis-URL der Multiplayer-API, wird Spielen als `HENNY_MP_URL` übergeben |
| `games[]` | ja | sichtbare Spiele; `manifest` = URL des Manifests (Standard `games/<id>/manifest.json`) |
| `games[].cover` | nein | Kachelbild; fehlt es, nimmt der Launcher `banner` |
| `games[].earlyAccess` | nein | `true` = Early-Access-Spiel, nur im persönlichen Katalog freigeschalteter Konten (auch im Manifest) |

`source.json` MUSS immer öffentlich abrufbar sein (auch bei `auth.required = "all"`), damit der Launcher
weiß, wie er sich anmelden muss.

Schickt der Launcher eine Anmeldung mit (`Authorization: Bearer …`, §5), DARF der Server einen **persönlichen
Katalog** liefern: die öffentliche Liste plus Spiele, für die das Konto freigeschaltet ist (Early Access,
`earlyAccess: true`). Er antwortet dann mit `Cache-Control: private, no-cache` und `Vary: Authorization`.
Ein ungültiges oder abgelaufenes Token führt bei `source.json` nie zu `401`, sondern zur öffentlichen Liste.
Manifeste und Dateien von Early-Access-Spielen gibt es nur mit der Anmeldung eines freigeschalteten Kontos
(sonst `401` ohne bzw. `404` mit fremder Anmeldung).

## 3. `GET /games/<id>/manifest.json`

```json
{
  "protocol": 1,
  "id": "salzwind",
  "title": "Salzwind – Die Insel Möwenfels",
  "summary": "…",
  "description": "Markdown …",
  "developer": "Vibe Craft Studios",
  "icon": "media/salzwind/icon.png",
  "banner": "media/salzwind/banner.jpg",
  "gallery": [
    { "kind": "image", "url": "media/salzwind/1.jpg", "thumbnail": "media/salzwind/1-thumb.jpg", "caption": "Teerkrug am Morgen", "width": 1920, "height": 1080 }
  ],
  "tags": ["Abenteuer"],
  "links": [{ "label": "Website", "url": "https://example.org" }],
  "latest": "0.3.0",
  "versions": [
    {
      "version": "0.3.0",
      "title": "Waffen, Nebenmissionen & lebendigere Insel",
      "releasedAt": "2026-12-03T12:33:55Z",
      "channel": "stable",
      "changelog": "## Neu\n- …",
      "builds": [
        {
          "platform": "windows-x86_64",
          "size": 251658240,
          "files": [
            { "path": "Salzwind.exe", "size": 97000000, "sha256": "…64 hex…" },
            { "path": "Salzwind.pck", "size": 154658240, "sha256": "…" }
          ],
          "launch": { "executable": "Salzwind.exe", "args": [], "workingDir": ".", "env": {} }
        }
      ]
    }
  ]
}
```

### Versionen

- `versions` ist **neueste zuerst** sortiert. Jede Version hat ihr eigenes Update-Log (`changelog`, Markdown
  ohne HTML) und optional `title`/`releasedAt`.
- `channel`: `stable` (Standard), `beta` oder ein freier Name. `latest` = neueste stabile Version und MUSS in
  `versions` vorkommen. Der Launcher installiert im Kanal `stable` immer `latest`; im Kanal `beta` die
  neueste Beta, falls sie neuer als `latest` ist.
- Ein Update ist verfügbar, wenn die Zielversion des Kanals von der installierten Version abweicht (der
  Launcher vergleicht nicht numerisch – die Reihenfolge der Liste ist maßgeblich, ein Rückzug auf eine
  ältere Version ist also möglich).

### Builds

Ein Build gilt für eine Plattform: `windows-x86_64`, `windows-aarch64`, `linux-x86_64`, `linux-aarch64`,
`macos-x86_64`, `macos-aarch64`, `macos-universal` oder `any`. Ein Launcher wählt den exakten Treffer, sonst
einen kompatiblen (`any`; `macos-universal` auf jedem Mac; `windows-x86_64` auf Windows-ARM).

Ein Build liefert seine Dateien auf eine von zwei Arten:

1. **Dateiliste** (`files`, empfohlen). Jede Datei hat `path`, `size`, `sha256` und optional `url`
   (Standard: `files/<sha256>`, inhaltsadressiert) sowie `executable` (Unix-Ausführbar-Bit). Updates laden
   nur Dateien, deren `sha256` sich geändert hat. `size` des Builds MUSS die Summe der Dateigrößen sein.
2. **Archiv** (`archive`: `url`, `format: "zip"`, `size`, `sha256`, optional `stripPrefix`). Der Launcher lädt
   das Archiv, prüft die Prüfsumme und entpackt es (jeder Eintrag wird wie ein `path` geprüft).

Sind beide gesetzt, nutzt der Launcher die Dateiliste.

**Pfade** (`files[].path`, `launch.executable`, `launch.workingDir`, Archiv-Einträge) sind relativ zum
Installationsordner, mit `/` getrennt und MÜSSEN folgende Regeln erfüllen (sonst lehnt der Launcher den
Build ab): nicht leer, max. 512 Bytes/32 Ebenen, nicht absolut, kein `\`, kein Laufwerksbuchstabe, keine
`.`/`..`-Segmente, kein `:` `<` `>` `"` `|` `?` `*`, kein Segment endet auf `.` oder Leerzeichen, keine
reservierten Windows-Namen (`CON`, `NUL`, `COM1` …). Pfade dürfen sich ohne Groß-/Kleinschreibung nicht
doppeln.

### Start

`launch.executable` (relativer Pfad, bei Dateilisten MUSS er in `files` vorkommen), `args` (Liste, keine
Shell!), `workingDir` (relativ, Standard Installationsordner), `env` (zusätzliche Variablen). Der Launcher
setzt zusätzlich:

| Variable | Inhalt |
|---|---|
| `VIBE_GAMES_SOURCE` | Basis-URL der Source |
| `VIBE_GAMES_GAME_ID`, `VIBE_GAMES_VERSION` | Spiel und installierte Version |
| `VIBE_GAMES_USER_ID`, `VIBE_GAMES_USERNAME` | nur bei Anmeldung an dieser Source |
| `VIBE_GAMES_TOKEN`, `VIBE_GAMES_TOKEN_EXPIRES` | Spiel-Token (§5.3), nur wenn `auth.gameTokens` |
| `HENNY_MP_URL` | `services.multiplayer` der Source |

## 4. Dateien

- `GET /files/<sha256>` (bzw. die `url` aus dem Manifest) liefert den Inhalt, entweder direkt oder über eine
  Umleitung (`307`) auf einen anderen Host. Dorthin darf kein `Authorization`-Header mitgeschickt werden.
- Server MÜSSEN `Range: bytes=<start>-[<end>]` unterstützen (`206 Partial Content`, `Content-Range`,
  `Accept-Ranges: bytes`; `416` bei ungültigem Bereich) – darauf beruhen Pause/Fortsetzen.
- `HEAD` SOLL unterstützt werden. `Content-Length` MUSS gesetzt sein.
- Der Launcher prüft nach jedem Download SHA-256 und Größe; bei Abweichung wird die Datei verworfen und
  einmal komplett neu geladen.
- Medien (Banner, Icons, Galerie) sind normale URLs; Server SOLLEN sie mit langem Cache ausliefern.

## 5. Anmeldung

`auth.mode`:

- `none` – keine Anmeldung.
- `key` – der Betreiber vergibt **Zugangsschlüssel**; der Launcher fragt den Schlüssel einmal ab, speichert
  ihn im Schlüsselbund des Betriebssystems und schickt ihn als `Authorization: Bearer <key>`.
- `account` – Konten über die Konto-API (§5.1).

`auth.required`: `none` (alles öffentlich), `downloads` (Dateien/Archive nur angemeldet), `all` (auch Manifeste
und Medien; `source.json` bleibt öffentlich). Ohne gültige Anmeldung antwortet der Server `401` mit
`{"error":{"code":"auth_required",…}}`.

Der Launcher sendet Anmeldedaten **nur an den Ursprung der Source** (Schema+Host+Port der Basis-URL), nie an
fremde Hosts aus absoluten URLs.

Ist der Nutzer angemeldet, schickt der Launcher die Anmeldung auch beim Abruf von `source.json` mit (die
`auth`-Angaben dafür stammen aus dem zuletzt geladenen `source.json`; fehlt dieses oder ändern sie sich, lädt er
einmal mit den neuen Angaben nach). So kann eine Source angemeldeten Konten einen persönlichen Katalog liefern
(z. B. Early-Access-Spiele, `earlyAccess: true`). Nach dem Anmelden, Registrieren oder Abmelden lädt der Launcher
die Source neu; nicht mehr gelistete, aber installierte Spiele bleiben installiert und startbar (ohne Updates).

### 5.1 Konto-API (`auth.mode = "account"`)

Basis: `<source-basis>/<auth.api>` (Standard `api/v1/`).

| Methode | Pfad | Body | Antwort |
|---|---|---|---|
| POST | `auth/register` | `{ email, username, password }` | `201` Token-Antwort |
| POST | `auth/login` | `{ login, password, device? }` – `login` = E-Mail **oder** Nutzername | Token-Antwort |
| POST | `auth/refresh` | `{ refreshToken }` | Token-Antwort, Refresh-Token wird **rotiert** |
| POST | `auth/logout` | `{ refreshToken }` | `204` |
| POST | `auth/game-token` | `{ gameId }` (Bearer) | `{ token, expiresAt, multiplayerUrl? }` |
| GET | `me` | – (Bearer) | Konto |
| POST | `me/password` | `{ currentPassword, newPassword }` (Bearer) | `204`, andere Sitzungen werden beendet |

Token-Antwort:

```json
{ "accessToken": "<JWT>", "refreshToken": "<opak>", "expiresIn": 900, "tokenType": "Bearer",
  "user": { "id": "<uuid>", "username": "henny", "email": "…", "emailVerified": false, "createdAt": "…" } }
```

Regeln: Nutzername 3–24 Zeichen `[A-Za-z0-9_.-]`, beginnt mit Buchstabe/Ziffer, eindeutig ohne
Groß-/Kleinschreibung; E-Mail eindeutig (klein geschrieben verglichen); Passwort mind. 10 Zeichen.
Fehlercodes: `validation_failed` (400), `email_taken`/`username_taken` (409), `invalid_credentials` (401, auch
bei unbekanntem Konto – keine Konto-Aufzählung), `account_disabled` (403), `invalid_refresh_token` (401),
`rate_limited` (429, mit `Retry-After`).

Refresh-Token-Wiederverwendung (ein bereits rotiertes Token wird erneut benutzt) SOLL die ganze
Token-Familie widerrufen.

### 5.2 JWT

Access-Tokens sind JWTs mit `alg: EdDSA` (Ed25519) und `kid`; die öffentlichen Schlüssel stehen unter
`GET /.well-known/jwks.json` (JWK `kty: OKP`, `crv: Ed25519`). Claims: `iss` (Basis-URL ohne `/`), `sub`
(Konto-ID), `aud` (`vibe-games`), `exp`, `iat`, `jti`, `name` (Nutzername).

### 5.3 Spiel-Tokens

`POST auth/game-token` gibt ein JWT mit `aud: "henny-mp"`, `game: <gameId>` und längerer Laufzeit (Standard
12 h) aus. Der Launcher holt es bei jedem Spielstart und übergibt es als `VIBE_GAMES_TOKEN`. Dienste wie die
Henny Multiplayer-Services prüfen es offline über das JWKS der Source.

## 6. Fehlercodes (allgemein)

| HTTP | `code` | |
|---|---|---|
| 400 | `validation_failed`, `bad_request` | |
| 401 | `auth_required`, `invalid_token`, `invalid_credentials` | |
| 403 | `forbidden`, `account_disabled` | |
| 404 | `not_found` | |
| 409 | `conflict`, `email_taken`, `username_taken` | |
| 413 | `too_large` | |
| 416 | `range_not_satisfiable` | |
| 429 | `rate_limited` | `Retry-After`-Header |
| 5xx | `internal`, `unavailable` | |

## 7. Statische Sources

Eine Source ohne Konten kann aus einem statischen Webserver bestehen: `source.json`,
`games/<id>/manifest.json`, `files/<sha256>` und Medien als Dateien. Der Webserver muss nur Range-Requests
unterstützen (nginx, Caddy, GitHub Pages, S3 tun das).

## 8. Versionierung dieses Dokuments

| Protokoll | Stand | Änderungen |
|---|---|---|
| 1 | 2026-12 | erste Version |
| 1 | 2026-12 | §9 Release-Manifest für GitHub-Releases (optionale Konvention, kein Protokollwechsel) |

## 9. Release-Manifest für GitHub-Releases (optional)

Keine Pflicht des Protokolls, sondern eine Konvention zwischen Spiel-Teams und Sources, die Builds aus
GitHub-Releases importieren (`vibe-source-host` unterstützt sie). Ein Release enthält:

- jede Spieldatei als eigenes Asset (GitHub-Asset-Namen enthalten kein `/`: Dateien in Unterordnern werden
  als `ordner.datei`, `ordner_datei` oder nur `datei` hochgeladen, z. B. `patches/hotfix1.pck` →
  `patches.hotfix1.pck`),
- ein Asset `manifest.json` (max. 1 MB),
- optional zusätzlich ein ZIP mit allen Dateien (für manuelle Downloads).

```json
{
  "id": "salzwind",
  "title": "Salzwind – Die Insel Möwenfels",
  "version": "0.4.0",
  "engine": "4.7.2-stable (official)",
  "builds": [
    {
      "platform": "windows-x86_64",
      "size": 198408924,
      "files": [
        { "path": "Salzwind.exe", "size": 109268480, "sha256": "d34d36f3…" },
        { "path": "Salzwind.pck", "size": 6315528, "sha256": "2848938b…" }
      ],
      "launch": { "executable": "Salzwind.exe", "args": [], "workingDir": ".", "env": {} }
    }
  ]
}
```

- `builds[]` hat dieselbe Form wie ein Build in §3 (nur Dateiliste; `url` und `archive` werden ignoriert, die
  Source liefert die Dateien selbst unter `files/<sha256>` aus). Es gelten dieselben Pfad- und Prüfregeln.
- `version` SOLL dem Release-Tag ohne führendes `v` entsprechen (`vibe-source-host` lehnt Abweichungen ab).
- `id`, `title`, `engine` sind informativ.
- Builds SOLLEN deterministisch sein: Gleicher Inhalt ergibt denselben SHA-256, dann lädt eine Source bei
  einem Update nur geänderte Dateien – und der Launcher ebenso.

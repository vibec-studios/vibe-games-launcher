# Admin-API (`vibe-source-host`)

Die Admin-API steckt in der Bibliothek [`vibe-source-host`](../crates/vibe-source-host) und wird vom
Mini-Source-Server ([SELF-HOSTING.md](SELF-HOSTING.md)) ebenso wie vom offiziellen Backend ausgeliefert.
Die Admin-Web-UI (`admin-ui/`, ausgeliefert unter `/admin/`) nutzt ausschließlich diese API.

## Grundregeln

- Basis: `/admin/api/`. JSON in `camelCase`, UTF-8. Zeitstempel RFC 3339 (UTC).
- Fehler: `{ "error": { "code": "…", "message": "…" } }` (wie im [Protokoll](PROTOCOL.md#6-fehlercodes-allgemein)).
- **Sitzung**: Cookie `vibe_admin_session` (`HttpOnly; SameSite=Strict; Path=/`, bei `https` zusätzlich
  `Secure`). Ohne gültige Sitzung: `401 auth_required`.
- **CSRF-Schutz**: Jeder mutierende Request (`POST`, `PUT`, `PATCH`, `DELETE`) auf `/admin/api/…` MUSS den
  Header `X-Vibe-Admin: 1` tragen, sonst `403 csrf_failed`. (Browser können diesen Header nicht
  cross-origin setzen; die Admin-API hat kein CORS.)
- Listen werden als `{ "items": [...] }` geliefert, paginierte Listen zusätzlich mit `total`
  (`?limit=` Standard 50, max. 200, `?offset=` Standard 0).
- Alle Rechte werden serverseitig geprüft; alle Admins haben dieselben Rechte.
- Mutierende Aktionen landen im Audit-Log.

### Fehlercodes der Admin-API

| HTTP | `code` | Bedeutung |
|---|---|---|
| 400 | `validation_failed`, `bad_request` | Eingabe ungültig |
| 400 | `github_not_configured` | Kein `GITHUB_TOKEN` gesetzt (nur für private Repos/Rate-Limit nötig) |
| 401 | `auth_required` | keine/abgelaufene Sitzung |
| 401 | `invalid_credentials` | Login fehlgeschlagen |
| 401 | `totp_required` | Passwort korrekt, 2FA-Code fehlt (erneut mit `totp` senden) |
| 401 | `invalid_totp` | 2FA-Code falsch |
| 403 | `csrf_failed` | Header `X-Vibe-Admin: 1` fehlt |
| 403 | `forbidden` | Aktion nicht erlaubt (z. B. letzten Admin löschen) |
| 404 | `not_found` | |
| 409 | `conflict` | existiert bereits / Zustand passt nicht (z. B. falscher Upload-Offset) |
| 413 | `too_large` | Limit überschritten |
| 415 | `unsupported_media_type` | Bildformat nicht erlaubt |
| 429 | `rate_limited` | zu viele Login-Versuche (`Retry-After`) |
| 502 | `github_error`, `upstream_error` | GitHub/URL nicht erreichbar oder Fehler |

## Gemeinsame Objekte

```ts
type Media = {
  id: string; url: string;            // z. B. "/media/<sha256>.png" (Pfad relativ zum Server-Root)
  thumbnailUrl: string | null;        // Vorschau, max. 640 px breit
  mime: string; size: number; width: number; height: number; createdAt: string;
};

type LaunchConfig = { executable: string; args: string[]; workingDir: string | null; env: Record<string, string> };

type Build = {
  id: number; versionId: number; platform: string;    // z. B. "windows-x86_64"
  size: number; fileCount: number; launch: LaunchConfig;
  origin: string | null;              // z. B. "upload:Salzwind.zip", "github:owner/repo@v0.3.0/Salzwind-windows.zip", "url:https://…"
  createdAt: string;
  files?: { path: string; size: number; sha256: string; executable: boolean }[];  // nur in GET /builds/{id}
};

type Version = {
  id: number; gameId: string; version: string; title: string | null;
  channel: string;                    // "stable" | "beta" | frei
  changelog: string | null;           // Markdown
  releasedAt: string | null; published: boolean;
  isLatest: boolean;                  // effektive "latest"-Version des Spiels
  origin: string | null; createdAt: string; updatedAt: string;
  builds: Build[];                    // ohne files
};

type GalleryItem = { id: string; media: Media; caption: string | null; position: number };

type Game = {
  id: string; title: string; summary: string | null; description: string | null; // Markdown
  developer: string | null; website: string | null;
  tags: string[]; links: { label: string; url: string }[];
  visibility: "draft" | "hidden" | "public"; // Entwurf: unsichtbar; versteckt: nur per direktem Manifest-Link; öffentlich
  sortOrder: number;
  icon: Media | null; banner: Media | null; cover: Media | null; logo: Media | null;
  gallery: GalleryItem[];
  latestOverride: string | null;      // manuell gesetzte latest-Version (null = automatisch)
  latest: string | null;              // effektiv: Override oder neueste veröffentlichte stabile Version
  versionCount: number; platforms: string[]; storageBytes: number;
  createdAt: string; updatedAt: string;
};

type Job = {
  id: string; kind: "build_import" | "gc";
  status: "queued" | "running" | "succeeded" | "failed";
  phase: string | null;               // "download" | "verify" | "extract" | "store" | "done"
  message: string | null;             // menschenlesbarer Fortschritt
  progress: number | null;            // 0..1, null = unbestimmt
  bytesDone: number; bytesTotal: number | null;
  error: { code: string; message: string } | null;
  result: any | null;                 // build_import: { buildId, versionId, version, platform, fileCount, size, launchSuggested }
  gameId: string | null; version: string | null;
  createdAt: string; startedAt: string | null; finishedAt: string | null;
};
```

## Meta & Sitzung

### `GET /admin/api/meta` (ohne Anmeldung)

```json
{
  "product": "vibe-source-server", "productName": "Vibe Source", "version": "0.1.0",
  "sourceName": "Meine Spiele", "publicUrl": "https://games.example.org",
  "features": {
    "users": false, "totp": true, "accessKeys": true,
    "github": { "tokenConfigured": true, "webhookConfigured": false, "pollMinutes": 10 }
  },
  "auth": { "mode": "key", "required": "downloads" },
  "authOverridden": false, "multiplayerOverridden": false,
  "limits": { "maxUploadBytes": 8589934592, "chunkBytes": 33554432, "maxMediaBytes": 20971520 },
  "storage": "local"
}
```

`features` kann vom Host um weitere Flags ergänzt werden. `authOverridden`/`multiplayerOverridden`: der Host
legt `auth` bzw. `services.multiplayer` fest – die UI zeigt die Werte dann nur an.

### Anmeldung

| Methode | Pfad | Body | Antwort |
|---|---|---|---|
| POST | `/admin/api/auth/login` | `{ username, password, totp? }` | `200 { admin }` + Cookie; `401 totp_required` wenn 2FA aktiv und `totp` fehlt |
| POST | `/admin/api/auth/logout` | – | `204` |
| GET | `/admin/api/auth/me` | – | `{ admin }` |
| POST | `/admin/api/auth/password` | `{ currentPassword, newPassword }` | `204` (andere Sitzungen enden) |
| POST | `/admin/api/auth/totp/setup` | – | `{ secret, otpauthUrl, qrPng }` (`qrPng` = `data:image/png;base64,…`) |
| POST | `/admin/api/auth/totp/enable` | `{ code }` | `{ admin }` |
| POST | `/admin/api/auth/totp/disable` | `{ password }` | `{ admin }` |

`Admin = { id, username, totpEnabled, createdAt, lastLoginAt, isSelf }`. Passwörter: mind. 10 Zeichen.
Login-Rate-Limit: 10 Fehlversuche je IP bzw. je Nutzername in 15 Minuten → `429 rate_limited`.

### Admins

| Methode | Pfad | Body | Antwort |
|---|---|---|---|
| GET | `/admin/api/admins` | – | `{ items: Admin[] }` |
| POST | `/admin/api/admins` | `{ username, password }` | `201 Admin` |
| POST | `/admin/api/admins/{id}/password` | `{ newPassword, resetTotp? }` | `204` (Sitzungen des Admins enden) |
| DELETE | `/admin/api/admins/{id}` | – | `204` (nicht sich selbst, nicht den letzten) |

## Übersicht, Einstellungen, Audit

- `GET /admin/api/overview` →
  `{ games: { total, public, hidden, draft }, versions, builds, storage: { blobCount, blobBytes }, recentJobs: Job[], github: { links, autoLinks, lastPollAt } }`
- `GET /admin/api/settings` →
  `{ id, name, description, homepage, icon: Media|null, authRequired, multiplayerUrl, auth, authOverridden, multiplayerOverridden, publicUrl, webhookUrl }`
  (`auth` = effektiver `auth`-Block aus `source.json`).
- `PATCH /admin/api/settings` `{ id?, name?, description?, homepage?, iconMediaId?, authRequired?, multiplayerUrl? }` → Settings.
  `authRequired` ∈ `none|downloads|all`. Ist `authOverridden`/`multiplayerOverridden`, führt das Ändern des
  jeweiligen Felds zu `409 conflict`. `null` entfernt optionale Felder.
- `GET /admin/api/audit?limit=&offset=` →
  `{ items: [{ id, at, adminId, adminUsername, action, target, details, ip }], total }`.

## Spiele

| Methode | Pfad | Body | Antwort |
|---|---|---|---|
| GET | `/admin/api/games` | – | `{ items: Game[] }` (ohne `gallery`, `description`) |
| POST | `/admin/api/games` | `{ id, title, summary?, visibility? }` | `201 Game` (Standard-Sichtbarkeit `draft`) |
| GET | `/admin/api/games/{gameId}` | – | `Game` |
| PATCH | `/admin/api/games/{gameId}` | beliebige Felder von `Game` außer `id` + `iconMediaId`, `bannerMediaId`, `coverMediaId`, `logoMediaId` (`null` entfernt), `latestOverride` | `Game` |
| DELETE | `/admin/api/games/{gameId}` | – | `204` (Versionen/Builds werden gelöscht, Blobs später per GC) |
| PUT | `/admin/api/games/order` | `{ ids: string[] }` | `{ items: Game[] }` |
| POST | `/admin/api/games/{gameId}/gallery` | `{ mediaId, caption? }` | `201 GalleryItem` |
| PATCH | `/admin/api/games/{gameId}/gallery/{itemId}` | `{ caption }` | `GalleryItem` |
| DELETE | `/admin/api/games/{gameId}/gallery/{itemId}` | – | `204` |
| PUT | `/admin/api/games/{gameId}/gallery` | `{ order: string[] }` (Item-IDs) | `{ items: GalleryItem[] }` |

Spiel-IDs: `[a-z0-9][a-z0-9._-]{0,63}`, unveränderlich.

## Versionen & Builds

| Methode | Pfad | Body | Antwort |
|---|---|---|---|
| GET | `/admin/api/games/{gameId}/versions` | – | `{ items: Version[] }` (neueste zuerst) |
| POST | `/admin/api/games/{gameId}/versions` | `{ version, title?, channel?, changelog?, releasedAt?, published? }` | `201 Version` |
| GET | `/admin/api/games/{gameId}/versions/{version}` | – | `Version` |
| PATCH | `/admin/api/games/{gameId}/versions/{version}` | `{ version?, title?, channel?, changelog?, releasedAt?, published? }` | `Version` |
| DELETE | `/admin/api/games/{gameId}/versions/{version}` | – | `204` |
| POST | `/admin/api/games/{gameId}/versions/{version}/builds` | siehe unten | `202 { job: Job }` |
| GET | `/admin/api/builds/{buildId}` | – | `Build` inkl. `files` |
| PATCH | `/admin/api/builds/{buildId}` | `{ platform?, launch? }` | `Build` |
| DELETE | `/admin/api/builds/{buildId}` | – | `204` |
| GET | `/admin/api/blobs/{sha256}?filename=` | – | Datei-Download (`Content-Disposition: attachment`) |

„latest“: automatisch die neueste veröffentlichte Version im Kanal `stable` (Reihenfolge: `releasedAt`,
sonst Anlagezeitpunkt, neueste zuerst). Über `PATCH /games/{id}` mit `latestOverride` manuell
überschreibbar (muss eine veröffentlichte Version sein; `null` = automatisch).

**Build anlegen** (`POST …/versions/{version}/builds`):

```json
{
  "platform": "windows-x86_64",
  "source": { "type": "upload", "uploadId": "…" },
  "format": "auto",
  "launch": null,
  "replace": false
}
```

- `source`: `{ type: "upload", uploadId }` (abgeschlossener Upload, siehe unten) ·
  `{ type: "url", url }` (HTTPS-URL, ZIP oder Einzeldatei) · `{ type: "github", repo: "owner/name", assetId }`.
- `format`: `auto` (ZIP an Magic-Bytes erkennen), `zip`, `file` (Einzeldatei; Dateiname aus Upload/URL/Asset).
- `launch`: optional; fehlt es, wird die Startdatei vorgeschlagen (z. B. die einzige `.exe` im Wurzelordner).
- `replace`: vorhandenen Build derselben Plattform ersetzen (sonst `409 conflict`).
- ZIPs werden geprüft (Pfad-Traversal, Symlinks, Zip-Bomb: Gesamtgröße/Anzahl/Verhältnis), ein gemeinsamer
  Wurzelordner wird abgeschnitten, jede Datei landet inhaltsadressiert (SHA-256) im Blob-Speicher.

## Uploads (gestückelt)

Cloudflare & Co. lassen nur ~100 MB pro Request durch, daher werden große Dateien in Stücken hochgeladen.

| Methode | Pfad | Body | Antwort |
|---|---|---|---|
| POST | `/admin/api/uploads` | `{ kind: "build" \| "media", filename, size }` | `201 Upload` |
| PUT | `/admin/api/uploads/{id}?offset=N` | Rohdaten (`application/octet-stream`), max. `chunkBytes` | `Upload` |
| GET | `/admin/api/uploads/{id}` | – | `Upload` (zum Fortsetzen: `received`) |
| POST | `/admin/api/uploads/{id}/complete` | `{ sha256? }` | `Upload` (`status: "complete"`; bei `kind: "media"` mit `media`) |
| DELETE | `/admin/api/uploads/{id}` | – | `204` |

`Upload = { id, kind, filename, size, received, status: "uploading" | "complete", sha256: string|null, chunkBytes, media?: Media, createdAt }`.
`offset` MUSS gleich `received` sein (sonst `409 conflict`, der Client fragt dann `GET` und setzt fort).
`size` ≤ `limits.maxUploadBytes`. Bei `complete` wird die Größe und – falls angegeben – der SHA-256
geprüft (`400 validation_failed` bei Abweichung). Nicht verwendete Uploads werden nach 24 h gelöscht.

## Medien

- `POST /admin/api/media?filename=bild.png` – Rohdaten im Body (max. 20 MB) → `201 Media`.
  Erlaubt: PNG, JPEG, WebP, GIF (an Magic-Bytes erkannt, sonst `415`). Breite/Höhe werden ausgelesen, eine
  Vorschau (max. 640 px breit) erzeugt.
- `GET /admin/api/media/{id}` → `Media`.
- Medien, die nirgends verwendet werden, entfernt die Speicherbereinigung (nach der Schonfrist).

## Jobs

- `GET /admin/api/jobs?limit=&offset=&gameId=` → `{ items: Job[], total }` (neueste zuerst)
- `GET /admin/api/jobs/{id}` → `Job` (die UI fragt während `queued`/`running` ca. jede Sekunde ab)

## Speicher

- `GET /admin/api/storage` →
  `{ backend: "local"|"s3", blobCount, blobBytes, referencedCount, referencedBytes, unreferencedCount, unreferencedBytes, mediaCount, mediaBytes, uploads: { count, bytes }, games: [{ gameId, title, fileCount, bytes }], lastGc: { at, deletedBlobs, freedBytes, deletedMedia } | null, gcGraceHours }`
- `POST /admin/api/storage/gc` → `{ deletedBlobs, freedBytes, deletedMedia }` (unreferenzierte Blobs, die älter
  als die Schonfrist sind; laufende Uploads/Jobs bleiben unberührt).

## GitHub

Der Server lädt Release-Assets selbst über die GitHub-API (auch aus privaten Repos, mit dem serverseitigen
`GITHUB_TOKEN`) und prüft den `digest` (SHA-256). Launcher laden nie direkt von GitHub.

| Methode | Pfad | Body | Antwort |
|---|---|---|---|
| GET | `/admin/api/github/releases?repo=owner/name` | – | `{ items: Release[] }` (max. 30, neueste zuerst) |
| POST | `/admin/api/games/{gameId}/github-import` | `{ repo, assetId, platform, version, title?, changelog?, channel?, releasedAt?, publish?, replace?, launch?, tag? }` | `202 { job }` (legt die Version an, falls nötig) |
| GET | `/admin/api/github/links?gameId=` | – | `{ items: GithubLink[] }` |
| POST | `/admin/api/github/links` | `{ gameId, repo, assetPattern, platform, channel?, autoImport?, prereleasesAsBeta?, publish? }` | `201 GithubLink` |
| PATCH | `/admin/api/github/links/{id}` | Teilfelder | `GithubLink` |
| DELETE | `/admin/api/github/links/{id}` | – | `204` |
| POST | `/admin/api/github/links/{id}/poll` | – | `{ link: GithubLink, jobs: Job[] }` (jetzt prüfen) |

```ts
type Release = {
  id: number; tag: string; version: string;  // version = tag ohne führendes "v"
  name: string | null; body: string | null; prerelease: boolean; draft: boolean;
  publishedAt: string | null; htmlUrl: string;
  assets: { id: number; name: string; size: number; contentType: string; digest: string | null; platformGuess: string | null }[];
};
type GithubLink = {
  id: string; gameId: string; repo: string; assetPattern: string;  // z. B. "*-windows.zip" (* und ?)
  platform: string; channel: string; autoImport: boolean; prereleasesAsBeta: boolean; publish: boolean;
  lastPollAt: string | null; lastPollStatus: "ok" | "not_modified" | "error" | null; lastError: string | null;
  lastImportedTag: string | null; createdAt: string;
};
```

Auto-Import: Für Verknüpfungen mit `autoImport` fragt der Server alle `GITHUB_POLL_MINUTES` (Standard 10,
mit ETag) die Releases ab; zusätzlich nimmt `POST /hooks/github` Webhooks an (Event `release`, Aktion
`published`, Signatur `X-Hub-Signature-256` = HMAC-SHA256 mit `GITHUB_WEBHOOK_SECRET`). Pre-Releases werden
nur mit `prereleasesAsBeta` (als Kanal `beta`) importiert. Bereits importierte Tags werden nicht erneut
importiert. `publish` legt fest, ob automatisch importierte Versionen sofort veröffentlicht werden.

## Zugangsschlüssel (`features.accessKeys`)

Nur im Mini-Server (Modus `key`). Der Launcher sendet den Schlüssel als `Authorization: Bearer <key>`.

| Methode | Pfad | Body | Antwort |
|---|---|---|---|
| GET | `/admin/api/access-keys` | – | `{ items: AccessKey[] }` |
| POST | `/admin/api/access-keys` | `{ name, expiresAt? }` | `201 { key: "vgk_…", accessKey: AccessKey }` (Klartext nur jetzt!) |
| POST | `/admin/api/access-keys/{id}/revoke` | – | `AccessKey` |
| DELETE | `/admin/api/access-keys/{id}` | – | `204` |

`AccessKey = { id, name, prefix, createdAt, lastUsedAt, expiresAt, revokedAt, active }`. Gespeichert wird nur
der SHA-256-Hash.

## Nutzer (`features.users`, vom Host implementiert)

Der Mini-Server hat keine Nutzerkonten. Ein Host (z. B. das offizielle Backend mit `auth.mode = "account"`)
implementiert diese Routen selbst, sichert sie mit `require_admin`/`AdminSession` ab und setzt
`features.users = true`; die Admin-UI zeigt dann den Bereich „Nutzer“.

| Methode | Pfad | Body | Antwort |
|---|---|---|---|
| GET | `/admin/api/users?q=&limit=&offset=` | – | `{ items: User[], total }` (`q` sucht in Nutzername/E-Mail) |
| GET | `/admin/api/users/{id}` | – | `User & { sessions: [{ id, device, createdAt, lastUsedAt, ip }] }` |
| PATCH | `/admin/api/users/{id}` | `{ disabled?, emailVerified? }` | `User` |
| POST | `/admin/api/users/{id}/logout-all` | – | `204` |
| DELETE | `/admin/api/users/{id}` | – | `204` |

`User = { id, username, email, emailVerified, disabled, createdAt, lastLoginAt }`.

## Öffentliche Endpunkte (zur Einordnung)

Siehe [PROTOCOL.md](PROTOCOL.md): `GET /source.json`, `GET /games/<id>/manifest.json`, `GET|HEAD /files/<sha256>`
(Range), `GET /media/<sha256>.<ext>`, `GET /health`, `POST /hooks/github`. Eine gültige Admin-Sitzung
erlaubt den Zugriff auch dann, wenn `auth.required` greift (für Vorschauen in der UI).

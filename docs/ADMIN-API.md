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
  prunedAt: string | null;            // Dateien automatisch bereinigt (siehe Speicher)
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
  `{ games: { total, public, hidden, draft, earlyAccess }, earlyAccess: { pending }, versions, builds, storage: { blobCount, blobBytes }, recentJobs: Job[], github: { links, autoLinks, lastPollAt } }`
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

`visibility` ∈ `draft` (nicht abrufbar), `hidden` (nicht gelistet, per Link abrufbar), `public`,
`early_access` (nur für freigeschaltete Mitglieder eines Early-Access-Programms, siehe unten).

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
  `{ type: "uploads", files: [{ uploadId, path }] }` (Einzeldateien mit Zielpfad, nichts wird entpackt) ·
  `{ type: "url", url }` (HTTPS-URL, ZIP oder Einzeldatei) · `{ type: "github", repo: "owner/name", assetId }` ·
  `{ type: "githubManifest", repo: "owner/name", releaseId, manifestAssetId }` (Einzeldateien laut
  Release-Manifest, siehe [GitHub](#github)).
- `format`: `auto` (ZIP an Magic-Bytes erkennen), `zip`, `file` (Einzeldatei; Dateiname aus Upload/URL/Asset).
  Bei `githubManifest` ohne Bedeutung.
- `launch`: optional; fehlt es, wird die Startdatei vorgeschlagen (z. B. die einzige `.exe` im Wurzelordner) –
  bei `githubManifest` gilt dann die Startkonfiguration aus der `manifest.json`.
- `replace`: vorhandenen Build derselben Plattform ersetzen (sonst `409 conflict`).
- `baseBuildId`: optional, Teil-Update. Der neue Build übernimmt alle Dateien dieses Builds (gleiches Spiel,
  gleiche Plattform); gelieferte Dateien ersetzen gleichnamige oder kommen dazu. Die Startkonfiguration wird
  übernommen, wenn `launch` fehlt. Nicht mit `githubManifest`.
- `createVersion`: optional, `{ title?, changelog?, channel?, releasedAt?, publish? }`. Legt die Version zusammen
  mit dem fertigen Build an; schlägt der Import fehl, entsteht keine leere Version. Gibt es die Version schon:
  `409 conflict`. Ohne diesen Block muss sie existieren. Bei Uploads ohne `launch` gilt die Startkonfiguration
  des neuesten Builds der Plattform weiter, sofern dessen Startdatei noch dabei ist.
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
  `{ backend: "local"|"s3", blobCount, blobBytes, referencedCount, referencedBytes, unreferencedCount, unreferencedBytes, mediaCount, mediaBytes, uploads: { count, bytes }, games: [{ gameId, title, fileCount, bytes }], lastGc: { at, deletedBlobs, freedBytes, deletedMedia, prunedVersions } | null, gcGraceHours, gcIntervalMinutes, retention: { enabled, keepVersions }, cdn: CdnStatus | null }`
- `POST /admin/api/storage/gc` → `{ deletedBlobs, freedBytes, deletedMedia, prunedVersions, pruneSkipped }`
  (unreferenzierte Blobs, die älter als die Schonfrist sind; laufende Uploads/Jobs bleiben unberührt). Ist
  `retention` eingeschaltet, fallen vorher alte Versionen weg; `pruneSkipped`: nicht, weil gerade ein Import läuft.
- `PUT /admin/api/storage/retention` `{ enabled, keepVersions }` (1–100) → dasselbe. Standard: aus. Bei jeder
  Bereinigung bleiben je Spiel, Kanal und Plattform die neuesten `keepVersions` veröffentlichten Builds, ältere
  werden gelöscht. Immer erhalten bleiben Entwürfe und die effektive `latest`-Version; neuere Builds zählen erst,
  wenn sie älter als die Schonfrist sind. Der Versionseintrag samt Update-Log bleibt (`Version.prunedAt`), der
  GitHub-Auto-Import holt ihn nicht zurück.
- `GET /admin/api/storage/retention/preview?keepVersions=` → `{ builds: [{ gameId, title, version, channel, platform }], bytes }`
  (was jetzt gelöscht würde; `bytes` ohne Dateien, die andere Builds noch nutzen).
- `PUT /admin/api/storage/cdn/{gameId}` `{ enabled }` → `CdnStatus` (Download-Speicher für ein Spiel ein-/ausschalten).
  `CdnStatus`: `{ healthy, error, bytes, unusedBytes, uploading, uploadBytes, games: [{ gameId, title, enabled, versions: [{ version, channel, platform }], bytes, readyBytes }] }`,
  `null` ohne `CDN_BUCKET`. `versions` ist je Plattform die neueste veröffentlichte Version, egal in welchem Kanal.
  `unusedBytes` wird etwa eine Stunde nach dem Ablösen gelöscht.

## GitHub

Der Server lädt Release-Assets selbst über die GitHub-API (auch aus privaten Repos, mit dem serverseitigen
`GITHUB_TOKEN`) und prüft den `digest` (SHA-256). Launcher laden nie direkt von GitHub.

| Methode | Pfad | Body | Antwort |
|---|---|---|---|
| GET | `/admin/api/github/releases?repo=owner/name` | – | `{ items: Release[] }` (max. 30, neueste zuerst) |
| GET | `/admin/api/github/manifest?repo=owner/name&releaseId=&assetId=` | – | `ManifestPreview` (liest die `manifest.json`; `assetId` optional) |
| POST | `/admin/api/games/{gameId}/github-import` | `{ repo, assetId, mode?, releaseId?, platform, version, title?, changelog?, channel?, releasedAt?, publish?, replace?, launch?, tag? }` | `202 { job }` (legt die Version an, falls nötig) |
| GET | `/admin/api/github/links?gameId=` | – | `{ items: GithubLink[] }` |
| POST | `/admin/api/github/links` | `{ gameId, repo, assetPattern, platform, channel?, autoImport?, prereleasesAsBeta?, publish?, mode? }` | `201 GithubLink` |
| PATCH | `/admin/api/github/links/{id}` | Teilfelder | `GithubLink` |
| DELETE | `/admin/api/github/links/{id}` | – | `204` |
| POST | `/admin/api/github/links/{id}/poll` | – | `{ link: GithubLink, jobs: Job[] }` (jetzt prüfen) |

```ts
type Release = {
  id: number; tag: string; version: string;  // version = tag ohne führendes "v"
  name: string | null; body: string | null; prerelease: boolean; draft: boolean;
  publishedAt: string | null; htmlUrl: string;
  assets: { id: number; name: string; size: number; contentType: string; digest: string | null; platformGuess: string | null }[];
  imported: { platform: string; gameId: string; version: string }[];
  manifestAssetId: number | null;            // Asset `manifest.json`, falls vorhanden
};
type GithubLink = {
  id: string; gameId: string; repo: string; assetPattern: string;  // z. B. "*-windows.zip" (* und ?)
  platform: string; channel: string; autoImport: boolean; prereleasesAsBeta: boolean; publish: boolean;
  mode: "asset" | "manifest";                 // siehe „Release-Manifest“
  lastPollAt: string | null; lastPollStatus: "ok" | "not_modified" | "error" | null; lastError: string | null;
  lastImportedTag: string | null; createdAt: string;
};
type ManifestPreview = {
  assetId: number; assetName: string;
  id: string | null; title: string | null; version: string | null; engine: string | null;
  builds: {
    platform: string; size: number; fileCount: number; executable: string;
    reusedFiles: number;                       // liegen schon im Speicher (gleicher SHA-256)
    downloadFiles: number; downloadBytes: number;
    missing: string[];                         // Pfade ohne passendes Release-Asset
    mismatched: string[];                      // Asset gefunden, aber Größe/Digest weicht ab
  }[];
};
```

### Release-Manifest (Einzeldateien)

Enthält ein Release eine `manifest.json` (Format siehe [PROTOCOL.md §9](PROTOCOL.md#9-release-manifest-für-github-releases-optional))
und jede Spieldatei als eigenes Asset, kann der Server den Build **dateiweise** importieren:

- `POST …/github-import` mit `mode: "manifest"`, `releaseId` und `assetId` = ID der `manifest.json`
  (Standard `mode: "asset"` = bisheriges Verhalten mit einem Asset).
- Die `manifest.json` (max. 1 MB) wird geladen und geprüft: Pfade wie im Protokoll (kein Traversal, keine
  Duplikate ohne Groß-/Kleinschreibung), `size` = Summe der Dateien, `launch.executable` muss in `files`
  vorkommen. Es zählt der Eintrag in `builds[]` mit genau der angefragten `platform`. Nennt das Manifest eine
  `version`, muss sie (ohne führendes `v`) zur importierten Version passen.
- Für jede Datei: Liegt ihr SHA-256 schon im Blob-Speicher, wird sie **nicht** geladen (Updates holen nur
  geänderte Dateien). Sonst sucht der Server das Asset: exakter Name = Pfad, dann Pfad mit `/` → `.`, dann
  `/` → `_`, dann der Dateiname allein (`patches/hotfix1.pck` → `patches.hotfix1.pck` / `patches_hotfix1.pck`
  / `hotfix1.pck`). Bei mehreren Treffern gewinnt ein Asset mit passendem GitHub-Digest bzw. passender Größe.
  Jede Datei wird beim Laden gehasht und muss Größe und SHA-256 aus dem Manifest haben.
- Startkonfiguration aus dem Manifest, außer `launch` ist im Request gesetzt. Versionstitel/Update-Log wie
  beim normalen Import (Release-Name/-Text).
- Fortschritt (`bytesDone`/`bytesTotal`) bezieht sich auf die Build-Größe; schon vorhandene Dateien zählen
  sofort als erledigt. Das Job-Ergebnis enthält zusätzlich `downloadedFiles`, `downloadedBytes`, `reusedFiles`.
- Fehlercodes des Jobs: `manifest_invalid`, `platform_missing`, `version_mismatch`, `asset_missing`
  (Asset fehlt im Release), `asset_mismatch` (Größe/Digest des Assets passt nicht), `size_mismatch`,
  `digest_mismatch` (geladener Inhalt passt nicht zum Manifest), `too_large`.

Auto-Import: Für Verknüpfungen mit `autoImport` fragt der Server alle `GITHUB_POLL_MINUTES` (Standard 10,
mit ETag) die Releases ab; zusätzlich nimmt `POST /hooks/github` Webhooks an (Event `release`, Aktion
`published`, Signatur `X-Hub-Signature-256` = HMAC-SHA256 mit `GITHUB_WEBHOOK_SECRET`). Pre-Releases werden
nur mit `prereleasesAsBeta` (als Kanal `beta`) importiert. Bereits importierte Tags werden nicht erneut
importiert. `publish` legt fest, ob automatisch importierte Versionen sofort veröffentlicht werden.

`mode` einer Verknüpfung: `asset` (Standard, das zum Muster passende Asset wird importiert) oder `manifest`
(das zum Muster passende Asset ist die `manifest.json`, importiert wird dateiweise wie oben). Ohne Angabe
beim Anlegen gilt `manifest`, wenn `assetPattern` genau `manifest.json` lautet. Bestehende Verknüpfungen
behalten `asset`.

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

## Early Access

Programme fassen Spiele zusammen. Admins verschicken Einladungslinks (`<PUBLIC_URL>/invite/<code>`); wer den Link
öffnet, meldet sich dort mit seinem Konto an (Konto-API der Source, `auth.mode = "account"`) und fragt Zugang an.
Freigeschaltete Mitglieder sehen die Spiele des Programms mit `visibility = early_access` in ihrem persönlichen
`source.json` und dürfen Manifest und Dateien laden. Mitglied ist die angemeldete Partei (`Principal.id` der
`DownloadAuth`, im Backend die Konto-ID).

| Methode | Pfad | Body | Antwort |
|---|---|---|---|
| GET | `/admin/api/early-access` | – | `{ programs: Program[], pending }` (`pending` = offene Anfragen gesamt) |
| POST | `/admin/api/early-access` | `{ name, description?, gameIds: string[] }` | `201 Program` |
| GET | `/admin/api/early-access/{id}` | – | `Program` |
| PATCH | `/admin/api/early-access/{id}` | `{ name?, description?, gameIds? }` (`description: null` entfernt) | `Program` |
| DELETE | `/admin/api/early-access/{id}` | – | `204` (Einladungen und Mitglieder werden gelöscht) |
| POST | `/admin/api/early-access/{id}/invites` | `{ label?, maxUses?, expiresAt? }` | `201 Invite` |
| DELETE | `/admin/api/early-access/{id}/invites/{inviteId}` | – | `204` (Link wird zurückgezogen, bleibt gelistet) |
| GET | `/admin/api/early-access/{id}/members?status=` | – | `{ members: Member[] }` (`status` ∈ `pending|approved|rejected`) |
| PUT | `/admin/api/early-access/{id}/members/{principalId}` | `{ status: "approved"\|"rejected" }` | `Member` |
| DELETE | `/admin/api/early-access/{id}/members/{principalId}` | – | `204` (Zugang entfernt; erneute Anfrage per gültigem Link möglich) |

```ts
type Program = { id; name; description: string|null; games: { id, title, visibility }[];
  counts: { pending, approved, rejected }; invites: Invite[]; createdAt; updatedAt };
type Invite = { id; code; url; label: string|null; maxUses: number|null; uses: number;
  expiresAt: string|null; revokedAt: string|null; createdAt; active: boolean };
type Member = { principalId; name: string|null; status: "pending"|"approved"|"rejected"; message: string|null;
  inviteId: string|null; inviteLabel: string|null; requestedAt; decidedAt: string|null; decidedBy: string|null };
```

Audit-Aktionen: `early_access.create|update|delete|invite_create|invite_revoke|approve|reject|remove`.

Öffentliche Endpunkte der Einladungsseite (ohne Admin-Sitzung):

| Methode | Pfad | Anmeldung | Antwort |
|---|---|---|---|
| GET | `/invite/{code}` | – | HTML-Seite (Anmelden/Registrieren über die Konto-API, Zugang anfragen) |
| GET | `/api/early-access/invites/{code}` | – | `{ program: { name, description }, games: [{ id, title, summary, icon, banner }], active, reason, reasonText }` (`reason` ∈ `revoked|expired|used_up`), `404` bei unbekanntem Code |
| GET | `/api/early-access/invites/{code}/status` | Bearer | `{ status: "none"\|"pending"\|"approved"\|"rejected", name }` |
| POST | `/api/early-access/invites/{code}/request` | Bearer | `{ message? }` (max. 500 Zeichen) → `{ status }`; ungültiger Link `410 invite_invalid` |

Eine Anfrage zählt einmal pro Konto und Programm gegen `maxUses`; wiederholte Anfragen ändern nichts.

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

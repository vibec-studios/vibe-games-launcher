# Eigene Source betreiben (`vibe-source-server`)

`vibe-source-server` ist eine fertige Source für den Vibe Games Launcher: Katalog (`source.json`),
Manifeste, Spieldateien mit Range-Support, Medien, Admin-Oberfläche unter `/admin/`, GitHub-Import und
Zugangsschlüssel. Er ist ein einzelnes Binary mit eingebauter SQLite-Datenbank. Dateien liegen lokal
oder in einem S3-kompatiblen Speicher (AWS S3, Cloudflare R2, MinIO …).

Protokoll: [PROTOCOL.md](PROTOCOL.md) · Admin-API: [ADMIN-API.md](ADMIN-API.md)

## Schnellstart mit Docker

```sh
git clone https://github.com/vibec-studios/vibe-games-launcher.git
cd vibe-games-launcher
cp .env.example .env                       # PUBLIC_URL, ADMIN_PASSWORD … eintragen
cp docker-compose.example.yml docker-compose.yml
docker compose up -d --build
```

Danach `https://<deine-domain>/admin/` öffnen und mit `ADMIN_USERNAME`/`ADMIN_PASSWORD` anmelden.
Der erste Admin wird nur angelegt, solange es noch keinen gibt. Ändere das Passwort danach in der
Oberfläche (**Konto & Admins**), richte am besten 2FA (TOTP) ein und entferne `ADMIN_PASSWORD` wieder aus der `.env`.

Im Launcher fügst du die Source mit ihrer Basis-URL hinzu, z. B. `https://games.example.org/`.

Ohne Compose:

```sh
docker build -t vibe-source-server .
docker run -d --name vibe-source -p 127.0.0.1:8080:8080 -v vibe-data:/data \
  -e PUBLIC_URL=https://games.example.org -e ADMIN_USERNAME=admin -e ADMIN_PASSWORD='…' \
  vibe-source-server
```

Das Image läuft als Benutzer `vibe` (UID 10001) und speichert alles unter `/data` (Volume). Der
`HEALTHCHECK` ruft `vibe-source-server healthcheck` auf, also `GET /health`. `docker stop` fährt den
Server sauber herunter: laufende Anfragen werden beendet, dann die Hintergrundaufgaben.

### Ohne Docker

```sh
cd admin-ui && pnpm install && pnpm build && cd ..
cargo build --release -p vibe-source-server --features embed-admin-ui
DATA_DIR=./data PUBLIC_URL=https://games.example.org ./target/release/vibe-source-server
```

Ohne das Feature `embed-admin-ui` liefert der Server die Oberfläche aus `ADMIN_UI_DIR`, z. B.
`ADMIN_UI_DIR=admin-ui/dist`. Ist beides nicht vorhanden, erscheint unter `/admin/` ein Hinweis; die
Admin-API funktioniert trotzdem.

## Umgebungsvariablen

| Variable | Standard | Bedeutung |
|---|---|---|
| `PUBLIC_URL` | `http://localhost:8080/` | Öffentliche Basis-URL. Bei `https://` werden Cookies `Secure` und HSTS aktiv. |
| `BIND` | `0.0.0.0:8080` | Adresse und Port des Servers |
| `DATA_DIR` | `./data` (Image: `/data`) | Datenbank `source.db`, `blobs/` (bei lokalem Speicher) und `tmp/` |
| `SOURCE_ID`, `SOURCE_NAME`, `SOURCE_DESCRIPTION` | `my-games`, `Meine Spiele` | Startwerte für `source.json`, später in der Oberfläche änderbar |
| `ADMIN_USERNAME`, `ADMIN_PASSWORD` | – | Erster Admin, nur wenn noch keiner existiert; Passwort mind. 10 Zeichen |
| `GITHUB_TOKEN` | – | Token für den GitHub-Import, auch aus privaten Repos (fine-grained: *Contents: read*) |
| `GITHUB_POLL_MINUTES` | `10` | Abfrageintervall für Auto-Import-Verknüpfungen; `0` = aus |
| `GITHUB_WEBHOOK_SECRET` | – | Aktiviert `POST /hooks/github` mit HMAC-Prüfung |
| `MAX_UPLOAD_MB` | `8192` | Maximale Größe eines Uploads oder URL-/GitHub-Downloads |
| `STORAGE` | `local` | `local` oder `s3` |
| `S3_ENDPOINT`, `S3_BUCKET`, `S3_REGION`, `S3_ACCESS_KEY_ID`, `S3_SECRET_ACCESS_KEY` | Region `auto` | Zugang zum S3-Speicher (bei R2: `https://<account>.r2.cloudflarestorage.com`) |
| `CDN_ENDPOINT`, `CDN_BUCKET`, `CDN_REGION`, `CDN_ACCESS_KEY_ID`, `CDN_SECRET_ACCESS_KEY` | aus, Region `auto` | Zusätzlicher Download-Speicher (S3/R2), siehe [Speicher](#speicher) |
| `CORS_ORIGINS` | alle (`*`) | Kommagetrennte Liste erlaubter Browser-Origins für die öffentlichen Endpunkte |
| `TRUST_PROXY` | `false` | Client-IP aus `CF-Connecting-IP`/`X-Real-IP`/`X-Forwarded-For` übernehmen |
| `RUST_LOG` | `info` | Log-Level, z. B. `info,vibe_source_host=debug` |
| `ADMIN_UI_DIR` | – | Admin-UI aus einem Verzeichnis statt eingebettet |
| `GC_INTERVAL_MINUTES`, `GC_GRACE_HOURS` | `360`, `24` | Automatische Speicherbereinigung; nicht referenzierte Dateien werden erst nach der Schonfrist gelöscht |
| `ZIP_MAX_EXTRACT_MB`, `ZIP_MAX_ENTRIES` | `65536`, `100000` | Schutz gegen ZIP-Bomben beim Entpacken |
| `ALLOW_INSECURE_URLS` | `false` | URL-Import auch über `http://` erlauben (nur für Tests) |

Leere Werte gelten als nicht gesetzt. Die Werte gehören in die `.env` bzw. in die Umgebung, nie ins
Repository.

## Reverse-Proxy und TLS

Der Server spricht nur HTTP. Davor gehört ein Reverse-Proxy mit TLS, und `PUBLIC_URL` muss die
`https://`-Adresse sein. Die Source muss an der **Wurzel einer (Sub-)Domain** laufen, z. B.
`https://games.example.org/`. Ein Unterpfad wie `https://example.org/spiele/` wird nicht unterstützt.

Setze `TRUST_PROXY=true` nur, wenn der Server ausschließlich über den Proxy erreichbar ist. Im
Compose-Beispiel bindet der Port deshalb nur an `127.0.0.1`. Sonst könnte jeder seine IP fälschen und
damit die Login-Sperre umgehen (10 Fehlversuche in 15 Minuten je IP bzw. Benutzername).

**Caddy** (automatisches TLS):

```caddyfile
games.example.org {
    reverse_proxy 127.0.0.1:8080
}
```

**nginx**:

```nginx
server {
    listen 443 ssl http2;
    server_name games.example.org;
    # ssl_certificate …

    # Uploads kommen in Stücken von höchstens 32 MB, Medien bis 20 MB
    client_max_body_size 64m;
    proxy_request_buffering off;
    # Große Downloads direkt durchreichen
    proxy_buffering off;
    proxy_read_timeout 300s;
    proxy_send_timeout 300s;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}
```

Leite `Range`, `If-Range` und `If-None-Match` unverändert weiter (nginx tut das standardmäßig).
Der Launcher setzt abgebrochene Downloads damit fort.

### Cloudflare

- **Upload-Grenze 100 MB:** Cloudflare lehnt Request-Bodies über 100 MB ab (Free/Pro). Die
  Admin-Oberfläche lädt deshalb in Stücken von höchstens 32 MB hoch, so dass auch Builds mit mehreren
  GB durchgehen. Eigene Skripte müssen ebenfalls die gestückelte Upload-API nutzen
  (siehe [ADMIN-API.md](ADMIN-API.md#uploads-gestückelt)). GitHub- und URL-Importe lädt der Server selbst
  herunter, sie laufen also gar nicht über Cloudflare.
- **Caching:** `/files/<sha256>` ist unveränderlich (`Cache-Control: immutable`) und darf gecacht
  werden. Cloudflare cacht Dateien aber nur bis zu einer Größe (Free: 512 MB). Größere Dateien kommen
  immer vom Server. Wer viel Traffic mit großen Builds hat, nimmt besser R2 als Speicher.
- `TRUST_PROXY=true` setzen, dann wird `CF-Connecting-IP` ausgewertet.
- Den Pfad `/admin/*` nicht cachen. Die Admin-API sendet `Cache-Control: no-store`, die Oberfläche `no-cache` (nur die gehashten Assets sind `immutable`).

## GitHub-Import

1. Lege ein Token an. Für private Repos brauchst du ein fine-grained Token mit Lesezugriff auf
   *Contents* der betreffenden Repos. Trage es als `GITHUB_TOKEN` ein.
2. Wähle in der Oberfläche unter **Spiel → GitHub** einen Release und ein Asset aus. Der Server lädt
   das Asset selbst herunter, prüft den von GitHub gemeldeten SHA-256-Digest und importiert es als
   Build. Das Token wird nur an `api.github.com` gesendet, nie an die Download-Weiterleitung.
3. Für **Auto-Import** legst du eine Verknüpfung an (Repo, Asset-Muster wie `*-windows.zip`,
   Plattform). Der Server fragt alle `GITHUB_POLL_MINUTES` Minuten nach (mit ETag, also sparsam) und
   importiert neue Releases. Ein Tag wird nie doppelt importiert.
4. **Einzeldateien statt ZIP (empfohlen für große Spiele):** Lädt das Spiel-Team jede Spieldatei als
   eigenes Release-Asset hoch und legt eine `manifest.json` dazu (Format: [Release-Manifest](PROTOCOL.md#9-release-manifest-für-github-releases-optional)),
   bietet die Oberfläche beim Release „Einzeldateien laut manifest.json (empfohlen)“ an – mit Dateizahl,
   Größe und der Menge, die tatsächlich neu geladen werden muss. Der Server lädt nur Dateien, deren
   SHA-256 er noch nicht kennt; bei einem Update, das nur eine `.pck` ändert, wird also nur diese geladen.
   Dateien in Unterordnern (z. B. `patches/hotfix1.pck`) werden als `patches.hotfix1.pck`,
   `patches_hotfix1.pck` oder `hotfix1.pck` gesucht, weil GitHub kein `/` in Asset-Namen erlaubt. Für den
   Auto-Import wählst du bei der Verknüpfung die Importart „Einzeldateien laut manifest.json“ (Muster
   `manifest.json`).
5. Optional für sofortigen Import gibt es einen Webhook: Im Repo unter *Settings → Webhooks* trägst
   du die URL `https://games.example.org/hooks/github` ein, Content type `application/json`, Secret
   = `GITHUB_WEBHOOK_SECRET`, Ereignis *Releases*. Ausgewertet wird nur `published`.

## Zugriffsschutz

Unter **Source-Einstellungen** legst du fest, ob Spieldateien (oder auch Manifeste und Medien) eine Anmeldung
verlangen. `source.json` bleibt immer öffentlich. Zugangsschlüssel (`vgk_…`) vergibst du unter
**Zugangsschlüssel**. Sie werden nur einmal angezeigt und nur als Hash gespeichert. Gesperrte oder
abgelaufene Schlüssel wirken sofort.

## Speicher

- **Lokal:** Dateien liegen inhaltsadressiert unter `DATA_DIR/blobs/<xx>/<sha256>`. Gleiche Dateien
  werden nur einmal gespeichert, auch über Spiele und Versionen hinweg.
- **S3/R2:** `STORAGE=s3` plus `S3_*`. Gleiche Schlüsselstruktur im Bucket. Temporäre Upload-Dateien
  liegen trotzdem lokal unter `DATA_DIR/tmp/`. Plane dort Platz für die größten Uploads ein.
- Die Speicherbereinigung (GC) entfernt Dateien, die kein Build und kein Medium mehr nutzt, aber erst
  nach `GC_GRACE_HOURS`. Unter **Speicher** kannst du sie auch manuell starten.
- **Alte Versionen** löscht die Bereinigung nur, wenn du das unter **Speicher** einschaltest. Dann bleiben je
  Spiel, Kanal und Plattform die neuesten Versionen (Standard: 3).

### Schnelle Downloads über R2/S3

Bei wenig Upload-Bandbreite kann ein zusätzlicher Bucket die Downloads übernehmen. Der Server bleibt der
Hauptspeicher und lädt die Dateien nur einmal dorthin hoch.

1. Einen eigenen, **privaten** Bucket anlegen (bei Cloudflare R2 ist der ausgehende Verkehr kostenlos) und einen
   Schlüssel mit Lese- und Schreibrecht nur für diesen Bucket erstellen.
2. `CDN_ENDPOINT` (bei R2 `https://<account>.r2.cloudflarestorage.com`), `CDN_BUCKET`, `CDN_ACCESS_KEY_ID` und
   `CDN_SECRET_ACCESS_KEY` setzen und den Server neu starten. Nicht mehrere Sources auf denselben Bucket richten.
3. Unter **Speicher → Schnelle Downloads** die gewünschten Spiele einschalten.

Im Bucket liegt je Spiel und Plattform nur die neueste veröffentlichte Version, auch wenn sie eine Beta ist.
Überholte Dateien werden nach etwa einer Stunde gelöscht. Ältere Versionen liefert weiterhin der Server aus.
Die Anmeldung für Downloads gilt unverändert: `/files/<sha256>` prüft den Zugriff und leitet dann auf einen zehn
Minuten gültigen Link um. Ist der Bucket nicht erreichbar, kommen alle Downloads wieder vom Server.

## Backups

Alles Wichtige liegt in `DATA_DIR`:

| Pfad | Inhalt | Sichern? |
|---|---|---|
| `source.db`, `source.db-wal`, `source.db-shm` | SQLite-Datenbank (WAL-Modus): Spiele, Versionen, Admins, Schlüssel, Audit-Log | **ja** |
| `blobs/` | Spieldateien und Medien (nur bei `STORAGE=local`) | **ja** |
| `tmp/` | Laufende Uploads und Importe | nein |

**Einfachste konsistente Sicherung:** Container kurz stoppen, Volume kopieren und wieder starten:

```sh
docker compose stop vibe-source
docker run --rm -v vibe-source_vibe-data:/data -v "$PWD":/backup debian:bookworm-slim \
  tar czf /backup/vibe-backup-$(date +%F).tar.gz -C /data source.db source.db-wal source.db-shm blobs
docker compose start vibe-source
```

Der Volume-Name hängt vom Compose-Projekt ab, siehe `docker volume ls`.

**Im laufenden Betrieb:** Sichere zuerst die Datenbank mit der SQLite-Online-Sicherung, z. B. mit
`sqlite3` auf dem Host:

```sh
sqlite3 /pfad/zum/volume/source.db ".backup '/backup/source.db'"
```

Kopiere danach `blobs/`, z. B. mit `rsync -a`. Ein einfaches `cp` der Datei `source.db` ohne die
WAL-Datei ist **nicht** konsistent. Blobs sind unveränderlich und werden erst nach der GC-Schonfrist
gelöscht. Eine Sicherung in der Reihenfolge Datenbank → Blobs ist deshalb konsistent, und `rsync`
überträgt nur neue Dateien.

Bei **S3/R2** sicherst du die Datenbank wie oben und den Bucket separat, z. B. per Versionierung oder
`rclone sync`.

**Wiederherstellen:** Server stoppen, `source.db` (ohne alte `-wal`/`-shm`) und `blobs/` zurück nach
`DATA_DIR` kopieren und mit `chown -R 10001:10001` dem Container-Benutzer geben. Dann starten.

## Updates

```sh
git pull
docker compose up -d --build
```

Datenbank-Migrationen laufen beim Start automatisch. Mache vor größeren Updates ein Backup.
Unterbrochene Importe werden nach einem Neustart als fehlgeschlagen markiert und können neu gestartet
werden.

## Fehlersuche

- `docker compose logs -f vibe-source`. Mehr Details bekommst du mit `RUST_LOG=info,vibe_source_host=debug`.
- `GET /health` liefert `{"status":"ok","version":"…"}`.
- Ist das Admin-Login gesperrt (`429`), warte 15 Minuten oder starte den Server neu.
- Du hast das Admin-Passwort vergessen und es gibt keinen weiteren Admin? Ein anderer Admin kann es in
  der Oberfläche zurücksetzen. Sonst Server stoppen und den Admin per
  `sqlite3 source.db "DELETE FROM admins WHERE username='admin'"` entfernen. Dann
  `ADMIN_USERNAME`/`ADMIN_PASSWORD` setzen und neu starten.

-- Vibe Source Host – Grundschema (SQLite)
-- Zeitstempel: RFC 3339 UTC als TEXT (lexikografisch sortierbar).

CREATE TABLE settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

-- Inhaltsadressierte Blobs im Objektspeicher (Registry für Statistik und GC).
CREATE TABLE blobs (
    sha256     TEXT PRIMARY KEY NOT NULL,
    size       INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    touched_at TEXT NOT NULL
);

CREATE TABLE media (
    id           TEXT PRIMARY KEY NOT NULL,
    sha256       TEXT NOT NULL,
    ext          TEXT NOT NULL,
    mime         TEXT NOT NULL,
    size         INTEGER NOT NULL,
    width        INTEGER NOT NULL,
    height       INTEGER NOT NULL,
    thumb_sha256 TEXT,
    thumb_ext    TEXT,
    created_at   TEXT NOT NULL
);
CREATE INDEX media_sha ON media(sha256);
CREATE INDEX media_thumb_sha ON media(thumb_sha256);

CREATE TABLE games (
    id              TEXT PRIMARY KEY NOT NULL,
    title           TEXT NOT NULL,
    summary         TEXT,
    description     TEXT,
    developer       TEXT,
    website         TEXT,
    tags            TEXT NOT NULL DEFAULT '[]',
    links           TEXT NOT NULL DEFAULT '[]',
    icon_media      TEXT REFERENCES media(id) ON DELETE SET NULL,
    banner_media    TEXT REFERENCES media(id) ON DELETE SET NULL,
    cover_media     TEXT REFERENCES media(id) ON DELETE SET NULL,
    logo_media      TEXT REFERENCES media(id) ON DELETE SET NULL,
    visibility      TEXT NOT NULL DEFAULT 'draft',
    sort_order      INTEGER NOT NULL DEFAULT 0,
    latest_override TEXT,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);

CREATE TABLE gallery (
    id         TEXT PRIMARY KEY NOT NULL,
    game_id    TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    media_id   TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
    caption    TEXT,
    position   INTEGER NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX gallery_game ON gallery(game_id, position);

CREATE TABLE versions (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    version     TEXT NOT NULL,
    title       TEXT,
    channel     TEXT NOT NULL DEFAULT 'stable',
    changelog   TEXT,
    released_at TEXT,
    published   INTEGER NOT NULL DEFAULT 0,
    origin      TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    UNIQUE (game_id, version)
);

CREATE TABLE builds (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    version_id         INTEGER NOT NULL REFERENCES versions(id) ON DELETE CASCADE,
    platform           TEXT NOT NULL,
    size               INTEGER NOT NULL,
    launch_executable  TEXT NOT NULL,
    launch_args        TEXT NOT NULL DEFAULT '[]',
    launch_working_dir TEXT,
    launch_env         TEXT NOT NULL DEFAULT '{}',
    origin             TEXT,
    created_at         TEXT NOT NULL,
    UNIQUE (version_id, platform)
);

CREATE TABLE build_files (
    build_id   INTEGER NOT NULL REFERENCES builds(id) ON DELETE CASCADE,
    path       TEXT NOT NULL,
    size       INTEGER NOT NULL,
    sha256     TEXT NOT NULL,
    executable INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (build_id, path)
);
CREATE INDEX build_files_sha ON build_files(sha256);

CREATE TABLE access_keys (
    id           TEXT PRIMARY KEY NOT NULL,
    name         TEXT NOT NULL,
    prefix       TEXT NOT NULL,
    key_hash     TEXT NOT NULL UNIQUE,
    created_at   TEXT NOT NULL,
    last_used_at TEXT,
    expires_at   TEXT,
    revoked_at   TEXT
);

CREATE TABLE admins (
    id                 TEXT PRIMARY KEY NOT NULL,
    username           TEXT NOT NULL UNIQUE COLLATE NOCASE,
    password_hash      TEXT NOT NULL,
    totp_secret        TEXT,
    totp_pending       TEXT,
    totp_last_step     INTEGER,
    created_at         TEXT NOT NULL,
    last_login_at      TEXT
);

CREATE TABLE admin_sessions (
    id           TEXT PRIMARY KEY NOT NULL,
    token_hash   TEXT NOT NULL UNIQUE,
    admin_id     TEXT NOT NULL REFERENCES admins(id) ON DELETE CASCADE,
    created_at   TEXT NOT NULL,
    last_used_at TEXT NOT NULL,
    expires_at   TEXT NOT NULL,
    ip           TEXT,
    user_agent   TEXT
);
CREATE INDEX admin_sessions_admin ON admin_sessions(admin_id);

CREATE TABLE uploads (
    id         TEXT PRIMARY KEY NOT NULL,
    kind       TEXT NOT NULL,
    filename   TEXT NOT NULL,
    size       INTEGER NOT NULL,
    received   INTEGER NOT NULL DEFAULT 0,
    status     TEXT NOT NULL DEFAULT 'uploading',
    sha256     TEXT,
    media_id   TEXT,
    created_by TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE jobs (
    id          TEXT PRIMARY KEY NOT NULL,
    kind        TEXT NOT NULL,
    status      TEXT NOT NULL DEFAULT 'queued',
    phase       TEXT,
    message     TEXT,
    progress    REAL,
    bytes_done  INTEGER NOT NULL DEFAULT 0,
    bytes_total INTEGER,
    error_code  TEXT,
    error       TEXT,
    params      TEXT NOT NULL DEFAULT '{}',
    result      TEXT,
    game_id     TEXT,
    version     TEXT,
    platform    TEXT,
    created_by  TEXT,
    created_at  TEXT NOT NULL,
    started_at  TEXT,
    finished_at TEXT
);
CREATE INDEX jobs_created ON jobs(created_at);

CREATE TABLE github_links (
    id                  TEXT PRIMARY KEY NOT NULL,
    game_id             TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    repo                TEXT NOT NULL,
    asset_pattern       TEXT NOT NULL,
    platform            TEXT NOT NULL,
    channel             TEXT NOT NULL DEFAULT 'stable',
    auto_import         INTEGER NOT NULL DEFAULT 1,
    prereleases_as_beta INTEGER NOT NULL DEFAULT 0,
    publish             INTEGER NOT NULL DEFAULT 1,
    etag                TEXT,
    last_poll_at        TEXT,
    last_poll_status    TEXT,
    last_error          TEXT,
    last_imported_tag   TEXT,
    created_at          TEXT NOT NULL
);

-- Bereits importierte Releases (verhindert Doppel-Importe).
CREATE TABLE github_imports (
    game_id     TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    repo        TEXT NOT NULL,
    tag         TEXT NOT NULL,
    platform    TEXT NOT NULL,
    asset_id    INTEGER,
    version     TEXT NOT NULL,
    imported_at TEXT NOT NULL,
    PRIMARY KEY (game_id, repo, tag, platform)
);

CREATE TABLE audit_log (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    at             TEXT NOT NULL,
    admin_id       TEXT,
    admin_username TEXT,
    action         TEXT NOT NULL,
    target         TEXT,
    details        TEXT,
    ip             TEXT
);

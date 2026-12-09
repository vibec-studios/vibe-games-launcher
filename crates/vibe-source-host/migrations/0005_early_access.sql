-- Early-Access-Programme: Einladungslinks, Anfragen und freigeschaltete Mitglieder.
-- Spiele mit `visibility = 'early_access'` sehen nur freigeschaltete Mitglieder eines Programms,
-- das das Spiel enthält (persönliches `source.json`, Manifest und Dateien).

CREATE TABLE ea_programs (
    id          TEXT PRIMARY KEY NOT NULL,
    name        TEXT NOT NULL,
    description TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE ea_program_games (
    program_id TEXT NOT NULL REFERENCES ea_programs(id) ON DELETE CASCADE,
    game_id    TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    PRIMARY KEY (program_id, game_id)
);
CREATE INDEX ea_program_games_game ON ea_program_games(game_id);

CREATE TABLE ea_invites (
    id         TEXT PRIMARY KEY NOT NULL,
    program_id TEXT NOT NULL REFERENCES ea_programs(id) ON DELETE CASCADE,
    code       TEXT NOT NULL UNIQUE,
    label      TEXT,
    max_uses   INTEGER,
    uses       INTEGER NOT NULL DEFAULT 0,
    expires_at TEXT,
    revoked_at TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX ea_invites_program ON ea_invites(program_id);

-- principal_id = ID der angemeldeten Partei (Konto-ID bzw. Zugangsschlüssel-ID).
-- status: pending | approved | rejected
CREATE TABLE ea_members (
    program_id     TEXT NOT NULL REFERENCES ea_programs(id) ON DELETE CASCADE,
    principal_id   TEXT NOT NULL,
    principal_name TEXT,
    status         TEXT NOT NULL DEFAULT 'pending',
    message        TEXT,
    invite_id      TEXT REFERENCES ea_invites(id) ON DELETE SET NULL,
    requested_at   TEXT NOT NULL,
    decided_at     TEXT,
    decided_by     TEXT,
    PRIMARY KEY (program_id, principal_id)
);
CREATE INDEX ea_members_principal ON ea_members(principal_id, status);

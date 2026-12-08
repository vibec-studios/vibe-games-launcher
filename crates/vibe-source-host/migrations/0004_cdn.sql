-- Download-Speicher (R2/S3): je Spiel einschaltbar, hält die Dateien der jeweils neuesten Version.
ALTER TABLE games ADD COLUMN cdn INTEGER NOT NULL DEFAULT 0;

CREATE TABLE cdn_files (
  sha256 TEXT PRIMARY KEY,
  size INTEGER NOT NULL,
  uploaded_at TEXT NOT NULL,
  -- seitdem nicht mehr Teil einer neuesten Version; wird nach kurzer Frist gelöscht
  unused_since TEXT
);

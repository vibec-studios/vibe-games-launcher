-- Import-Art einer GitHub-Verknüpfung: 'asset' (ein Asset als ZIP/Datei, bisheriges Verhalten)
-- oder 'manifest' (Einzeldateien laut manifest.json des Releases).
ALTER TABLE github_links ADD COLUMN mode TEXT NOT NULL DEFAULT 'asset';

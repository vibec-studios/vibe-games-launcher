-- Zeitpunkt, zu dem die automatische Bereinigung Builds dieser Version entfernt hat (Eintrag und Update-Log bleiben).
ALTER TABLE versions ADD COLUMN pruned_at TEXT;

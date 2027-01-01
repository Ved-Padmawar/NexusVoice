-- Learned words the user deleted or changed back, by match key, so the same
-- edit does not teach them again. Entries gain `learned` in `LATE_COLUMNS`.
CREATE TABLE IF NOT EXISTS dictionary_forgotten (
  key TEXT PRIMARY KEY
) WITHOUT ROWID;

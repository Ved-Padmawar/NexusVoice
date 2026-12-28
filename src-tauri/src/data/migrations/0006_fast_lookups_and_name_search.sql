-- Read at every start and as audio is saved; without these each read the whole table.
CREATE INDEX IF NOT EXISTS idx_transcripts_audio ON transcripts (id) WHERE has_audio = 1;
CREATE INDEX IF NOT EXISTS idx_transcripts_pending ON transcripts (id) WHERE pending = 1;

-- Search covers the app and file name too. `prefix` keeps the first letters typed fast.
DROP TRIGGER IF EXISTS transcripts_ai;
DROP TRIGGER IF EXISTS transcripts_ad;
DROP TRIGGER IF EXISTS transcripts_au;
DROP TABLE IF EXISTS transcripts_fts;

CREATE VIRTUAL TABLE transcripts_fts
USING fts5(content, target_app, source_name, content='transcripts', content_rowid='id',
           prefix='3 4', tokenize="porter unicode61 tokenchars ''''");

CREATE TRIGGER transcripts_ai AFTER INSERT ON transcripts BEGIN
  INSERT INTO transcripts_fts(rowid, content, target_app, source_name)
  VALUES (new.id, new.content, new.target_app, new.source_name);
END;

CREATE TRIGGER transcripts_ad AFTER DELETE ON transcripts BEGIN
  INSERT INTO transcripts_fts(transcripts_fts, rowid, content, target_app, source_name)
  VALUES ('delete', old.id, old.content, old.target_app, old.source_name);
END;

-- Only the text ever changes; an entry keeps its app and file name.
CREATE TRIGGER transcripts_au AFTER UPDATE OF content ON transcripts
WHEN old.content IS NOT new.content BEGIN
  INSERT INTO transcripts_fts(transcripts_fts, rowid, content, target_app, source_name)
  VALUES ('delete', old.id, old.content, old.target_app, old.source_name);
  INSERT INTO transcripts_fts(rowid, content, target_app, source_name)
  VALUES (new.id, new.content, new.target_app, new.source_name);
END;

INSERT INTO transcripts_fts(transcripts_fts) VALUES ('rebuild');

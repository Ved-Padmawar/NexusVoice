-- Replayable like the others: every statement is a no-op on a current schema.
CREATE TABLE IF NOT EXISTS meetings (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  title TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (CURRENT_TIMESTAMP),
  duration_ms INTEGER NOT NULL DEFAULT 0,
  source TEXT NOT NULL CHECK (source IN ('live', 'file')),
  status TEXT NOT NULL CHECK (status IN ('recording', 'queued', 'processing', 'done', 'failed')),
  -- Null once the audio is deleted, or never kept.
  audio_file TEXT,
  summary TEXT,
  error TEXT
);

CREATE INDEX IF NOT EXISTS idx_meetings_created ON meetings (created_at, id);

-- A meeting's lines in order of time; `speaker` is 1-based.
CREATE TABLE IF NOT EXISTS meeting_segments (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  meeting_id INTEGER NOT NULL REFERENCES meetings (id) ON DELETE CASCADE,
  speaker INTEGER NOT NULL,
  start_ms INTEGER NOT NULL,
  end_ms INTEGER NOT NULL,
  text TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_meeting_segments_meeting ON meeting_segments (meeting_id, start_ms);

CREATE TABLE IF NOT EXISTS meeting_speakers (
  meeting_id INTEGER NOT NULL REFERENCES meetings (id) ON DELETE CASCADE,
  speaker INTEGER NOT NULL,
  name TEXT NOT NULL,
  PRIMARY KEY (meeting_id, speaker)
);

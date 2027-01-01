PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY NOT NULL,
    key TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    next_seq INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sprints (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    goal TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL CHECK (status IN ('planned', 'active', 'completed')),
    start_date TEXT,
    end_date TEXT,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sprints_project_status ON sprints(project_id, status);

CREATE TABLE IF NOT EXISTS issues (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    key TEXT NOT NULL UNIQUE,
    sprint_id TEXT REFERENCES sprints(id) ON DELETE SET NULL,
    status TEXT NOT NULL CHECK (status IN ('triage', 'todo', 'in_progress', 'in_review', 'done', 'declined')),
    priority TEXT NOT NULL DEFAULT 'medium' CHECK (priority IN ('low', 'medium', 'high', 'urgent')),
    rank BLOB NOT NULL,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    leased_by TEXT,
    lease_expires_at INTEGER,
    carried_count INTEGER NOT NULL DEFAULT 0,
    added_mid_sprint INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_issues_board ON issues(project_id, status, rank, id);
CREATE INDEX IF NOT EXISTS idx_issues_sprint ON issues(sprint_id);

CREATE TABLE IF NOT EXISTS dod_items (
    id TEXT PRIMARY KEY NOT NULL,
    issue_id TEXT NOT NULL REFERENCES issues(id) ON DELETE CASCADE,
    label TEXT NOT NULL,
    checked INTEGER NOT NULL DEFAULT 0,
    proof TEXT,
    position INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_dod_issue ON dod_items(issue_id, position);

CREATE TABLE IF NOT EXISTS issue_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    issue_id TEXT NOT NULL REFERENCES issues(id) ON DELETE CASCADE,
    actor TEXT NOT NULL,
    event_type TEXT NOT NULL,
    from_value TEXT,
    to_value TEXT,
    occurred_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_issue_events_issue ON issue_events(issue_id, occurred_at);
CREATE INDEX IF NOT EXISTS idx_issue_events_project_type ON issue_events(project_id, event_type, occurred_at);

-- Enforce append-only issue_events at the DB layer
CREATE TRIGGER IF NOT EXISTS trg_issue_events_no_update
BEFORE UPDATE ON issue_events
BEGIN
    SELECT RAISE(ABORT, 'issue_events is append-only');
END;

CREATE TRIGGER IF NOT EXISTS trg_issue_events_no_delete
BEFORE DELETE ON issue_events
BEGIN
    SELECT RAISE(ABORT, 'issue_events is append-only');
END;

-- External-content FTS5 search index scoped strictly to title and description
CREATE VIRTUAL TABLE IF NOT EXISTS issues_fts USING fts5(
    title,
    description,
    content='issues',
    content_rowid='rowid'
);

CREATE TRIGGER IF NOT EXISTS trg_issues_ai AFTER INSERT ON issues BEGIN
    INSERT INTO issues_fts(rowid, title, description) VALUES (new.rowid, new.title, new.description);
END;

CREATE TRIGGER IF NOT EXISTS trg_issues_ad AFTER DELETE ON issues BEGIN
    INSERT INTO issues_fts(issues_fts, rowid, title, description) VALUES ('delete', old.rowid, old.title, old.description);
END;

-- Rank/status drag-and-drop never churns the search index
CREATE TRIGGER IF NOT EXISTS trg_issues_au AFTER UPDATE OF title, description ON issues BEGIN
    INSERT INTO issues_fts(issues_fts, rowid, title, description) VALUES ('delete', old.rowid, old.title, old.description);
    INSERT INTO issues_fts(rowid, title, description) VALUES (new.rowid, new.title, new.description);
END;

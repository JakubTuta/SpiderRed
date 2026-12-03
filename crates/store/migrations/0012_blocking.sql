-- Schema v12: rules that block, the list of changes, and the state of blocking (ADR-030).
-- Migrations are append-only. Never edit this file once it is on main; add 0013_*.sql instead.

-- One row per rule. A rule is about a program (kind 'program') or about website names (kind
-- 'websites', the names are in rule_names). Times are in Unix milliseconds.
CREATE TABLE rules (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,  -- ids are never used twice: an undo names one
    kind         TEXT    NOT NULL CHECK (kind IN ('program', 'websites')),
    program      TEXT,                                            -- lower case, kind 'program' only
    device_id    INTEGER REFERENCES devices (id) ON DELETE CASCADE, -- NULL is the whole home
    action       TEXT    NOT NULL CHECK (action IN ('block', 'allow')),
    mode         TEXT    NOT NULL CHECK (mode IN ('enforce', 'watch_only')),
    timing       TEXT    NOT NULL CHECK (timing IN ('always', 'until', 'weekly')),
    until_ms     INTEGER,
    days         INTEGER CHECK (days IS NULL OR (days BETWEEN 1 AND 127)),
    start_minute INTEGER CHECK (start_minute IS NULL OR (start_minute BETWEEN 0 AND 1439)),
    end_minute   INTEGER CHECK (end_minute IS NULL OR (end_minute BETWEEN 1 AND 1440)),
    enabled      INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_ms   INTEGER NOT NULL,
    CHECK (
        (kind = 'program' AND program IS NOT NULL AND device_id IS NULL AND action = 'block')
        OR (kind = 'websites' AND program IS NULL)
    ),
    CHECK (
        (timing = 'always' AND until_ms IS NULL AND days IS NULL
            AND start_minute IS NULL AND end_minute IS NULL)
        OR (timing = 'until' AND until_ms IS NOT NULL AND days IS NULL
            AND start_minute IS NULL AND end_minute IS NULL)
        OR (timing = 'weekly' AND until_ms IS NULL AND days IS NOT NULL
            AND start_minute IS NOT NULL AND end_minute IS NOT NULL)
    )
) STRICT;

-- A program has at most one rule.
CREATE UNIQUE INDEX rules_one_per_program ON rules (program) WHERE kind = 'program';
CREATE INDEX rules_by_device ON rules (device_id);

-- The website names of a rule, in the order they were given.
CREATE TABLE rule_names (
    rule_id  INTEGER NOT NULL REFERENCES rules (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    name     TEXT    NOT NULL,
    PRIMARY KEY (rule_id, position)
) STRICT, WITHOUT ROWID;

-- Which program files were seen under which program name. Needed to block by name: Windows
-- blocks files. Paths stay on this PC (ADR-030). name is lower case.
CREATE TABLE program_paths (
    name    TEXT    NOT NULL,
    path    TEXT    NOT NULL,
    seen_ms INTEGER NOT NULL,
    PRIMARY KEY (name, path)
) STRICT, WITHOUT ROWID;

-- The last changes to rules and to blocking, in plain words. undo holds what undoing the change
-- does, as JSON, or is NULL when the change cannot be undone (or already was).
CREATE TABLE changes (
    id    INTEGER PRIMARY KEY,
    at_ms INTEGER NOT NULL,
    text  TEXT    NOT NULL,
    undo  TEXT
) STRICT;

-- The state of blocking. One row. paused_until_ms NULL while paused means until it is switched
-- on. running is 1 from the start of the service until it stops cleanly (the crash-loop guard).
CREATE TABLE blocking_state (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    paused          INTEGER NOT NULL DEFAULT 0 CHECK (paused IN (0, 1)),
    paused_until_ms INTEGER,
    pause_reason    TEXT CHECK (pause_reason IS NULL OR pause_reason IN ('user', 'crashes')),
    running         INTEGER NOT NULL DEFAULT 0 CHECK (running IN (0, 1))
) STRICT;
INSERT INTO blocking_state (id) VALUES (1);

-- When the service started after it had stopped without warning.
CREATE TABLE unclean_starts (
    at_ms INTEGER PRIMARY KEY
) STRICT;

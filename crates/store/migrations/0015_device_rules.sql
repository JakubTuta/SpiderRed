-- Schema v15: a rule that blocks the whole internet of one device (ADR-034).
-- Migrations are append-only. Never edit this file once it is on main; add 0016_*.sql instead.

-- The CHECK of `rules` has to allow the kind 'device', and SQLite cannot change a CHECK, so the
-- table is made again. `rule_names` points at it with ON DELETE CASCADE: dropping the old table
-- would delete every name, so the names are kept aside and put back.
CREATE TABLE rule_names_keep (
    rule_id  INTEGER NOT NULL,
    position INTEGER NOT NULL,
    name     TEXT    NOT NULL
) STRICT;
INSERT INTO rule_names_keep (rule_id, position, name)
    SELECT rule_id, position, name FROM rule_names;

CREATE TABLE rules_new (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    kind         TEXT    NOT NULL CHECK (kind IN ('program', 'websites', 'device')),
    program      TEXT,
    device_id    INTEGER REFERENCES devices (id) ON DELETE CASCADE,
    action       TEXT    NOT NULL CHECK (action IN ('block', 'allow')),
    mode         TEXT    NOT NULL CHECK (mode IN ('enforce', 'watch_only')),
    timing       TEXT    NOT NULL CHECK (timing IN ('always', 'until', 'weekly')),
    until_ms     INTEGER,
    days         INTEGER CHECK (days IS NULL OR (days BETWEEN 1 AND 127)),
    start_minute INTEGER CHECK (start_minute IS NULL OR (start_minute BETWEEN 0 AND 1439)),
    end_minute   INTEGER CHECK (end_minute IS NULL OR (end_minute BETWEEN 1 AND 1440)),
    enabled      INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_ms   INTEGER NOT NULL,
    blocked_lookups      INTEGER NOT NULL DEFAULT 0 CHECK (blocked_lookups >= 0),
    would_block_lookups  INTEGER NOT NULL DEFAULT 0 CHECK (would_block_lookups >= 0),
    CHECK (
        (kind = 'program' AND program IS NOT NULL AND device_id IS NULL AND action = 'block')
        OR (kind = 'websites' AND program IS NULL)
        OR (kind = 'device' AND program IS NULL AND device_id IS NOT NULL AND action = 'block')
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

INSERT INTO rules_new (id, kind, program, device_id, action, mode, timing, until_ms, days,
                       start_minute, end_minute, enabled, created_ms, blocked_lookups,
                       would_block_lookups)
    SELECT id, kind, program, device_id, action, mode, timing, until_ms, days,
           start_minute, end_minute, enabled, created_ms, blocked_lookups, would_block_lookups
    FROM rules;

-- Ids are never used twice: an undo names one. Carry the counter over to the new table.
DELETE FROM sqlite_sequence WHERE name = 'rules_new';
INSERT INTO sqlite_sequence (name, seq)
    SELECT 'rules_new', seq FROM sqlite_sequence WHERE name = 'rules';

DROP TABLE rules;
ALTER TABLE rules_new RENAME TO rules;

CREATE UNIQUE INDEX rules_one_per_program ON rules (program) WHERE kind = 'program';
CREATE UNIQUE INDEX rules_one_per_device ON rules (device_id) WHERE kind = 'device';
CREATE INDEX rules_by_device ON rules (device_id);

INSERT INTO rule_names (rule_id, position, name)
    SELECT rule_id, position, name FROM rule_names_keep;
DROP TABLE rule_names_keep;

-- Schema v14: the block lists a person switched on (ADR-033).
-- Migrations are append-only. Never edit this file once it is on main; add 0015_*.sql instead.

-- One row for each list of the catalog that was ever looked at. The names themselves are in
-- files, `blocklists/<id>.txt` next to this database, so the size limit of the history stays
-- honest. Times are in Unix milliseconds.
CREATE TABLE block_lists (
    id                  TEXT    PRIMARY KEY,
    enabled             INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    watch_only          INTEGER NOT NULL DEFAULT 0 CHECK (watch_only IN (0, 1)),
    updated_ms          INTEGER,                         -- when the copy arrived; NULL: none yet
    name_count          INTEGER NOT NULL DEFAULT 0 CHECK (name_count >= 0),
    exception_count     INTEGER NOT NULL DEFAULT 0 CHECK (exception_count >= 0),
    skipped_lines       INTEGER NOT NULL DEFAULT 0 CHECK (skipped_lines >= 0),
    blocked_lookups     INTEGER NOT NULL DEFAULT 0 CHECK (blocked_lookups >= 0),
    would_block_lookups INTEGER NOT NULL DEFAULT 0 CHECK (would_block_lookups >= 0)
) STRICT;

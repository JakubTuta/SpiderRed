-- Schema v8: the weekly summary notification (ADR-026).
-- Migrations are append-only. Never edit this file once it is on main; add 0009_*.sql instead.

ALTER TABLE settings ADD COLUMN weekly_digest INTEGER NOT NULL DEFAULT 0
    CHECK (weekly_digest IN (0, 1));  -- the weekly summary notification, off by default

-- Start of the week (Monday midnight, Unix milliseconds) the summary was last sent or skipped
-- for. NULL: never. Not a setting the user sees, so it is not on the wire.
ALTER TABLE settings ADD COLUMN digest_week_ms INTEGER;

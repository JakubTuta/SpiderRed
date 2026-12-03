-- Schema v11: the "check for new versions" switch (ADR-028).
-- Migrations are append-only. Never edit this file once it is on main; add 0012_*.sql instead.

ALTER TABLE settings ADD COLUMN check_updates INTEGER NOT NULL DEFAULT 1
    CHECK (check_updates IN (0, 1));  -- the desktop app looks for a new version once a day, on by default

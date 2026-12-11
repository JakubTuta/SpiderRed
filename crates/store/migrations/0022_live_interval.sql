-- Schema v22: how often the speed of this PC is read for the live chart (ADR-040).
-- Migrations are append-only. Never edit this file once it is on main; add 0023_*.sql instead.

ALTER TABLE settings ADD COLUMN live_interval_secs INTEGER NOT NULL DEFAULT 2
    CHECK (live_interval_secs IN (1, 2, 5, 10));

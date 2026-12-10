-- Schema v21: how many lookups a rule or a block list answered with "no" (ADR-045).
-- Migrations are append-only. Never edit this file once it is on main; add 0022_*.sql instead.

-- Counts only, in the rows that already count lookups, so they are kept and deleted together
-- with them. `lookup_history.blocked` is per device and name; `sensor_history.blocked` is for
-- all devices, also the ones whose lookups are not listed by name.
ALTER TABLE lookup_history ADD COLUMN blocked INTEGER NOT NULL DEFAULT 0 CHECK (blocked >= 0);
ALTER TABLE sensor_history ADD COLUMN blocked INTEGER NOT NULL DEFAULT 0 CHECK (blocked >= 0);

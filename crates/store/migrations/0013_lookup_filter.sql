-- Schema v13: what a rule about websites did (ADR-032).
-- Migrations are append-only. Never edit this file once it is on main; add 0014_*.sql instead.

-- How many name lookups the rule blocked, and how many it would have blocked while it only
-- watched. Only numbers: no name, no device, no time. The filter counts in memory and writes
-- the counts here once a minute and when the service stops.
ALTER TABLE rules ADD COLUMN blocked_lookups INTEGER NOT NULL DEFAULT 0 CHECK (blocked_lookups >= 0);
ALTER TABLE rules ADD COLUMN would_block_lookups INTEGER NOT NULL DEFAULT 0 CHECK (would_block_lookups >= 0);

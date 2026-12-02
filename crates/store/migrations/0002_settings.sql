-- Schema v2: user settings. One row, always id 1.
-- Migrations are append-only. Never edit this file once it is on main; add 0003_*.sql instead.

CREATE TABLE settings (
    id                INTEGER PRIMARY KEY CHECK (id = 1),
    discovery_enabled INTEGER NOT NULL DEFAULT 0 CHECK (discovery_enabled IN (0, 1))  -- "Search my network", off by default
) STRICT;

INSERT INTO settings (id) VALUES (1);

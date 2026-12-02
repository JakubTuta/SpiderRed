-- Schema v9: the DNS sensor switch (ADR-027).
-- Migrations are append-only. Never edit this file once it is on main; add 0010_*.sql instead.

ALTER TABLE settings ADD COLUMN dns_sensor INTEGER NOT NULL DEFAULT 0
    CHECK (dns_sensor IN (0, 1));  -- this PC passes on the home's name lookups, off by default

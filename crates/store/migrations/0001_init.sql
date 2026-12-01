-- Schema v1: devices seen on the local network.
-- Migrations are append-only. Never edit this file once it is on main; add 0002_*.sql instead.

CREATE TABLE devices (
    id            INTEGER PRIMARY KEY,
    mac           TEXT    NOT NULL UNIQUE,  -- lowercase aa:bb:cc:dd:ee:ff
    user_name     TEXT,                     -- name given by the user, NULL when none
    first_seen_ms INTEGER NOT NULL,         -- Unix milliseconds
    last_seen_ms  INTEGER NOT NULL          -- Unix milliseconds
) STRICT;

CREATE TABLE device_ips (
    device_id    INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    ip           TEXT    NOT NULL,
    last_seen_ms INTEGER NOT NULL,
    PRIMARY KEY (device_id, ip)
) STRICT;

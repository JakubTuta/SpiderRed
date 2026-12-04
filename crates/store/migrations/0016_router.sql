-- Schema v16: the router that SpiderRed reads its list of devices from (ADR-035).
-- Migrations are append-only. Never edit this file once it is on main; add 0017_*.sql instead.

-- At most one router. The password is never kept as text: `password_sealed` is what Windows data
-- protection made of it, and only the service account can open it again.
CREATE TABLE router_connection (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    connector       TEXT    NOT NULL CHECK (length(connector) BETWEEN 1 AND 32),
    router_mac      TEXT    NOT NULL,
    user_name       TEXT    NOT NULL,
    password_sealed BLOB    NOT NULL,
    -- The router said no to the password. SpiderRed does not ask again until somebody connects
    -- again, so the router does not lock the account, even after a restart.
    refused         INTEGER NOT NULL DEFAULT 0 CHECK (refused IN (0, 1)),
    created_ms      INTEGER NOT NULL  -- Unix milliseconds
) STRICT;

-- A name from the router is one more source of device names, so the CHECK of `device_details`
-- has to allow 'router'. SQLite cannot change a CHECK: the table is made again. Nothing points
-- at it, so copying it over is enough.
CREATE TABLE device_details_new (
    device_id INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    source    TEXT    NOT NULL CHECK (source IN ('mdns', 'ssdp', 'netbios', 'dns', 'router')),
    name      TEXT,
    model     TEXT,
    seen_ms   INTEGER NOT NULL,  -- Unix milliseconds
    PRIMARY KEY (device_id, source),
    CHECK (name IS NOT NULL OR model IS NOT NULL)
) STRICT;
INSERT INTO device_details_new (device_id, source, name, model, seen_ms)
    SELECT device_id, source, name, model, seen_ms FROM device_details;
DROP TABLE device_details;
ALTER TABLE device_details_new RENAME TO device_details;

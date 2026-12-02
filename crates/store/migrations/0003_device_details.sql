-- Schema v3: what devices said about themselves when asked ("Search my network", ADR-015).
-- Migrations are append-only. Never edit this file once it is on main; add 0004_*.sql instead.

-- One row per device and source: the name and model that source reported last.
CREATE TABLE device_details (
    device_id INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    source    TEXT    NOT NULL CHECK (source IN ('mdns', 'ssdp', 'netbios', 'dns')),
    name      TEXT,
    model     TEXT,
    seen_ms   INTEGER NOT NULL,  -- Unix milliseconds
    PRIMARY KEY (device_id, source),
    CHECK (name IS NOT NULL OR model IS NOT NULL)
) STRICT;

-- Services a device offers, such as _googlecast._tcp.
CREATE TABLE device_services (
    device_id INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    service   TEXT    NOT NULL,
    seen_ms   INTEGER NOT NULL,  -- Unix milliseconds
    PRIMARY KEY (device_id, service)
) STRICT;

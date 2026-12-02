-- Schema v6: history of network use and of who was online (ADR-022).
-- Migrations are append-only. Never edit this file once it is on main; add 0007_*.sql instead.

-- How many days of history are kept: a week, a month, three months or a year.
ALTER TABLE settings ADD COLUMN history_days INTEGER NOT NULL DEFAULT 30
    CHECK (history_days IN (7, 30, 90, 365));

-- Names of programs and websites, stored once. Only names are kept, never addresses (ADR-023).
CREATE TABLE history_names (
    id   INTEGER PRIMARY KEY,
    kind TEXT    NOT NULL CHECK (kind IN ('program', 'website')),
    name TEXT    NOT NULL,
    UNIQUE (kind, name)
) STRICT;

-- Bytes per bucket of time. Every number is added to what is there already.
-- scope: 'watch' SpiderRed was running (no bytes), 'pc' this PC, 'internet' the part of this
-- PC's traffic that went to the internet, 'home' the whole home from the router's counters.
-- measured_ms is a duration: how long the scope was measured inside the bucket.
CREATE TABLE usage_history (
    resolution     TEXT    NOT NULL CHECK (resolution IN ('minute', 'hour', 'day')),
    bucket_ms      INTEGER NOT NULL,  -- start of the bucket, Unix milliseconds
    scope          TEXT    NOT NULL CHECK (scope IN ('watch', 'pc', 'internet', 'home')),
    received_bytes INTEGER NOT NULL,
    sent_bytes     INTEGER NOT NULL,
    measured_ms    INTEGER NOT NULL,
    PRIMARY KEY (resolution, bucket_ms, scope)
) STRICT, WITHOUT ROWID;

-- Bytes per program or website and bucket.
CREATE TABLE name_history (
    resolution     TEXT    NOT NULL CHECK (resolution IN ('minute', 'hour', 'day')),
    bucket_ms      INTEGER NOT NULL,
    name_id        INTEGER NOT NULL REFERENCES history_names (id),
    received_bytes INTEGER NOT NULL,
    sent_bytes     INTEGER NOT NULL,
    PRIMARY KEY (resolution, bucket_ms, name_id)
) STRICT, WITHOUT ROWID;

-- How long a device was online per bucket. online_ms is a duration.
CREATE TABLE presence_history (
    resolution TEXT    NOT NULL CHECK (resolution IN ('minute', 'hour', 'day')),
    bucket_ms  INTEGER NOT NULL,
    device_id  INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    online_ms  INTEGER NOT NULL,
    PRIMARY KEY (resolution, bucket_ms, device_id)
) STRICT, WITHOUT ROWID;

-- Lookups by name (the busiest programs and websites of a range) and by device.
CREATE INDEX name_history_by_name ON name_history (name_id);
CREATE INDEX presence_history_by_device ON presence_history (device_id);

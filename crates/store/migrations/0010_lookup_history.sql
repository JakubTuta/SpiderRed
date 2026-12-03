-- Schema v10: name lookups per device, from the DNS sensor (ADR-027).
-- Migrations are append-only. Never edit this file once it is on main; add 0011_*.sql instead.

-- How often a device asked for a name in a bucket. Only counts are kept: no times of single
-- lookups and no addresses that came back. Hour and day buckets only.
-- Names live in history_names with kind 'website', next to the names that used data.
CREATE TABLE lookup_history (
    resolution TEXT    NOT NULL CHECK (resolution IN ('hour', 'day')),
    bucket_ms  INTEGER NOT NULL,  -- start of the bucket, Unix milliseconds
    device_id  INTEGER NOT NULL REFERENCES devices (id) ON DELETE CASCADE,
    name_id    INTEGER NOT NULL REFERENCES history_names (id),
    lookups    INTEGER NOT NULL,
    PRIMARY KEY (resolution, bucket_ms, device_id, name_id)
) STRICT, WITHOUT ROWID;

-- How long the DNS sensor listened per bucket, and how many lookups it saw from all devices.
-- measured_ms is a duration. It tells "nobody asked" from "not measured".
CREATE TABLE sensor_history (
    resolution  TEXT    NOT NULL CHECK (resolution IN ('minute', 'hour', 'day')),
    bucket_ms   INTEGER NOT NULL,
    measured_ms INTEGER NOT NULL,
    lookups     INTEGER NOT NULL,
    PRIMARY KEY (resolution, bucket_ms)
) STRICT, WITHOUT ROWID;

CREATE INDEX lookup_history_by_device ON lookup_history (device_id);
CREATE INDEX lookup_history_by_name ON lookup_history (name_id);

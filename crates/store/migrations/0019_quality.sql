-- Schema v19: connection quality, echo requests to the router and to the name server (ADR-041).
-- Migrations are append-only. Never edit this file once it is on main; add 0020_*.sql instead.

ALTER TABLE settings ADD COLUMN quality_check INTEGER NOT NULL DEFAULT 1
    CHECK (quality_check IN (0, 1));  -- on by default

-- Requests per bucket of time and target. Every number is added to what is there already.
-- time_sum_us is the times of the answers added up, slowest_us the slowest answer.
CREATE TABLE quality_history (
    resolution  TEXT    NOT NULL CHECK (resolution IN ('minute', 'hour', 'day')),
    bucket_ms   INTEGER NOT NULL,  -- start of the bucket, Unix milliseconds
    target      TEXT    NOT NULL CHECK (target IN ('home', 'internet')),
    requests    INTEGER NOT NULL,
    lost        INTEGER NOT NULL,
    time_sum_us INTEGER NOT NULL,
    slowest_us  INTEGER NOT NULL,
    PRIMARY KEY (resolution, bucket_ms, target)
) STRICT, WITHOUT ROWID;

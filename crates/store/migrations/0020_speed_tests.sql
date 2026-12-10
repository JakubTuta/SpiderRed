-- Schema v20: results of the speed test (ADR-042).
-- Migrations are append-only. Never edit this file once it is on main; add 0021_*.sql instead.

-- One row per test. Kept as long as the day history is, and at most 500 rows.
CREATE TABLE speed_tests (
    at_ms         INTEGER PRIMARY KEY,  -- when the test ended, Unix milliseconds
    download_mbps REAL    NOT NULL,
    upload_mbps   REAL    NOT NULL,
    latency_ms    REAL    NOT NULL,
    server        TEXT                  -- place of the test server, for example WAW
) STRICT;

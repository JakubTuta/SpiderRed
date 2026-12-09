-- Schema v18: "Search my network" is on for a new install (ADR-039).
-- Migrations are append-only. Never edit this file once it is on main; add 0019_*.sql instead.

-- An install that has run before has at least one device (this PC is one), and keeps its choice.
UPDATE settings SET discovery_enabled = 1 WHERE NOT EXISTS (SELECT 1 FROM devices);

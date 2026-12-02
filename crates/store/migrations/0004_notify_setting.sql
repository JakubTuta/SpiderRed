-- Schema v4: the new-device notification setting.
-- Migrations are append-only. Never edit this file once it is on main; add 0005_*.sql instead.

ALTER TABLE settings ADD COLUMN notify_new_devices INTEGER NOT NULL DEFAULT 1
    CHECK (notify_new_devices IN (0, 1));  -- tray notification for a new device, on by default

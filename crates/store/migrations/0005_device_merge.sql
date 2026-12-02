-- Schema v5: merging devices that are really one (MAC address randomization).
-- Migrations are append-only. Never edit this file once it is on main; add 0006_*.sql instead.

-- A device that was merged into another points at it. The other device is the one people see.
-- Its hardware address stays in the table, so later sightings of it still find their way home.
-- Merged devices always point at a device that is not merged itself.
ALTER TABLE devices ADD COLUMN merged_into INTEGER REFERENCES devices (id);

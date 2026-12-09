-- Schema v17: the home network.
-- Migrations are append-only. Never edit this file once it is on main; add 0018_*.sql instead.

-- At most one. `gateway_mac` is the hardware address of the router on the network SpiderRed
-- was first used on, or the one the person later said is theirs. A search of the network runs
-- only where the router has this address (ground rule 3: own network only).
CREATE TABLE home_network (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    gateway_mac TEXT    NOT NULL,
    saved_ms    INTEGER NOT NULL  -- Unix milliseconds
) STRICT;

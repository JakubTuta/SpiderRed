-- Schema v7: what the file of a program says about itself (ADR-025).
-- Migrations are append-only. Never edit this file once it is on main; add 0008_*.sql instead.
--
-- Only for programs that appear in the history. Rows go when the program leaves the history and
-- with "Delete history". The text is never trusted: the UI says "describes itself as".

CREATE TABLE program_files (
    program     TEXT    NOT NULL PRIMARY KEY,  -- program name as the UI shows it
    description TEXT,                          -- the file's description, cleaned, NULL when mixed
    company     TEXT,                          -- the company the file names
    mixed       INTEGER NOT NULL DEFAULT 0 CHECK (mixed IN (0, 1)),  -- files of this name disagree
    CHECK (mixed = 1 OR description IS NOT NULL)
) STRICT, WITHOUT ROWID;

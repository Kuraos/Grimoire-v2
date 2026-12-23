-- Check-ins de energía y ánimo de la v1 (docs/tasks/fase-4.md, decisión 2). Solo guarda lo que
-- trae la migración: todavía no hay API ni interfaz.
CREATE TABLE daily_checkins (
    id         TEXT    PRIMARY KEY,
    local_date TEXT    NOT NULL UNIQUE,
    energy     INTEGER NOT NULL CHECK (energy BETWEEN 1 AND 5),
    mood       INTEGER NOT NULL CHECK (mood BETWEEN 1 AND 5),
    note       TEXT,
    created_at TEXT    NOT NULL
);

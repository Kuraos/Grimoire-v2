-- Revisión semanal (docs/tasks/fase-5-revision.md, 5.4.2). Aditiva.

-- Una reseña por semana ISO (`AAAA-Www`, `reviews::validate_week`). Gana la última escritura, sin
-- `save_id` (decisión 1). El XP es una fila de `xp_log` con `mark_id` = id (decisión 4).
CREATE TABLE weekly_reviews (
    id          TEXT PRIMARY KEY,
    week_iso    TEXT NOT NULL UNIQUE,
    what_worked TEXT,
    what_failed TEXT,
    next_change TEXT,
    rating      INTEGER CHECK (rating BETWEEN 1 AND 5 OR rating IS NULL),
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

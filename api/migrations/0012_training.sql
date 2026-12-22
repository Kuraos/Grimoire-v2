-- Entrenamiento (docs/tasks/fase-5-entrenamiento.md, 5.7.3).
--
-- Grupos musculares y plantillas no tienen tabla: son constantes del dominio (decisión 2,
-- fila 74). Pesos en gramos y distancias en metros, enteros. Todo lo derivado (volumen, ritmo,
-- 1RM, progreso de una meta) se calcula al leer.

-- Id = UUID v5 del nombre normalizado (decisión 3): la unicidad del nombre la da el id, sin
-- índice aparte. `muscle_group` es la clave de `training::MUSCLE_GROUPS`.
CREATE TABLE exercises (
    id                 TEXT    PRIMARY KEY,
    name               TEXT    NOT NULL CHECK (length(trim(name)) > 0),
    muscle_group       TEXT    CHECK (muscle_group IN ('legs', 'back', 'chest', 'shoulders', 'arms', 'core')),
    archived           INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    progresses_from_id TEXT    REFERENCES exercises (id),
    notes              TEXT,
    mastery_reps       INTEGER CHECK (mastery_reps IS NULL OR mastery_reps > 0),
    created_at         TEXT    NOT NULL
);

-- Una tabla para las tres modalidades (v1). `local_date` es el día de la sesión, no un instante
-- (decisión 4). `habit_mark_id` es el id de la marca que el cliente encoló aparte (decisión 5):
-- sin clave foránea, porque la marca llega después y puede ser rechazada.
CREATE TABLE training_sessions (
    id            TEXT    PRIMARY KEY,
    kind          TEXT    NOT NULL CHECK (kind IN ('strength', 'hema', 'cardio')),
    local_date    TEXT    NOT NULL,
    name          TEXT,
    duration_s    INTEGER CHECK (duration_s IS NULL OR duration_s > 0),
    notes         TEXT,
    intensity     INTEGER CHECK (intensity IS NULL OR intensity BETWEEN 1 AND 5),
    techniques    TEXT,
    cardio_kind   TEXT    CHECK (cardio_kind IS NULL OR cardio_kind IN ('run', 'bike', 'other')),
    distance_m    INTEGER CHECK (distance_m IS NULL OR distance_m >= 0),
    habit_id      TEXT    REFERENCES habits (id) ON DELETE SET NULL,
    habit_mark_id TEXT,
    created_at    TEXT    NOT NULL
);
-- bitácora paginada por (local_date DESC, id DESC), rangos de semana y mes (volumen, logros,
-- misión) y la sesión de hoy
CREATE INDEX training_sessions_date ON training_sessions (local_date, id);
-- hábito sugerido por modalidad: la última sesión de esa modalidad con hábito
CREATE INDEX training_sessions_kind ON training_sessions (kind, local_date);

-- Las series viajan dentro de su sesión y se escriben con ella (decisión 1): sin id propio. La
-- clave primaria sirve también para leer las series de una sesión.
CREATE TABLE training_sets (
    session_id  TEXT    NOT NULL REFERENCES training_sessions (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL CHECK (position >= 0),
    exercise_id TEXT    NOT NULL REFERENCES exercises (id),
    reps        INTEGER NOT NULL CHECK (reps > 0),
    weight_g    INTEGER NOT NULL CHECK (weight_g >= 0),
    rpe         INTEGER CHECK (rpe IS NULL OR rpe BETWEEN 1 AND 10),
    PRIMARY KEY (session_id, position)
);
-- progreso de una meta (MAX/COUNT con `reps >= ?`), curva y pista de un ejercicio, sin recorrer
-- todas las series: cubre la consulta de la meta
CREATE INDEX training_sets_exercise ON training_sets (exercise_id, reps, weight_g);

-- `achieved_at` se sella una vez y no se reabre. Sin color ni ícono (decisión 9).
CREATE TABLE strength_goals (
    id              TEXT    PRIMARY KEY,
    exercise_id     TEXT    NOT NULL REFERENCES exercises (id),
    target_weight_g INTEGER NOT NULL CHECK (target_weight_g >= 0),
    target_reps     INTEGER NOT NULL DEFAULT 1 CHECK (target_reps > 0),
    deadline        TEXT,
    achieved_at     TEXT,
    archived        INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_at      TEXT    NOT NULL
);
-- las metas abiertas de los ejercicios que toca una sesión
CREATE INDEX strength_goals_exercise ON strength_goals (exercise_id);

-- Una medida por tipo y día: medir dos veces es corregir (v1). `value_milli` son milésimas de la
-- unidad del tipo (kg o cm). El índice único sirve también para la serie de un tipo.
CREATE TABLE body_metrics (
    id          TEXT    PRIMARY KEY,
    kind        TEXT    NOT NULL CHECK (kind IN ('weight', 'waist', 'chest', 'arm', 'thigh', 'hip')),
    measured_on TEXT    NOT NULL,
    value_milli INTEGER NOT NULL CHECK (value_milli > 0),
    note        TEXT,
    created_at  TEXT    NOT NULL,
    UNIQUE (kind, measured_on)
);

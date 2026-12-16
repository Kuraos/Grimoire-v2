-- Eventos del calendario (docs/tasks/fase-5-calendario.md, 5.6.2).
--
-- Hora de pared, sin zona (ADR 0009): `start_at` y `end_at` son `YYYY-MM-DDTHH:MM`. Como el texto
-- ordena igual que el tiempo, la ventana se filtra sobre `start_at` sin columna de día aparte.
-- Un solo maestro por serie; las repeticiones se expanden al leer (`domain::calendar`).
CREATE TABLE calendar_events (
    id               TEXT PRIMARY KEY,
    title            TEXT NOT NULL CHECK (length(trim(title)) > 0),
    category         TEXT,
    color            TEXT NOT NULL,
    start_at         TEXT NOT NULL,
    end_at           TEXT,
    notes            TEXT,
    recurrence       TEXT NOT NULL DEFAULT 'none' CHECK (recurrence IN ('none', 'daily', 'weekly')),
    -- Último día en que puede caer una repetición, inclusive. NULL: sin fin.
    recurrence_until TEXT,
    -- Clave natural de un evento importado de un .ics; el id es UUID v5 de ella, así que reimportar
    -- actualiza la misma fila (decisión 3).
    ics_uid          TEXT UNIQUE,
    created_at       TEXT NOT NULL
);
CREATE INDEX calendar_events_start ON calendar_events (start_at);

-- `GET /calendar` cuenta las tareas cerradas por día. La 5.5.4 midió que Misiones cabía sin este
-- índice; el calendario lee por rango de días y lo necesita.
CREATE INDEX tasks_completed_on ON tasks (completed_on);

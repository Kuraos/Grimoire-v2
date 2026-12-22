-- Erario (docs/tasks/fase-5-erario.md, 5.8.3). Aditiva.
--
-- Dinero en pesos enteros, solo COP, siempre positivo: el signo lo pone `kind` (decisión 1). El
-- tope de 10^12 es `ledger::MAX_AMOUNT`. Saldos y ahorro se derivan de los asientos, no se guardan
-- (decisión 2).

CREATE TABLE ledger_accounts (
    id            TEXT    PRIMARY KEY,
    name          TEXT    NOT NULL CHECK (length(trim(name)) > 0),
    kind          TEXT    NOT NULL CHECK (kind IN ('cash', 'bank', 'savings', 'debt')),
    opening_minor INTEGER NOT NULL DEFAULT 0
                  CHECK (opening_minor BETWEEN -1000000000000 AND 1000000000000),
    color         TEXT    NOT NULL,
    archived      INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_at    TEXT    NOT NULL
);

-- `name_key` es `ledger::category_key(name)`: `lower()` de SQLite no pliega las tildes (fila 95).
CREATE TABLE ledger_categories (
    id         TEXT    PRIMARY KEY,
    name       TEXT    NOT NULL CHECK (length(trim(name)) > 0),
    name_key   TEXT    NOT NULL,
    kind       TEXT    NOT NULL CHECK (kind IN ('expense', 'income')),
    color      TEXT    NOT NULL,
    archived   INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_at TEXT    NOT NULL,
    UNIQUE (kind, name_key)
);

-- Rige la fila más reciente con mes <= al pedido; un 0 corta la herencia (decisión 4). La clave
-- primaria sirve para buscarla.
CREATE TABLE ledger_budgets (
    category_id  TEXT    NOT NULL REFERENCES ledger_categories (id) ON DELETE CASCADE,
    month        TEXT    NOT NULL CHECK (month GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
    amount_minor INTEGER NOT NULL CHECK (amount_minor BETWEEN 0 AND 1000000000000),
    PRIMARY KEY (category_id, month)
);

-- `achieved_at` se sella una vez y no se reabre.
CREATE TABLE ledger_goals (
    id           TEXT    PRIMARY KEY,
    name         TEXT    NOT NULL CHECK (length(trim(name)) > 0),
    target_minor INTEGER NOT NULL CHECK (target_minor BETWEEN 1 AND 1000000000000),
    account_id   TEXT    NOT NULL REFERENCES ledger_accounts (id),
    deadline     TEXT,
    achieved_at  TEXT,
    archived     INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_at   TEXT    NOT NULL
);

-- Un traspaso es una fila, con origen y destino (decisión 3). `local_date` es el día del gasto; el
-- del acto solo decide el XP y vive en `xp_log`.
CREATE TABLE ledger_entries (
    id                 TEXT    PRIMARY KEY,
    kind               TEXT    NOT NULL CHECK (kind IN ('expense', 'income', 'transfer')),
    account_id         TEXT    NOT NULL REFERENCES ledger_accounts (id),
    counter_account_id TEXT    REFERENCES ledger_accounts (id),
    category_id        TEXT    REFERENCES ledger_categories (id),
    goal_id            TEXT    REFERENCES ledger_goals (id),
    amount_minor       INTEGER NOT NULL CHECK (amount_minor BETWEEN 1 AND 1000000000000),
    local_date         TEXT    NOT NULL,
    concept            TEXT    NOT NULL CHECK (length(trim(concept)) > 0),
    created_at         TEXT    NOT NULL,
    CHECK ((kind = 'transfer') = (counter_account_id IS NOT NULL)),
    CHECK (counter_account_id IS NULL OR counter_account_id <> account_id),
    CHECK (category_id IS NULL OR kind <> 'transfer'),
    CHECK (goal_id IS NULL OR kind = 'transfer')
);
-- el mes y la serie de 6 meses
CREATE INDEX ledger_entries_date ON ledger_entries (local_date, id);
-- saldos, sin tocar la tabla: lo que sale y entra por el origen, y lo que llega por traspaso
CREATE INDEX ledger_entries_account ON ledger_entries (account_id, kind, amount_minor);
CREATE INDEX ledger_entries_counter ON ledger_entries (counter_account_id, amount_minor)
    WHERE counter_account_id IS NOT NULL;
-- lo ahorrado en una reliquia, y si tiene aportes
CREATE INDEX ledger_entries_goal ON ledger_entries (goal_id) WHERE goal_id IS NOT NULL;
-- asientos por partida (catálogo) y si está en uso
CREATE INDEX ledger_entries_category ON ledger_entries (category_id)
    WHERE category_id IS NOT NULL;

-- Un cierre por mes. Las cifras son las del primer cierre y no cambian al editar los textos
-- (decisión 6). El XP es una fila de `xp_log` con `mark_id` = id.
CREATE TABLE ledger_month_reviews (
    id                 TEXT    PRIMARY KEY,
    month              TEXT    NOT NULL UNIQUE
                       CHECK (month GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
    what_worked        TEXT,
    what_leaked        TEXT,
    next_change        TEXT,
    rating             INTEGER CHECK (rating BETWEEN 1 AND 5 OR rating IS NULL),
    budget_total_minor INTEGER NOT NULL,
    spent_minor        INTEGER NOT NULL,
    unclassified_count INTEGER NOT NULL,
    created_at         TEXT    NOT NULL,
    updated_at         TEXT    NOT NULL
);

-- Las partidas y el arca de la v1 (`LEDGER_CATEGORY_DEFAULTS`, `main.py`), una sola vez: allí se
-- volvían a sembrar en cada arranque y lo renombrado reaparecía (fila 88).
INSERT INTO ledger_categories (id, name, name_key, kind, color, created_at) VALUES
    ('00000000-0000-7000-8000-00000000e001', 'Alimentación', 'alimentación', 'expense', '#5aa885', '2026-12-22T00:00:00Z'),
    ('00000000-0000-7000-8000-00000000e002', 'Transporte', 'transporte', 'expense', '#6f93e0', '2026-12-22T00:00:00Z'),
    ('00000000-0000-7000-8000-00000000e003', 'Universidad', 'universidad', 'expense', '#a98bf0', '2026-12-22T00:00:00Z'),
    ('00000000-0000-7000-8000-00000000e004', 'Salud', 'salud', 'expense', '#63a9c4', '2026-12-22T00:00:00Z'),
    ('00000000-0000-7000-8000-00000000e005', 'Ocio', 'ocio', 'expense', '#cf7ba6', '2026-12-22T00:00:00Z'),
    ('00000000-0000-7000-8000-00000000e006', 'Hogar', 'hogar', 'expense', '#b8807f', '2026-12-22T00:00:00Z'),
    ('00000000-0000-7000-8000-00000000e007', 'Otros gastos', 'otros gastos', 'expense', '#9a90b5', '2026-12-22T00:00:00Z'),
    ('00000000-0000-7000-8000-00000000e008', 'Ingreso', 'ingreso', 'income', '#5aa885', '2026-12-22T00:00:00Z');
INSERT INTO ledger_accounts (id, name, kind, color, created_at) VALUES
    ('00000000-0000-7000-8000-00000000a001', 'Efectivo', 'cash', '#5aa885', '2026-12-22T00:00:00Z');

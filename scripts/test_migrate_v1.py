"""Tests de migrate_v1.py con una v1 sintética. Uso: python -I scripts/test_migrate_v1.py."""
import contextlib
import io
import sqlite3
import sys
import unittest
from datetime import date, datetime
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from migrate_v1 import Migration, exercise_id, load, new_id, rank  # noqa: E402

# Las columnas de `backend/models.py` de la v1 que lee el script.
SCHEMA = """
CREATE TABLE users (id INTEGER PRIMARY KEY, name, xp, level, lives, last_streak_eval, created_at);
CREATE TABLE habit_categories (id INTEGER PRIMARY KEY, name, color, created_at);
CREATE TABLE habits (id INTEGER PRIMARY KEY, name, category, frequency, days, target_per_week, xp_reward, color, active, notes, tags, created_at);
CREATE TABLE habit_logs (id INTEGER PRIMARY KEY, habit_id, completed_at, notes);
CREATE TABLE projects (id INTEGER PRIMARY KEY, name, description, status, color, category, vault_note_path, created_at);
CREATE TABLE tasks (id INTEGER PRIMARY KEY, title, description, category, priority, project_id, due_date, xp_reward, completed, completed_at, created_at, status, position, remind_at, tags, vault_note_path);
CREATE TABLE checklist_items (id INTEGER PRIMARY KEY, task_id, text, done, position);
CREATE TABLE pomodoro_sessions (id INTEGER PRIMARY KEY, task_id, project_id, work_minutes, completed, started_at, finished_at);
CREATE TABLE diary_entries (id INTEGER PRIMARY KEY, entry_date, content, tags, updated_at);
CREATE TABLE daily_checkins (id INTEGER PRIMARY KEY, checkin_date, energy, mood, note, created_at);
CREATE TABLE quests (id INTEGER PRIMARY KEY, template_key, period_key, xp_reward, claimed, claimed_at);
CREATE TABLE achievements (id INTEGER PRIMARY KEY, key, unlocked, unlocked_at);
CREATE TABLE muscle_groups (id INTEGER PRIMARY KEY, name);
CREATE TABLE exercises (id INTEGER PRIMARY KEY, name, muscle_group_id, archived, progresses_from_id, notes, mastery_reps, created_at);
CREATE TABLE body_metrics (id INTEGER PRIMARY KEY, kind, measured_on, value_milli, note, created_at);
CREATE TABLE accounts (id INTEGER PRIMARY KEY, name, kind, currency, opening_minor, color, archived, created_at);
CREATE TABLE ledger_categories (id INTEGER PRIMARY KEY, name, kind, color, archived, created_at);
CREATE TABLE category_budgets (id INTEGER PRIMARY KEY, category_id, month_key, amount_minor);
CREATE TABLE savings_goals (id INTEGER PRIMARY KEY, name, target_minor, account_id, deadline, achieved_at, archived, created_at);
CREATE TABLE ledger_entries (id INTEGER PRIMARY KEY, account_id, category_id, kind, amount_minor, occurred_on, concept, note, tags, counter_account_id, goal_id, created_at);
CREATE TABLE xp_log (id INTEGER PRIMARY KEY, source, source_id, amount, earned_at);
CREATE TABLE calendar_events (id INTEGER PRIMARY KEY); CREATE TABLE training_sessions (id INTEGER PRIMARY KEY);
CREATE TABLE training_sets (id INTEGER PRIMARY KEY); CREATE TABLE strength_goals (id INTEGER PRIMARY KEY);
CREATE TABLE weekly_reviews (id INTEGER PRIMARY KEY); CREATE TABLE ledger_month_reviews (id INTEGER PRIMARY KEY);
"""

DATA = """
INSERT INTO users VALUES (1, 'Prueba', 135, 1, 0, '2026-08-20', '2026-06-17 08:00:00');
INSERT INTO habit_categories VALUES (1, 'Físico', '#6a9b7f', '2026-08-01 10:00:00.000001');
INSERT INTO habits VALUES (1, 'Correr', 'Físico', 'daily', '0,1', 1, 20, '#6a9b7f', 1, NULL, NULL, '2026-06-17 08:00:00');
-- 1: sin microsegundos, UTC: las 03:00 del 18 son las 22:00 del 17. 2: hora de Bogotá, cruza el día en UTC.
INSERT INTO habit_logs VALUES (1, 1, '2026-06-18 03:00:00', NULL), (2, 1, '2026-08-11 20:07:48.294598', NULL);
INSERT INTO projects VALUES (8, 'Vivo', NULL, 'active', '#9b7fc4', NULL, 'nota.md', '2026-08-09 14:00:00.000001');
INSERT INTO tasks VALUES
  (10, 'Baja', NULL, NULL, 'low', 8, NULL, 15, 0, NULL, '2026-09-19 22:05:08', 'todo', 0, NULL, 'a', NULL),
  (11, 'Alta; con '' y ;', NULL, NULL, 'high', 8, '2027-01-15', 15, 0, NULL, '2026-09-19 22:05:08', 'todo', 0, '2026-12-01 09:00:00.000000', NULL, NULL),
  (12, 'Hecha', NULL, NULL, 'medium', NULL, NULL, 15, 1, '2026-08-16 21:00:00.500000', '2026-08-09 14:00:00.000001', 'done', 0, NULL, NULL, NULL);
INSERT INTO checklist_items VALUES (1, 11, 'ítem', 1, 0);
INSERT INTO pomodoro_sessions VALUES (1, NULL, 4, 30, 1, '2026-08-25 23:40:00.000001', '2026-08-26 00:10:00.000001');
-- El pago del 5 de julio es de la entrada de febrero; la del 5 de julio está vacía.
INSERT INTO diary_entries VALUES (3, '2026-02-10', 'texto', 'x', '2026-07-05 21:53:46.964317'),
  (4, '2026-07-05', '  ', NULL, '2026-07-05 21:57:45.093302'),
  (5, '2026-07-06', 'otro', NULL, '2026-07-06 03:10:25.128574');
INSERT INTO daily_checkins VALUES (1, '2026-07-02', 3, 4, NULL, '2026-07-03 03:44:03');
INSERT INTO achievements VALUES (1, 'first_blood', 1, '2026-06-17 22:00:00.000001'),
  (2, 'first_entry', 1, '2026-08-23 21:48:59.000001'), (3, 'iron_month', 0, NULL);
INSERT INTO muscle_groups VALUES (1, 'Pierna');
INSERT INTO exercises VALUES (1, 'Pistol', 1, 0, 2, NULL, NULL, '2026-10-20 10:00:00.000001'),
  (2, 'Sentadilla', 1, 0, NULL, NULL, 12, '2026-10-20 10:00:00.000001');
INSERT INTO body_metrics VALUES (1, 'weight', '2026-10-20', 70000, NULL, '2026-10-20 10:00:00.000001');
INSERT INTO accounts VALUES (1, 'Efectivo', 'cash', 'COP', 5000, '#5aa885', 0, '2026-08-16 10:00:00.000001');
INSERT INTO ledger_categories VALUES (1, 'Alimentación', 'expense', '#5aa885', 0, '2026-08-16 10:00:00.000001');
INSERT INTO category_budgets VALUES (1, 1, '2026-08', 1000);
INSERT INTO savings_goals VALUES (1, 'Meta', 9000, 1, NULL, NULL, 0, '2026-08-23 10:00:00.000001');
INSERT INTO ledger_entries VALUES
  (1, 1, 1, 'expense', 700, '2026-08-20', 'pan', NULL, NULL, NULL, NULL, '2026-08-23 21:48:59.900000'),
  (2, 1, NULL, 'expense', 300, '2026-08-20', 'té', NULL, '', NULL, NULL, '2026-08-23 21:48:59.900001');
INSERT INTO xp_log VALUES
  (1, 'habit', 1, 20, '2026-06-18 02:59:59'), (2, 'habit', 1, -20, '2026-06-18 02:59:59'),
  (3, 'habit', 1, 20, '2026-06-18 03:00:00'), (4, 'habit', 1, 20, '2026-08-11 20:07:48.300000'),
  (5, 'task', 12, 15, '2026-08-16 21:00:00.506000'), (6, 'task', 99, 15, '2026-08-16 21:00:00.506000'),
  (7, 'pomodoro', 1, 15, '2026-08-26 00:10:00.010000'),
  (8, 'diary', NULL, 5, '2026-07-05 21:53:46.972437'), (9, 'diary', NULL, 5, '2026-07-06 03:09:56.526757'),
  (10, 'checkin', NULL, 5, '2026-08-12 23:42:55.895751'), (11, 'ledger_day', NULL, 5, '2026-08-23 21:48:59.913511'),
  (12, 'quest', 61, 30, '2026-08-16 23:20:19.208369');
"""


def db(sql: str) -> sqlite3.Connection:
    con = sqlite3.connect(":memory:")
    con.row_factory = sqlite3.Row
    con.executescript(sql)
    return con


def migrate(extra: str = "", today=date(2026, 12, 23)) -> str:
    projects = db(SCHEMA + "INSERT INTO projects VALUES "
                  "(4, 'Borrado', NULL, 'active', '#5aa885', NULL, NULL, '2026-08-09 14:00:00.000001');")
    quests = db(SCHEMA + "INSERT INTO quests VALUES (61, 'daily_habits_3', '2026-08-16', 30, 1, "
                "'2026-08-16 23:20:19.204369'), (62, 'daily_task_2', '2026-08-16', 20, 0, NULL);")
    with contextlib.redirect_stdout(io.StringIO()):
        return Migration(db(SCHEMA + DATA + extra), projects, quests, today).run()


class MigrateV1(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.sql = migrate()
        cls.v2 = load(cls.sql)

    def q(self, sql: str):
        return self.v2.execute(sql).fetchall()

    def test_repetible(self):
        self.assertEqual(self.sql, migrate())

    def test_marcas_en_utc_y_en_bogota(self):
        self.assertEqual(self.q("SELECT local_date, completed_at FROM habit_logs ORDER BY 1"),
                         [("2026-06-17", "2026-06-18T03:00:00.000Z"),
                          ("2026-08-11", "2026-08-12T01:07:48.294Z")])

    def test_cada_marca_toma_su_pago_mas_cercano(self):
        rows = self.q("SELECT x.created_at, l.local_date FROM xp_log x LEFT JOIN habit_logs l "
                      "ON l.id = x.mark_id WHERE x.source = 'habit' ORDER BY x.id")
        self.assertEqual([d for _, d in rows], [None, None, "2026-06-17", "2026-08-11"])

    def test_tareas(self):
        self.assertEqual(self.q("SELECT title, status, completed_on, remind_at FROM tasks ORDER BY status, rank"),
                         [("Hecha", "done", "2026-08-16", None),
                          ("Alta; con ' y ;", "todo", None, "2026-12-01T14:00:00Z"),
                          ("Baja", "todo", None, None)])
        self.assertEqual(self.q("SELECT t.title, x.source_id IS NULL FROM xp_log x LEFT JOIN tasks t "
                                "ON t.grant_id = x.mark_id WHERE x.source = 'task' ORDER BY x.id"),
                         [("Hecha", 0), (None, 1)])

    def test_rank_creciente_y_sin_cero_final(self):
        keys = [rank(i) for i in range(61 * 61)]
        self.assertEqual(keys, sorted(set(keys)))
        self.assertFalse([k for k in keys if k.endswith("0")])

    def test_proyecto_borrado_se_recrea_cerrado(self):
        self.assertEqual(self.q("SELECT p.name, p.status, s.local_date, s.finished_at, x.amount "
                                "FROM pomodoro_sessions s JOIN projects p ON p.id = s.project_id "
                                "JOIN xp_log x ON x.mark_id = s.id"),
                         [("Borrado", "closed", "2026-08-26", "2026-08-26T05:10:00Z", 15)])

    def test_diario(self):
        self.assertEqual(self.q("SELECT e.local_date, x.amount FROM diary_entries e "
                                "JOIN xp_log x ON x.mark_id = e.id ORDER BY 1"),
                         [("2026-02-10", 5), ("2026-07-06", 5)])

    def test_pagos_por_dia_y_misiones(self):
        self.assertEqual(self.q("SELECT source, source_id, mark_id FROM xp_log "
                                "WHERE source IN ('checkin', 'ledger_day', 'quest') ORDER BY source"),
                         [("checkin", "2026-08-12", None), ("ledger_day", "2026-08-23", None),
                          ("quest", "daily_habits_3", "quest:daily_habits_3:2026-08-16")])
        self.assertEqual(self.q("SELECT template_key, period_key FROM quest_claims"),
                         [("daily_habits_3", "2026-08-16")])

    def test_usuario_y_semillas(self):
        self.assertEqual(self.q("SELECT xp, lives, settled_through FROM users"), [(135, 0, "2026-08-19")])
        self.assertEqual(self.q("SELECT (SELECT COUNT(*) FROM habit_categories), "
                                "(SELECT COUNT(*) FROM ledger_categories), (SELECT COUNT(*) FROM ledger_accounts)"),
                         [(1, 1, 1)])

    def test_ejercicio(self):
        # el id de «Press Banca » de la 5.7.1, igual en Rust, Python y npm
        self.assertEqual(exercise_id("Press Banca "), "95f169bb-b41f-5419-b7fe-3552cbaeaaa6")
        self.assertEqual(self.q("SELECT a.name, b.name, a.muscle_group FROM exercises a "
                                "JOIN exercises b ON b.id = a.progresses_from_id"),
                         [("Pistol", "Sentadilla", "legs")])

    def test_ids_v7_y_orden_del_libro(self):
        i = new_id("t", 1, datetime(2026, 8, 23))
        self.assertRegex(i, r"^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$")
        self.assertEqual(self.q("SELECT concept FROM ledger_entries ORDER BY id"), [("pan",), ("té",)])

    def test_no_se_aplica_dos_veces(self):
        with self.assertRaises(sqlite3.IntegrityError):
            load(self.sql + self.sql)

    def test_se_detiene(self):
        for extra, why in {
            "UPDATE accounts SET currency = 'USD'": "COP",
            "UPDATE habits SET created_at = '2026-06-17T08:00:00Z'": "formato de fecha",
            "UPDATE users SET xp = 136": "suma de xp_log",
            "UPDATE users SET level = 2": "nivel",
            "UPDATE pomodoro_sessions SET project_id = 5": "respaldo",
            "UPDATE pomodoro_sessions SET task_id = 77": "no existe",
            "UPDATE pomodoro_sessions SET finished_at = NULL": "sin fin",
            "INSERT INTO weekly_reviews VALUES (1)": "weekly_reviews",
            "UPDATE xp_log SET source = 'otro' WHERE id = 10": "otro",
            "UPDATE xp_log SET earned_at = '2026-08-17 10:00:00.000001' WHERE id = 12": "misión",
            "UPDATE diary_entries SET content = '' WHERE id = 3": "diario",
            "UPDATE achievements SET unlocked = 0 WHERE id = 1": "first_blood",
        }.items():
            with self.subTest(extra), self.assertRaises(SystemExit) as e:
                migrate(extra + ";")
            self.assertIn(why, str(e.exception), extra)


if __name__ == "__main__":
    unittest.main()

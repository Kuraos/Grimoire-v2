"""Compara la v1 con la base migrada (fase-4.md, 4.2). Las consultas son propias: no usa migrate_v1.py.

La v2 puede ser un `.sql` (dump de `wrangler d1 export`) o un archivo SQLite. Con `--api` compara
además lo que responden las dos APIs: nivel, rachas, XP por hábito, saldos, el mes del
erario y logros. Imprime qué comprobación falla y cuántas filas difieren, nunca textos ni montos.

Uso: python -I scripts/verify_migration.py V1.db V2.(sql|db)
         [--api URL_V1 URL_V2 ARCHIVO_TOKEN_V2]
Sale con 1 si hay diferencias.
"""
import argparse
import json
import sqlite3
import sys
import urllib.request
from collections import Counter
from pathlib import Path


def day(col: str) -> str:
    """Día de Bogotá en la v1: con microsegundos es hora local; sin ellos, UTC (decisión 1)."""
    return f"CASE WHEN {col} LIKE '%.%' THEN date({col}) ELSE date({col}, '-5 hours') END"


def utc(col: str) -> str:
    """El instante en UTC, al segundo, desde la v1."""
    return (f"CASE WHEN {col} LIKE '%.%' THEN datetime(substr({col}, 1, 19), '+5 hours') "
            f"ELSE {col} END")


def u2(col: str) -> str:
    """El mismo instante desde la v2, y su día de Bogotá."""
    return f"datetime(substr({col}, 1, 19))"


def bog(col: str) -> str:
    return f"date(substr({col}, 1, 19), '-5 hours')"


# nombre → (consulta v1, consulta v2). Se comparan como multiconjuntos de filas.
CHECKS = {
    "usuario": (f"SELECT name, xp, lives, date(last_streak_eval, '-1 day'), {utc('created_at')} FROM users",
                f"SELECT name, xp, lives, settled_through, {u2('created_at')} FROM users"),
    "XP por fuente y día": (
        f"SELECT source, {day('earned_at')}, COUNT(*), SUM(amount) FROM xp_log GROUP BY 1, 2",
        f"SELECT source, {bog('created_at')}, COUNT(*), SUM(amount) FROM xp_log GROUP BY 1, 2"),
    "XP, instante a instante": (f"SELECT source, amount, {utc('earned_at')} FROM xp_log",
                                f"SELECT source, amount, {u2('created_at')} FROM xp_log"),
    "categorías de hábitos": ("SELECT name, color FROM habit_categories",) * 2,
    "hábitos": (
        "SELECT name, category, frequency, days, target_per_week, xp_reward, color, active, notes, tags, "
        f"{utc('created_at')} FROM habits",
        "SELECT name, category, frequency, days, target_per_week, xp_reward, color, active, notes, tags, "
        f"{u2('created_at')} FROM habits"),
    "marcas por hábito y día": (
        f"SELECT h.name, {day('l.completed_at')}, {utc('l.completed_at')} FROM habit_logs l "
        "JOIN habits h ON h.id = l.habit_id",
        f"SELECT h.name, l.local_date, {u2('l.completed_at')} FROM habit_logs l "
        "JOIN habits h ON h.id = l.habit_id"),
    "XP por hábito": (
        "SELECT h.name, SUM(x.amount) FROM xp_log x JOIN habits h ON h.id = x.source_id "
        "WHERE x.source = 'habit' GROUP BY 1",) * 2,
    "cada marca con un pago de su hábito y su día": (
        f"SELECT h.name, {day('l.completed_at')} FROM habit_logs l JOIN habits h ON h.id = l.habit_id",
        f"SELECT h.name, l.local_date FROM habit_logs l JOIN habits h ON h.id = l.habit_id "
        "JOIN xp_log x ON x.mark_id = l.id AND x.source = 'habit' AND x.source_id = l.habit_id "
        f"AND x.amount > 0 AND {bog('x.created_at')} = l.local_date"),
    "proyectos vivos": (
        "SELECT name, description, status, color, category, vault_note_path FROM projects",
        "SELECT name, description, status, color, category, vault_note_path FROM projects "
        "WHERE status <> 'closed'"),
    "tareas": (
        "SELECT t.title, t.description, t.category, t.priority, p.name, t.due_date, t.xp_reward, t.status, "
        f"{utc('t.completed_at')}, {day('t.completed_at')}, {utc('t.remind_at')}, t.tags, "
        f"t.vault_note_path, {utc('t.created_at')} FROM tasks t LEFT JOIN projects p ON p.id = t.project_id",
        "SELECT t.title, t.description, t.category, t.priority, p.name, t.due_date, t.xp_reward, t.status, "
        f"{u2('t.completed_at')}, t.completed_on, {u2('t.remind_at')}, t.tags, "
        f"t.vault_note_path, {u2('t.created_at')} FROM tasks t LEFT JOIN projects p ON p.id = t.project_id"),
    "orden del tablero": (
        "SELECT status, title, ROW_NUMBER() OVER (PARTITION BY status ORDER BY position, "
        "CASE priority WHEN 'high' THEN 0 WHEN 'low' THEN 2 ELSE 1 END, due_date IS NULL, due_date, id) "
        "FROM tasks",
        "SELECT status, title, ROW_NUMBER() OVER (PARTITION BY status ORDER BY rank, id) FROM tasks"),
    "tareas hechas con su pago": (
        "SELECT title, xp_reward FROM tasks WHERE completed",
        "SELECT t.title, x.amount FROM tasks t JOIN xp_log x ON x.mark_id = t.grant_id "
        "AND x.source = 'task' AND x.source_id = t.id WHERE t.status = 'done'"),
    "listas de las tareas": (
        "SELECT t.title, c.text, c.done, c.position FROM checklist_items c JOIN tasks t ON t.id = c.task_id",) * 2,
    "sesiones de pomodoro": (
        f"SELECT t.title, work_minutes, s.completed, {utc('started_at')}, {utc('finished_at')}, "
        f"{day('finished_at')}, s.project_id IS NULL "
        "FROM pomodoro_sessions s LEFT JOIN tasks t ON t.id = s.task_id",
        f"SELECT t.title, work_minutes, s.completed, {u2('started_at')}, {u2('finished_at')}, "
        "local_date, s.project_id IS NULL "
        "FROM pomodoro_sessions s LEFT JOIN tasks t ON t.id = s.task_id"),
    "minutos por proyecto": (
        "SELECT COUNT(*), SUM(work_minutes * completed) FROM pomodoro_sessions "
        "WHERE project_id IS NOT NULL GROUP BY project_id",
        "SELECT COUNT(*), SUM(s.work_minutes * s.completed) FROM pomodoro_sessions s "
        "JOIN projects p ON p.id = s.project_id GROUP BY p.id"),
    "sesiones completadas con su pago": (
        "SELECT x.amount, s.work_minutes FROM pomodoro_sessions s JOIN xp_log x "
        "ON x.source = 'pomodoro' AND x.source_id = s.id",
        "SELECT x.amount, s.work_minutes FROM pomodoro_sessions s JOIN xp_log x "
        "ON x.source = 'pomodoro' AND x.source_id = s.id AND x.mark_id = s.id"),
    "diario (sin las vacías)": (
        f"SELECT entry_date, content, tags, {utc('updated_at')} FROM diary_entries "
        "WHERE trim(content, ' ' || char(9, 10, 13)) <> ''",
        f"SELECT local_date, content, tags, {u2('updated_at')} FROM diary_entries WHERE written = 1"),
    "check-ins": (f"SELECT checkin_date, energy, mood, note, {utc('created_at')} FROM daily_checkins",
                  f"SELECT local_date, energy, mood, note, {u2('created_at')} FROM daily_checkins"),
    "misiones cobradas": (
        "SELECT amount FROM xp_log WHERE source = 'quest'",
        "SELECT x.amount FROM quest_claims c JOIN xp_log x "
        "ON x.mark_id = 'quest:' || c.template_key || ':' || c.period_key AND x.source_id = c.template_key"),
    "logros": (f"SELECT key, name, {utc('unlocked_at')} FROM achievements",
               f"SELECT key, name, {u2('unlocked_at')} FROM achievements"),
    "ejercicios": (
        "SELECT e.name, p.name, e.notes, e.mastery_reps, e.archived, CASE g.name WHEN 'Pierna' THEN 'legs' "
        "WHEN 'Espalda' THEN 'back' WHEN 'Pecho' THEN 'chest' WHEN 'Hombro' THEN 'shoulders' "
        "WHEN 'Brazo' THEN 'arms' WHEN 'Core' THEN 'core' END FROM exercises e "
        "LEFT JOIN exercises p ON p.id = e.progresses_from_id LEFT JOIN muscle_groups g ON g.id = e.muscle_group_id",
        "SELECT e.name, p.name, e.notes, e.mastery_reps, e.archived, e.muscle_group FROM exercises e "
        "LEFT JOIN exercises p ON p.id = e.progresses_from_id"),
    "medidas": ("SELECT kind, measured_on, value_milli, note FROM body_metrics",) * 2,
    "partidas": ("SELECT name, kind, color, archived FROM ledger_categories",) * 2,
    "cercos": (
        "SELECT c.name, b.month_key, b.amount_minor FROM category_budgets b "
        "JOIN ledger_categories c ON c.id = b.category_id",
        "SELECT c.name, b.month, b.amount_minor FROM ledger_budgets b "
        "JOIN ledger_categories c ON c.id = b.category_id"),
    "asientos, en orden": (
        "SELECT ROW_NUMBER() OVER (ORDER BY e.occurred_on, e.id), e.kind, a.name, b.name, c.name, g.name, "
        f"e.amount_minor, e.occurred_on, e.concept, {utc('e.created_at')} FROM ledger_entries e "
        "JOIN accounts a ON a.id = e.account_id LEFT JOIN accounts b ON b.id = e.counter_account_id "
        "LEFT JOIN ledger_categories c ON c.id = e.category_id LEFT JOIN savings_goals g ON g.id = e.goal_id",
        "SELECT ROW_NUMBER() OVER (ORDER BY e.local_date, e.id), e.kind, a.name, b.name, c.name, g.name, "
        f"e.amount_minor, e.local_date, e.concept, {u2('e.created_at')} FROM ledger_entries e "
        "JOIN ledger_accounts a ON a.id = e.account_id LEFT JOIN ledger_accounts b ON b.id = e.counter_account_id "
        "LEFT JOIN ledger_categories c ON c.id = e.category_id LEFT JOIN ledger_goals g ON g.id = e.goal_id"),
    "saldo de cada arca": tuple(
        f"SELECT a.name, a.kind, a.archived, a.opening_minor + COALESCE((SELECT SUM(CASE "
        "WHEN e.counter_account_id = a.id THEN e.amount_minor WHEN e.kind = 'income' THEN e.amount_minor "
        "ELSE -e.amount_minor END) FROM ledger_entries e WHERE a.id IN (e.account_id, e.counter_account_id)), 0) "
        f"FROM {t} a" for t in ("accounts", "ledger_accounts")),
    "gasto e ingreso por mes": tuple(
        f"SELECT substr({d}, 1, 7), kind, SUM(amount_minor) FROM ledger_entries GROUP BY 1, 2"
        for d in ("occurred_on", "local_date")),
    "reliquias": tuple(
        "SELECT g.name, g.target_minor, a.name, g.deadline, g.archived, g.achieved_at IS NULL, "
        "(SELECT SUM(amount_minor) FROM ledger_entries e WHERE e.goal_id = g.id) "
        f"FROM {g} g JOIN {a} a ON a.id = g.account_id"
        for g, a in (("savings_goals", "accounts"), ("ledger_goals", "ledger_accounts"))),
}


def compare(v1: sqlite3.Connection, v2: sqlite3.Connection) -> list[str]:
    bad = []
    for name, (q1, q2) in CHECKS.items():
        a, b = Counter(v1.execute(q1).fetchall()), Counter(v2.execute(q2).fetchall())
        diff = (a - b).total() + (b - a).total()
        print(f"{'igual' if not diff else 'DIFERENTE':9}  {name}: {a.total()} filas"
              + (f", {diff} no casan" if diff else ""))
        if diff:
            bad.append(name)
    # Lo que la v2 trae de más tiene que ser justo lo que el plan recrea.
    extra = v2.execute("SELECT COUNT(*) FROM projects WHERE status = 'closed'").fetchone()[0]
    lost = v1.execute("SELECT COUNT(DISTINCT project_id) FROM pomodoro_sessions WHERE project_id NOT IN "
                      "(SELECT id FROM projects)").fetchone()[0]
    closed = v1.execute("SELECT COUNT(*) FROM projects WHERE status = 'closed'").fetchone()[0]
    if extra != lost + closed:
        bad.append("proyectos recreados")
    if v2.execute("PRAGMA foreign_key_check").fetchall():
        bad.append("llaves foráneas")
    print(f"proyectos recreados: {extra - closed} de {lost}")
    return bad


def get(base: str, path: str, token: str | None = None):
    headers = {"User-Agent": "grimoire-migration-check"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    with urllib.request.urlopen(urllib.request.Request(base.rstrip("/") + path, headers=headers), timeout=60) as r:
        return json.load(r)


def pick(rows, *keys):
    return sorted(json.dumps([r.get(k) for k in keys], ensure_ascii=False) for r in rows)


def compare_api(one: str, two: str, token: str, claims: int) -> list[str]:
    bad = []

    def check(name, a, b):
        same = a == b
        print(f"{'igual' if same else 'DIFERENTE':9}  API, {name}")
        if not same:
            bad.append(f"API, {name}")
            if isinstance(a, dict):
                print("           campos:", [k for k in a if a[k] != b.get(k)])

    fields = ("name", "xp", "level", "title", "lives", "xp_into_level", "xp_span")
    a, b = get(one, "/user"), get(two, "/user", token)
    check("usuario y nivel", {k: a[k] for k in fields}, {k: b[k] for k in fields})

    h1 = get(one, "/habits?include_archived=true")
    h2 = [get(two, f"/habits/{h['id']}", token) for h in get(two, "/habits?include_archived=true", token)]
    # `completion_rate` no se compara: la v1 usa todo el historial y la v2, 90 días
    # (caracterizacion-v1.md, fila 10).
    for f in ("streak", "best_streak", "total_xp", "done_today"):
        check(f"hábitos: {f}", pick(h1, "name", f), pick(h2, "name", f))

    month = max((e["occurred_on"][:7] for e in get(one, "/ledger/entries?limit=1000")), default=None)
    check("saldos", pick(get(one, "/ledger/accounts"), "name", "balance_minor"),
          pick(get(two, "/ledger", token)["accounts"], "name", "balance_minor"))
    if month:
        s1, s2 = get(one, f"/ledger/summary?month={month}"), get(two, f"/ledger/months/{month}", token)
        s2 = s2.get("summary", s2)
        keys = [k for k in s1 if k in s2 and not isinstance(s1[k], (list, dict)) and k not in ("month", "currency")]
        print(f"           cifras del mes comparadas: {len(keys)}")
        check("mes del erario", {k: s1[k] for k in keys}, {k: s2[k] for k in keys})
        if not keys:
            bad.append("API, mes del erario sin campos comunes")

    def bars(rows):
        # `introspection` no está portado: la v2 no tiene check-ins en la API
        rows = [{**r, "progress": round(r["progress"] or 0, 3), "unlocked": bool(r["unlocked_at"])}
                for r in rows if r["key"] != "introspection"]
        return pick(rows, "key", "unlocked"), {r["key"]: r["progress"] for r in rows}
    (u1, p1), (n2, p2) = bars(get(one, "/achievements")), bars(get(two, "/achievements", token))
    p1["quest_devotee"] = min(1.0, claims / 10)  # la v1 purgó los reclamos (decisión 3)
    check("logros desbloqueados", u1, n2)
    check("progreso de los logros", p1, p2)
    return bad


def open_v2(path: Path) -> sqlite3.Connection:
    if path.suffix != ".sql":
        return sqlite3.connect(path.resolve().as_uri() + "?mode=ro", uri=True)
    db = sqlite3.connect(":memory:")
    db.executescript(path.read_text(encoding="utf-8"))
    return db


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    p = argparse.ArgumentParser()
    p.add_argument("v1", type=Path)
    p.add_argument("v2", type=Path)
    p.add_argument("--api", nargs=3, metavar=("URL_V1", "URL_V2", "ARCHIVO_TOKEN"))
    a = p.parse_args()
    v1 = sqlite3.connect(a.v1.resolve().as_uri() + "?mode=ro", uri=True)
    bad = compare(v1, open_v2(a.v2))
    if a.api:
        bad += compare_api(a.api[0], a.api[1], Path(a.api[2]).read_text().strip(),
                           v1.execute("SELECT COUNT(*) FROM xp_log WHERE source = 'quest'").fetchone()[0])
    print("DIFERENCIAS: " + "; ".join(bad) if bad else "sin diferencias")
    sys.exit(bool(bad))


if __name__ == "__main__":
    main()

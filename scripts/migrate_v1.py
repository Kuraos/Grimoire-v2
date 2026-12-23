"""Convierte una copia de la base de la v1 en SQL para una D1 nueva (fase-4.md, 4.1; ADR 0006).

Lee en solo lectura, genera el SQL, lo carga en memoria sobre las migraciones del repo y solo
entonces lo escribe, siempre fuera del repo. Se detiene ante cualquier caso que el plan no cubra.
Imprime conteos, nunca textos ni montos. La misma entrada da el mismo SQL.

Uso: python -I scripts/migrate_v1.py V1.db SALIDA.sql --projects-from RESPALDO.db
         --quests-from RESPALDO.db [--today AAAA-MM-DD]
"""
import argparse
import hashlib
import re
import sqlite3
import sys
import uuid
from datetime import date, datetime, timedelta
from math import isqrt
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MIGRATIONS = ROOT / "api" / "migrations"
USER_ID = "00000000-0000-7000-8000-000000000001"
BOGOTA = timedelta(hours=-5)  # sin horario de verano
MATCH_S = 1.0  # tolerancia entre una marca y su pago; en los datos reales, 0,018 s como máximo
DIGITS = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
MUSCLES = {"Pierna": "legs", "Espalda": "back", "Pecho": "chest", "Hombro": "shoulders",
           "Brazo": "arms", "Core": "core"}
SOURCES = {"habit", "task", "pomodoro", "diary", "checkin", "ledger_day", "quest"}
# Vacías en la v1 real: si aparecen filas, falta escribir su conversión.
MUST_BE_EMPTY = ("calendar_events", "training_sessions", "training_sets", "strength_goals",
                 "weekly_reviews", "ledger_month_reviews")


def stop(why: str):
    raise SystemExit(f"DETENIDO: {why}")


def to_utc(raw: str) -> datetime:
    """Decisión 1: sin microsegundos lo puso `CURRENT_TIMESTAMP` (UTC); con ellos, la app (Bogotá)."""
    if re.fullmatch(r"\d{4}-\d\d-\d\d \d\d:\d\d:\d\d", raw):
        return datetime.fromisoformat(raw)
    if re.fullmatch(r"\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d{6}", raw):
        return datetime.fromisoformat(raw) - BOGOTA
    stop(f"formato de fecha desconocido ({re.sub(r'[0-9]', '9', raw)})")


def ms(t: datetime | None) -> str | None:
    """Como `now_utc()` del worker."""
    return t and t.isoformat(timespec="milliseconds") + "Z"


def secs(t: datetime | None) -> str | None:
    """Como guarda el worker las sesiones y los recordatorios."""
    return t and t.isoformat(timespec="seconds") + "Z"


def local(t: datetime) -> str:
    return (t + BOGOTA).date().isoformat()


def new_id(table: str, old: int, at: datetime) -> str:
    """UUID v7 repetible. El id viejo va tras el instante: a igual milisegundo se conserva su orden."""
    stamp = (at - datetime(1970, 1, 1)) // timedelta(milliseconds=1)
    rand = int.from_bytes(hashlib.sha256(f"grimoire-v1:{table}:{old}".encode()).digest()[:8], "big")
    return str(uuid.UUID(int=stamp << 80 | 7 << 76 | (old & 0xFFF) << 64 | 2 << 62
                         | rand & ((1 << 62) - 1)))


def exercise_id(name: str) -> str:
    """El mismo v5 de `training::exercise_id`."""
    return str(uuid.uuid5(uuid.NAMESPACE_URL, f"urn:grimoire:exercise:{name.strip().lower()}"))


def rank(i: int) -> str:
    """Claves crecientes de dos dígitos que nunca terminan en `0` (ADR 0006)."""
    if i >= 61 * 61:
        stop("demasiadas tareas en una columna para dos dígitos")
    return DIGITS[1 + i // 61] + DIGITS[1 + i % 61]


def lit(v) -> str:
    if v is None:
        return "NULL"
    if isinstance(v, int):
        return str(int(v))
    if isinstance(v, str) and "\0" not in v:
        return "'" + v.replace("'", "''") + "'"
    stop(f"valor de tipo inesperado ({type(v).__name__})")


def open_ro(path: Path) -> sqlite3.Connection:
    db = sqlite3.connect(path.resolve().as_uri() + "?mode=ro", uri=True)
    db.row_factory = sqlite3.Row
    return db


def match_nearest(marks: dict, grants: list, tolerance=MATCH_S) -> dict:
    """{pago: marca}, por pares del más cercano al más lejano; cada uno se usa una vez.

    `marks`: id → (clave, instante). `grants`: (id, clave, instante).
    """
    pairs = sorted((abs((at - m_at).total_seconds()), g, m)
                   for g, key, at in grants for m, (m_key, m_at) in marks.items() if key == m_key)
    out: dict = {}
    for gap, g, m in pairs:
        if gap <= tolerance and g not in out and m not in out.values():
            out[g] = m
    return out


class Migration:
    def __init__(self, v1, projects_db, quests_db, today: date):
        self.v1, self.projects_db, self.quests_db, self.today = v1, projects_db, quests_db, today
        self.sql: list[str] = []

    def rows(self, table: str) -> list[sqlite3.Row]:
        return self.v1.execute(f"SELECT * FROM {table} ORDER BY id").fetchall()

    def count(self, sql: str) -> int:
        return self.v1.execute(f"SELECT COUNT(*) FROM {sql}").fetchone()[0]

    def insert(self, table: str, **cols) -> None:
        self.sql.append(f"INSERT INTO {table} ({', '.join(cols)}) "
                        f"VALUES ({', '.join(map(lit, cols.values()))});")

    def ids(self, table: str, rows, at="created_at") -> dict[int, str]:
        return {r["id"]: new_id(table, r["id"], to_utc(r[at])) for r in rows}

    # ---------- comprobaciones previas ----------

    def check(self) -> None:
        for t in MUST_BE_EMPTY:
            if self.count(t):
                stop(f"{t} tiene filas y el plan la suponía vacía")
        for what, sql in {
            "arcas que no son COP": "accounts WHERE currency <> 'COP'",
            "asientos con nota o etiquetas":
                "ledger_entries WHERE trim(coalesce(note,'')) <> '' OR trim(coalesce(tags,'')) <> ''",
            "marcas de hábito con nota": "habit_logs WHERE trim(coalesce(notes,'')) <> ''",
            "sesiones sin fin": "pomodoro_sessions WHERE finished_at IS NULL",
            "reliquias selladas": "savings_goals WHERE achieved_at IS NOT NULL",
            "tareas con estado y completada distintos": "tasks WHERE (status = 'done') <> completed "
                                                         "OR completed <> (completed_at IS NOT NULL)",
        }.items():
            if n := self.count(sql):
                stop(f"{what}: {n}")
        if extra := {r["source"] for r in self.rows("xp_log")} - SOURCES:
            stop(f"fuentes de XP sin regla: {sorted(extra)}")
        for t in ("habits", "projects", "habit_categories", "accounts", "ledger_categories"):
            if any(not re.fullmatch("#[0-9a-fA-F]{6}", r["color"]) for r in self.rows(t)):
                stop(f"color que no es #rrggbb en {t}")
        users = self.rows("users")
        if len(users) != 1:
            stop(f"{len(users)} usuarios")
        u = users[0]
        if u["xp"] != sum(r["amount"] for r in self.rows("xp_log")):
            stop("users.xp distinto de la suma de xp_log")
        if u["level"] != max(1, isqrt(max(u["xp"], 0) // 100)):
            stop("el nivel guardado no sale del XP")

    # ---------- conversión ----------

    def run(self) -> str:
        self.check()
        # Si la base ya tiene hábitos, choca con la llave del usuario y no escribe nada más.
        self.sql.append(f"INSERT INTO users (id, created_at) SELECT {lit(USER_ID)}, '' FROM habits LIMIT 1;")
        self.xp = {r["id"]: {"source_id": None, "mark_id": None} for r in self.rows("xp_log")}
        self.grants = {s: [r for r in self.rows("xp_log") if r["source"] == s] for s in SOURCES}
        self.user()
        self.habits()
        self.tasks()
        self.pomodoro()
        self.diary()
        self.checkins()
        self.quests()
        self.training()
        self.ledger()
        self.achievements()
        for r in self.rows("xp_log"):
            at = to_utc(r["earned_at"])
            self.insert("xp_log", id=new_id("xp_log", r["id"], at), source=r["source"],
                        amount=r["amount"], created_at=ms(at), **self.xp[r["id"]])
        return "\n".join(self.sql) + "\n"

    def user(self) -> None:
        u = self.rows("users")[0]
        # En la v1 la fecha significa «evaluado hasta ayer» (ADR 0005).
        seen = u["last_streak_eval"]
        settled = seen and (date.fromisoformat(seen) - timedelta(days=1)).isoformat()
        self.sql.append(f"UPDATE users SET name = {lit(u['name'])}, xp = {lit(u['xp'])}, "
                        f"lives = {lit(u['lives'])}, settled_through = {lit(settled)}, "
                        f"created_at = {lit(ms(to_utc(u['created_at'])))} WHERE id = {lit(USER_ID)};")

    def habits(self) -> None:
        self.sql.append("DELETE FROM habit_categories;")
        cats = self.rows("habit_categories")
        for r, i in zip(cats, self.ids("habit_categories", cats).values()):
            self.insert("habit_categories", id=i, name=r["name"], color=r["color"])
        habits = self.rows("habits")
        ids = self.ids("habits", habits)
        for r in habits:
            self.insert("habits", id=ids[r["id"]], name=r["name"], category=r["category"],
                        frequency=r["frequency"], days=r["days"], target_per_week=r["target_per_week"],
                        xp_reward=r["xp_reward"], color=r["color"], active=r["active"],
                        notes=r["notes"], tags=r["tags"], created_at=ms(to_utc(r["created_at"])))
        logs = self.rows("habit_logs")
        log_ids = self.ids("habit_logs", logs, "completed_at")
        for r in logs:
            at = to_utc(r["completed_at"])
            self.insert("habit_logs", id=log_ids[r["id"]], habit_id=ids[r["habit_id"]],
                        local_date=local(at), completed_at=ms(at))
        for g in self.grants["habit"]:
            self.xp[g["id"]]["source_id"] = ids.get(g["source_id"])
        matched = match_nearest(
            {r["id"]: (r["habit_id"], to_utc(r["completed_at"])) for r in logs},
            [(g["id"], g["source_id"], to_utc(g["earned_at"]))
             for g in self.grants["habit"] if g["amount"] > 0])
        for g, log in matched.items():
            self.xp[g]["mark_id"] = log_ids[log]
        print(f"marcas con su pago: {len(matched)} de {len(logs)}")

    def tasks(self) -> None:
        projects = self.rows("projects")
        self.project_ids = self.ids("projects", projects)
        lost = [i for (i,) in self.v1.execute(
            "SELECT DISTINCT project_id FROM pomodoro_sessions WHERE project_id NOT IN "
            "(SELECT id FROM projects) ORDER BY 1")]
        for i in lost:
            r = self.projects_db.execute("SELECT * FROM projects WHERE id = ?", (i,)).fetchone()
            if r is None:
                stop(f"el proyecto borrado {i} no está en el respaldo")
            projects.append({**dict(r), "status": "closed"})  # decisión 5
            self.project_ids[i] = new_id("projects", i, to_utc(r["created_at"]))
        print(f"proyectos recreados: {len(lost)}")
        for r in projects:
            self.insert("projects", id=self.project_ids[r["id"]], name=r["name"],
                        description=r["description"], status=r["status"], color=r["color"],
                        category=r["category"], vault_note_path=dict(r).get("vault_note_path"),
                        created_at=ms(to_utc(r["created_at"])))

        tasks = self.rows("tasks")
        self.task_ids = self.ids("tasks", tasks)
        done = {r["id"]: (r["id"], to_utc(r["completed_at"])) for r in tasks if r["completed"]}
        paid = match_nearest(done, [(g["id"], g["source_id"], to_utc(g["earned_at"]))
                                    for g in self.grants["task"] if g["amount"] > 0])
        grant_of = {}
        for g, task in paid.items():
            grant_of[task] = new_id("task_grant", task, done[task][1])
            self.xp[g]["mark_id"] = grant_of[task]
        for g in self.grants["task"]:
            self.xp[g["id"]]["source_id"] = self.task_ids.get(g["source_id"])
        print(f"tareas hechas con su pago: {len(paid)} de {len(done)}")

        priority = {"high": 0, "medium": 1, "low": 2}
        ordered = sorted(tasks, key=lambda r: (r["position"] or 0, priority.get(r["priority"], 1),
                                               r["due_date"] or "9999", r["id"]))
        column: dict[str, int] = {}
        for r in ordered:
            n = column[r["status"]] = column.get(r["status"], -1) + 1
            at = r["completed_at"] and to_utc(r["completed_at"])
            self.insert("tasks", id=self.task_ids[r["id"]], title=r["title"],
                        description=r["description"], category=r["category"], priority=r["priority"],
                        project_id=self.ref(self.project_ids, r["project_id"]), due_date=r["due_date"],
                        xp_reward=r["xp_reward"], status=r["status"], rank=rank(n),
                        grant_id=grant_of.get(r["id"]), completed_at=ms(at),
                        completed_on=at and local(at),
                        remind_at=secs(r["remind_at"] and to_utc(r["remind_at"])), tags=r["tags"],
                        vault_note_path=r["vault_note_path"], created_at=ms(to_utc(r["created_at"])))
        created = {r["id"]: to_utc(r["created_at"]) for r in tasks}
        for r in self.rows("checklist_items"):
            if r["task_id"] not in created:
                stop("ítem de una tarea que no existe")
            self.insert("checklist_items", id=new_id("checklist_items", r["id"], created[r["task_id"]]),
                        task_id=self.task_ids[r["task_id"]], text=r["text"], done=r["done"],
                        position=r["position"])

    @staticmethod
    def ref(ids: dict[int, str], old: int | None) -> str | None:
        if old is not None and old not in ids:
            stop("referencia a una fila que no existe")
        return ids.get(old)

    def pomodoro(self) -> None:
        rows = self.rows("pomodoro_sessions")
        ids = self.ids("pomodoro_sessions", rows, "started_at")
        for r in rows:
            end = to_utc(r["finished_at"])
            self.insert("pomodoro_sessions", id=ids[r["id"]],
                        task_id=self.ref(self.task_ids, r["task_id"]),
                        project_id=self.ref(self.project_ids, r["project_id"]),
                        work_minutes=r["work_minutes"], completed=r["completed"],
                        started_at=secs(to_utc(r["started_at"])), finished_at=secs(end),
                        local_date=local(end))
        for g in self.grants["pomodoro"]:
            self.xp[g["id"]] = {"source_id": ids.get(g["source_id"]), "mark_id": ids.get(g["source_id"])}

    def diary(self) -> None:
        rows = self.rows("diary_entries")
        written = [r for r in rows if r["content"].strip()]
        ids = self.ids("diary_entries", written, "updated_at")
        for r in written:
            at = to_utc(r["updated_at"])
            self.insert("diary_entries", id=ids[r["id"]], local_date=r["entry_date"],
                        content=r["content"], tags=r["tags"], written=1,
                        save_id=new_id("diary_save", r["id"], at), updated_at=ms(at))
        # Sin `source_id`, primero por el instante y luego por el día: el pago puede ser de una
        # entrada con otra fecha, y la de ese día, estar vacía.
        for g in self.grants["diary"]:
            at = to_utc(g["earned_at"])
            hits = ([r["id"] for r in written if r["id"] == g["source_id"]]
                    or [r["id"] for r in written
                        if abs((to_utc(r["updated_at"]) - at).total_seconds()) <= MATCH_S]
                    or [r["id"] for r in written if r["entry_date"] == local(at)])
            if len(hits) != 1:
                stop(f"pago de diario {g['id']} con {len(hits)} entradas posibles")
            self.xp[g["id"]] = {"source_id": ids[hits[0]], "mark_id": ids[hits[0]]}
        if len({x["mark_id"] for g, x in self.xp.items()
                if g in {r["id"] for r in self.grants["diary"]}}) != len(self.grants["diary"]):
            stop("dos pagos de diario para la misma entrada")
        print(f"entradas de diario: {len(written)}, vacías sin migrar: {len(rows) - len(written)}")

    def checkins(self) -> None:
        for r in self.rows("daily_checkins"):
            at = to_utc(r["created_at"])
            self.insert("daily_checkins", id=new_id("daily_checkins", r["id"], at),
                        local_date=r["checkin_date"], energy=r["energy"], mood=r["mood"],
                        note=r["note"], created_at=ms(at))
        for g in self.grants["checkin"] + self.grants["ledger_day"]:
            self.xp[g["id"]]["source_id"] = local(to_utc(g["earned_at"]))

    def quests(self) -> None:
        """La v1 purga las misiones viejas: los reclamos salen del respaldo (decisión 3)."""
        claimed = {}
        for db in (self.quests_db, self.v1):
            for r in db.execute("SELECT * FROM quests WHERE claimed"):
                claimed[(r["template_key"], r["period_key"])] = r
        paid = set()
        for g in self.grants["quest"]:
            at = to_utc(g["earned_at"])
            hits = [k for k, r in claimed.items()
                    if r["id"] == g["source_id"] and r["xp_reward"] == g["amount"]
                    and abs((to_utc(r["claimed_at"]) - at).total_seconds()) <= MATCH_S]
            if len(hits) != 1:
                stop(f"pago de misión {g['id']} con {len(hits)} reclamos posibles")
            paid.add(hits[0])
            self.xp[g["id"]] = {"source_id": hits[0][0], "mark_id": "quest:" + ":".join(hits[0])}
        if len(paid) != len(claimed) or len(paid) != len(self.grants["quest"]):
            stop("reclamos y pagos de misiones no casan uno a uno")
        for (key, period), r in sorted(claimed.items()):
            self.insert("quest_claims", template_key=key, period_key=period,
                        claimed_at=ms(to_utc(r["claimed_at"])))
        self.claims = len(claimed)

    def training(self) -> None:
        groups = {r["id"]: MUSCLES.get(r["name"]) for r in self.rows("muscle_groups")}
        if None in groups.values():
            stop("grupo muscular sin clave en la v2")
        pending = {r["id"]: r for r in self.rows("exercises")}
        ids = {i: exercise_id(r["name"]) for i, r in pending.items()}
        while pending:  # la variante anterior primero, por la llave foránea
            ready = [r for r in pending.values() if r["progresses_from_id"] not in pending]
            if not ready:
                stop("progresión circular entre ejercicios")
            for r in ready:
                del pending[r["id"]]
                self.insert("exercises", id=ids[r["id"]], name=r["name"],
                            muscle_group=self.ref(groups, r["muscle_group_id"]), archived=r["archived"],
                            progresses_from_id=self.ref(ids, r["progresses_from_id"]), notes=r["notes"],
                            mastery_reps=r["mastery_reps"], created_at=ms(to_utc(r["created_at"])))
        for r in self.rows("body_metrics"):
            at = to_utc(r["created_at"])
            self.insert("body_metrics", id=new_id("body_metrics", r["id"], at), kind=r["kind"],
                        measured_on=r["measured_on"], value_milli=r["value_milli"], note=r["note"],
                        created_at=ms(at))

    def ledger(self) -> None:
        self.sql += ["DELETE FROM ledger_categories;", "DELETE FROM ledger_accounts;"]
        accounts, cats = self.rows("accounts"), self.rows("ledger_categories")
        goals, entries = self.rows("savings_goals"), self.rows("ledger_entries")
        acc, cat = self.ids("accounts", accounts), self.ids("ledger_categories", cats)
        goal, entry = self.ids("savings_goals", goals), self.ids("ledger_entries", entries)
        for r in accounts:
            self.insert("ledger_accounts", id=acc[r["id"]], name=r["name"], kind=r["kind"],
                        opening_minor=r["opening_minor"], color=r["color"], archived=r["archived"],
                        created_at=ms(to_utc(r["created_at"])))
        for r in cats:
            self.insert("ledger_categories", id=cat[r["id"]], name=r["name"],
                        name_key=r["name"].strip().lower(), kind=r["kind"], color=r["color"],
                        archived=r["archived"], created_at=ms(to_utc(r["created_at"])))
        for r in self.rows("category_budgets"):
            self.insert("ledger_budgets", category_id=self.ref(cat, r["category_id"]),
                        month=r["month_key"], amount_minor=r["amount_minor"])
        for r in goals:
            self.insert("ledger_goals", id=goal[r["id"]], name=r["name"],
                        target_minor=r["target_minor"], account_id=self.ref(acc, r["account_id"]),
                        deadline=r["deadline"], achieved_at=None, archived=r["archived"],
                        created_at=ms(to_utc(r["created_at"])))
        if list(entry.values()) != sorted(entry.values()):
            stop("los ids nuevos de los asientos no conservan el orden de la v1")
        for r in entries:
            self.insert("ledger_entries", id=entry[r["id"]], kind=r["kind"],
                        account_id=self.ref(acc, r["account_id"]),
                        counter_account_id=self.ref(acc, r["counter_account_id"]),
                        category_id=self.ref(cat, r["category_id"]),
                        goal_id=self.ref(goal, r["goal_id"]), amount_minor=r["amount_minor"],
                        local_date=r["occurred_on"], concept=r["concept"],
                        created_at=ms(to_utc(r["created_at"])))

    def achievements(self) -> None:
        unlocked = {r["key"]: r["unlocked_at"] for r in self.rows("achievements") if r["unlocked"]}
        for key, at in unlocked.items():
            if at is None:
                stop(f"logro {key} desbloqueado sin fecha")
            self.sql.append(f"UPDATE achievements SET unlocked_at = {lit(ms(to_utc(at)))} "
                            f"WHERE key = {lit(key)};")
        # ponytail: la racha se acota por arriba, no se calcula. Con 14 días sin marcas es 0 en toda
        # cadencia; con marcas recientes, no pasa del total. Si eso alcanza un logro, se detiene.
        last = max((local(to_utc(r["completed_at"])) for r in self.rows("habit_logs")), default="")
        recent = last >= (self.today - timedelta(days=14)).isoformat()
        streak = self.v1.execute("SELECT COALESCE(MAX(n), 0) FROM (SELECT COUNT(*) n FROM habit_logs "
                                 "GROUP BY habit_id)").fetchone()[0] if recent else 0
        level = self.rows("users")[0]["level"]
        reached = {
            "first_blood": self.count("habit_logs") >= 1,
            "iron_constancy": streak >= 7, "iron_month": streak >= 30,
            "streak_60": streak >= 60, "streak_centurion": streak >= 100,
            "focus_centurion": (pomodoros := self.count("pomodoro_sessions WHERE completed")) >= 100,
            "focus_legend": pomodoros >= 250,
            "ascension": level >= 5, "contemplator": level >= 10,
            "archon": level >= 15, "ether_being": level >= 20,
            "archivist": (diary := self.count("diary_entries WHERE trim(content) <> ''")) >= 30,
            "diary_century": diary >= 100,
            "task_centurion": self.count("tasks WHERE completed") >= 100,
            "polymath": self.count("(SELECT DISTINCT category FROM habits WHERE active)") >= 4,
            "quest_devotee": self.claims >= 10,
            "first_entry": (days := len(self.grants["ledger_day"])) >= 1,
            "ledger_30": days >= 30, "ledger_180": days >= 180,
        }
        if missing := sorted(k for k, ok in reached.items() if ok and k not in unlocked):
            stop(f"logros alcanzados sin desbloquear en la v1: {missing}")


def load(sql: str, migrations: Path = MIGRATIONS) -> sqlite3.Connection:
    """Carga el SQL sobre las migraciones, con las llaves foráneas y los CHECK activos."""
    db = sqlite3.connect(":memory:")
    db.execute("PRAGMA foreign_keys = ON")
    for f in sorted(migrations.glob("*.sql")):
        db.executescript(f.read_text(encoding="utf-8"))
    db.executescript(sql)
    if db.execute("PRAGMA foreign_key_check").fetchall():
        stop("llaves foráneas rotas en la base migrada")
    if db.execute("SELECT xp <> (SELECT SUM(amount) FROM xp_log) FROM users").fetchall() != [(0,)]:
        stop("users.xp distinto de la suma de xp_log en la base migrada")
    return db


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    p = argparse.ArgumentParser()
    p.add_argument("v1", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--projects-from", type=Path, required=True)
    p.add_argument("--quests-from", type=Path, required=True)
    p.add_argument("--today", type=date.fromisoformat, default=date.today())
    a = p.parse_args()
    if a.out.resolve().is_relative_to(ROOT):
        stop("la salida trae datos personales: tiene que ir fuera del repo")
    sql = Migration(open_ro(a.v1), open_ro(a.projects_from), open_ro(a.quests_from), a.today).run()
    db = load(sql)
    for (t,) in db.execute("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name").fetchall():
        print(f"{t}: {db.execute(f'SELECT COUNT(*) FROM {t}').fetchone()[0]}")
    a.out.write_text(sql, encoding="utf-8", newline="\n")
    print(f"escrito: {a.out} ({len(sql.encode())} bytes)")


if __name__ == "__main__":
    main()

"""Seed sintético para medir las lecturas de Erario (fase-5-erario.md, 5.8.4). Montos inventados.

Tres años hasta ayer: ~5 600 asientos (2 a 8 al día), 4 arcas, las 8 partidas sembradas por la 0014,
cercos con cambios, 3 reliquias (2 selladas) y un cierre por mes. Una fila de `xp_log` por día de
libro, sin sumarla al usuario: solo se mide la lectura.

Los días se generan de ayer hacia atrás: con BENCH_YEARS=6 los tres últimos años son los mismos, y lo
que cambie en una medida es por el historial.

Solo en local, y en una base aparte: son ~35 000 filas escritas con sus índices, el límite de 100 000
al día es de la cuenta y bloquea producción, y los cercos y cierres se mezclarían con los propios.

Uso: python -I scripts/bench_seed_ledger.py seed_ledger.sql
     npx wrangler d1 migrations apply grimoire --local --persist-to <carpeta>
     npx wrangler d1 execute grimoire --local --persist-to <carpeta> --file seed_ledger.sql
     npx wrangler dev --persist-to <carpeta>
"""
import os
import random
import sys
import uuid
from datetime import date, datetime, timedelta, timezone

TODAY = date.fromisoformat(os.environ.get("BENCH_HOY", "2026-12-22"))
YEARS = int(os.environ.get("BENCH_YEARS", "3"))
YESTERDAY = TODAY - timedelta(days=1)
START = TODAY - timedelta(days=YEARS * 365)
rng = random.Random(20261222)


def uuid7(day: date, n: int) -> str:
    """UUID v7 con el instante del asiento (17:00 Z + n ms): ordena como la fecha."""
    ms = int(datetime(day.year, day.month, day.day, 17, tzinfo=timezone.utc).timestamp() * 1000) + n
    rand = rng.getrandbits(74)
    value = (ms << 80) | (0x7 << 76) | ((rand >> 62) << 64) | (0b10 << 62) | (rand & ((1 << 62) - 1))
    return str(uuid.UUID(int=value))


def seeded(suffix: str) -> str:
    return f"00000000-0000-7000-8000-00000000{suffix}"


def sql(v) -> str:
    return "NULL" if v is None else str(v) if isinstance(v, int) else f"'{v}'"


def insert(table: str, columns: str, rows: list[tuple]) -> None:
    # D1 limita el tamaño de cada sentencia: INSERT multifila en bloques
    for i in range(0, len(rows), 200):
        values = ",".join("(" + ", ".join(map(sql, r)) + ")" for r in rows[i:i + 200])
        out.append(f"INSERT INTO {table} ({columns}) VALUES {values};")


out: list[str] = []
CASH, INCOME = seeded("a001"), seeded("e008")
EXPENSES = [seeded(f"e00{i}") for i in range(1, 8)]
BANK, CARD, SAVINGS = (uuid7(TODAY, i) for i in range(3))
RELICS = [uuid7(TODAY, 10 + i) for i in range(3)]
stamp = f"{START}T05:00:00Z"

insert("ledger_accounts", "id, name, kind, opening_minor, color, created_at", [
    (BANK, "Bench banco", "bank", 2_000_000, "#6f93e0", stamp),
    (CARD, "Bench tarjeta", "debt", 0, "#cf7ba6", stamp),
    (SAVINGS, "Bench ahorro", "savings", 500_000, "#a98bf0", stamp),
])
insert("ledger_goals", "id, name, target_minor, account_id, deadline, achieved_at, created_at", [
    (RELICS[0], "Bench sable", 600_000, SAVINGS, None, f"{TODAY - timedelta(days=200)}T17:00:00Z", stamp),
    (RELICS[1], "Bench telescopio", 900_000, SAVINGS, None, f"{TODAY - timedelta(days=90)}T17:00:00Z", stamp),
    (RELICS[2], "Bench viaje", 90_000_000, SAVINGS, "2027-12-31", None, stamp),
])

entries, days, months = [], [], []
n = 100
day = YESTERDAY
while day >= START:
    if not months or months[-1] != day.strftime("%Y-%m"):
        months.append(day.strftime("%Y-%m"))
    todays = [
        ("expense", rng.choice((CASH, BANK, BANK, CARD)), None,
         rng.choice(EXPENSES) if rng.random() < 0.9 else None, None,
         rng.randint(20, 900) * 100, "Bench gasto")
        for _ in range(rng.randint(2, 8))
    ]
    if day.day in (1, 15):
        todays.append(("income", BANK, None, INCOME, None, 1_500_000, "Bench ingreso"))
        todays.append(("transfer", BANK, SAVINGS, None, rng.choice(RELICS), 150_000, "Bench aporte"))
        todays.append(("transfer", BANK, CARD, None, None, 400_000, "Bench pago"))
    for kind, account, counter, category, goal, amount, concept in todays:
        n += 1
        entries.append((uuid7(day, n % 1000), kind, account, counter, category, goal, amount,
                        day.isoformat(), concept, f"{day}T17:00:00Z"))
    days.append((uuid7(day, 0), "ledger_day", day.isoformat(), 5, f"{day}T17:00:00Z"))
    day -= timedelta(days=1)

insert("ledger_entries", "id, kind, account_id, counter_account_id, category_id, goal_id, "
       "amount_minor, local_date, concept, created_at", entries)
insert("xp_log", "id, source, source_id, amount, created_at", days)

# el cerco de cada partida cambia cada cuatro meses
budgets = [(c, m, rng.randint(1, 8) * 100_000) for m in months[::4] for c in EXPENSES]
insert("ledger_budgets", "category_id, month, amount_minor", budgets)
closed = [m for m in months if m != TODAY.strftime("%Y-%m")]
insert("ledger_month_reviews", "id, month, what_worked, rating, budget_total_minor, spent_minor, "
       "unclassified_count, created_at, updated_at",
       [(str(uuid.UUID(int=rng.getrandbits(128), version=4)), m, "Bench cierre", 4, 2_000_000,
         1_500_000, 3, stamp, stamp) for m in closed])

open(sys.argv[1], "w", encoding="utf-8", newline="\n").write("\n".join(out) + "\n")
print(f"asientos: {len(entries)}  días: {len(days)}  cercos: {len(budgets)}  cierres: {len(closed)}  "
      f"sentencias: {len(out)}  rango: {START} .. {YESTERDAY}")

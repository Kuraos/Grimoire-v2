"""Seed sintético para medir las lecturas de Entrenamiento (fase-5-entrenamiento.md, 5.7.4). Sin datos reales.

Tres años hasta ayer: ~450 sesiones (60 % fuerza con ~33 series, el resto HEMA y cardio), ~9 000
series, 300 medidas de peso, 14 ejercicios `Bench …` (dos cadenas de progresión con dominio, para
que la pista lea series) y 5 metas (3 selladas). Ids de sesión UUID v7 con la fecha de la sesión;
de ejercicio, el v5 de su nombre (`training::exercise_id`). Nada otorga XP: solo se mide la lectura.

Solo en la D1 local: el límite de 100 000 filas escritas al día es de la cuenta y bloquea
producción.

Uso: python -I scripts/bench_seed_training.py seed_training.sql
     npx wrangler d1 execute grimoire --local --file seed_training.sql
Limpiar (las series se van con su sesión), una sentencia por comando:
     npx wrangler d1 execute grimoire --local --command "DELETE FROM training_sessions WHERE name LIKE 'Bench %'"
     npx wrangler d1 execute grimoire --local --command "DELETE FROM strength_goals WHERE exercise_id IN (SELECT id FROM exercises WHERE name LIKE 'Bench %')"
     npx wrangler d1 execute grimoire --local --command "DELETE FROM exercises WHERE name LIKE 'Bench %' AND progresses_from_id IS NOT NULL"
     npx wrangler d1 execute grimoire --local --command "DELETE FROM exercises WHERE name LIKE 'Bench %'"
     npx wrangler d1 execute grimoire --local --command "DELETE FROM body_metrics WHERE note = 'bench'"
"""
import os
import random
import sys
import uuid
from datetime import date, datetime, timedelta, timezone

# BENCH_HOY=YYYY-MM-DD lleva el seed al día de la medición; sin ella, el de la 5.7.4
TODAY = date.fromisoformat(os.environ.get('BENCH_HOY', '2026-12-22'))
YESTERDAY = TODAY - timedelta(days=1)
START = YESTERDAY - timedelta(days=3 * 365)
rng = random.Random(20261222)


def exercise_id(name: str) -> str:
    return str(uuid.uuid5(uuid.NAMESPACE_URL, f"urn:grimoire:exercise:{name.strip().lower()}"))


def uuid7(day: date, n: int) -> str:
    """UUID v7 con el instante de la sesión (17:00 Z + n ms): ordena como la fecha."""
    ms = int(datetime(day.year, day.month, day.day, 17, tzinfo=timezone.utc).timestamp() * 1000) + n
    rand = rng.getrandbits(74)
    value = (ms << 80) | (0x7 << 76) | ((rand >> 62) << 64) | (0b10 << 62) | (rand & ((1 << 62) - 1))
    return str(uuid.UUID(int=value))


def iso(day: date) -> str:
    return day.isoformat()


# (nombre, grupo, antecesor, dominio)
EXERCISES = [
    ("Bench sentadilla", "legs", None, None),
    ("Bench peso muerto", "back", None, None),
    ("Bench press banca", "chest", None, None),
    ("Bench press militar", "shoulders", None, None),
    ("Bench remo", "back", None, None),
    ("Bench curl", "arms", None, None),
    ("Bench zancada", "legs", None, None),
    ("Bench plancha", "core", None, None),
    ("Bench flexión A", "chest", None, 12),
    ("Bench flexión B", "chest", "Bench flexión A", 12),
    ("Bench flexión C", "chest", "Bench flexión B", 12),
    ("Bench dominada A", "back", None, 8),
    ("Bench dominada B", "back", "Bench dominada A", 8),
    ("Bench fondos", "arms", None, None),
]
STRENGTH = [e[0] for e in EXERCISES if e[0] not in ("Bench flexión B", "Bench flexión C", "Bench dominada B")]

out = []
for name, group, parent, mastery in EXERCISES:
    parent_sql = f"'{exercise_id(parent)}'" if parent else "NULL"
    mastery_sql = mastery if mastery else "NULL"
    out.append(
        "INSERT INTO exercises (id, name, muscle_group, progresses_from_id, mastery_reps, created_at) "
        f"VALUES ('{exercise_id(name)}', '{name}', '{group}', {parent_sql}, {mastery_sql}, "
        f"'{iso(START)}T05:00:00Z');"
    )

sessions, sets = [], []
day = START
n = 0
while day <= YESTERDAY:
    # ~3 sesiones por semana: lunes, miércoles y viernes con 95 %; a veces dos el mismo día
    if day.weekday() in (0, 2, 4) and rng.random() < 0.95:
        for _ in range(2 if rng.random() < 0.05 else 1):
            n += 1
            sid = uuid7(day, n)
            r = rng.random()
            kind = "strength" if r < 0.6 else ("hema" if r < 0.8 else "cardio")
            extra = ("NULL", "NULL", "NULL", "NULL")
            if kind == "hema":
                extra = (str(rng.randint(2, 5)), "'Bench técnica'", "NULL", "NULL")
            elif kind == "cardio":
                extra = ("NULL", "NULL", "'run'", str(rng.randint(3000, 12000)))
            sessions.append(
                f"('{sid}', '{kind}', '{iso(day)}', 'Bench {kind}', {rng.randint(1800, 5400)}, "
                f"{extra[0]}, {extra[1]}, {extra[2]}, {extra[3]}, '{iso(day)}T17:00:00Z')"
            )
            if kind == "strength":
                pos = 0
                progress = (day - START).days / (YESTERDAY - START).days
                for name in rng.sample(STRENGTH, 6):
                    for _ in range(rng.randint(4, 7)):
                        if name.startswith("Bench flexión") or name.startswith("Bench dominada") or name == "Bench plancha":
                            reps, weight = rng.randint(5, 13), 0
                        else:
                            reps = rng.randint(3, 12)
                            weight = int((40 + 60 * progress + rng.randint(-5, 5)) * 1000) // 2500 * 2500
                        sets.append(f"('{sid}', {pos}, '{exercise_id(name)}', {reps}, {weight}, NULL)")
                        pos += 1
    day += timedelta(days=1)

# D1 limita el tamaño de cada sentencia: INSERT multifila en bloques
for i in range(0, len(sessions), 200):
    out.append(
        "INSERT INTO training_sessions (id, kind, local_date, name, duration_s, intensity, techniques, "
        "cardio_kind, distance_m, created_at) VALUES " + ",".join(sessions[i:i + 200]) + ";"
    )
for i in range(0, len(sets), 400):
    out.append(
        "INSERT INTO training_sets (session_id, position, exercise_id, reps, weight_g, rpe) VALUES "
        + ",".join(sets[i:i + 400]) + ";"
    )

metrics = []
step = (YESTERDAY - START).days / 300
for i in range(300):
    d = START + timedelta(days=round(i * step))
    value = 82000 - i * 10 + rng.randint(-600, 600)
    metrics.append(f"('{uuid7(d, 900000 + i)}', 'weight', '{iso(d)}', {value}, 'bench', '{iso(d)}T12:00:00Z')")
out.append(
    "INSERT OR IGNORE INTO body_metrics (id, kind, measured_on, value_milli, note, created_at) VALUES "
    + ",".join(metrics) + ";"
)

# (ejercicio, kg, reps, sellada)
GOALS = [
    ("Bench sentadilla", 80, 1, True),
    ("Bench press banca", 70, 5, True),
    ("Bench dominada A", 0, 10, True),
    ("Bench peso muerto", 150, 1, False),
    ("Bench press militar", 120, 1, False),
]
for i, (name, kg, reps, sealed) in enumerate(GOALS):
    achieved = f"'{iso(TODAY - timedelta(days=100 + i))}T17:00:00Z'" if sealed else "NULL"
    out.append(
        "INSERT INTO strength_goals (id, exercise_id, target_weight_g, target_reps, achieved_at, created_at) "
        f"VALUES ('{uuid7(START, 950000 + i)}', '{exercise_id(name)}', {kg * 1000}, {reps}, {achieved}, "
        f"'{iso(START)}T05:00:00Z');"
    )

open(sys.argv[1], "w", encoding="utf-8", newline="\n").write("\n".join(out) + "\n")
print(f"ejercicios: {len(EXERCISES)}  sesiones: {len(sessions)}  series: {len(sets)}  "
      f"medidas: {len(metrics)}  metas: {len(GOALS)}  sentencias: {len(out)}  rango: {START} .. {YESTERDAY}")

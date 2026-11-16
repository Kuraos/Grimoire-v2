# Fase 5.1 — Logros de punta a punta

**Estado: plan aprobado por Johan el 2026-11-16.**

Depende de: el catálogo de logros (`0003_achievements.sql`) y su desbloqueo en el dominio (fase 2),
y los componentes ya portados en la fase 1 (`AchievementCard`, `NextAchievement`, `SectionBand`,
`Sigil`, `PageHeader`).

**Cambio de orden respecto al `ROADMAP.md`:** Johan decidió el 2026-11-16 portar los módulos que
faltan **antes** de la migración (fase 4), empezando por los chicos: Logros → Estadísticas → Ajustes
→ Revisión semanal → Misiones → Calendario → Entrenamiento → Erario. Cada uno tiene su plan. El
`ROADMAP.md` se actualiza en la 5.1.5. Consecuencia: cada módulo crea sus tablas, así que la duda de
la fase 4 sobre las 18 tablas de la v1 sin destino en la v2 se resuelve sola.

Objetivo: la pestaña Logros de la v1 en la v2, con el progreso de cada logro bloqueado calculado en
el servidor. Es de solo lectura: no escribe nada ni pasa por la cola.

Cada tarea es una sesión de agente. Al terminar: verificación de `AGENTS.md` en verde, un commit
por tarea (`fase-5: <tarea>`) y una línea en «Hallazgos» si apareció algo.

---

## Lo que hace la v1

`backend/routers/achievements.py` (166 líneas) y `frontend/src/pages/Achievements.tsx` (140):

- `GET /achievements`: el catálogo con `unlocked`, `unlocked_at` y `progress` ∈ [0, 1]. Un logro
  desbloqueado tiene `progress` 1. Uno bloqueado, `min(1, valor / meta)` según `PROGRESS_METRICS`
  (clave → métrica y meta), o 0 si no tiene métrica.
- Sin métrica a propósito: `total_discipline`, `project_master` y `full_ledger` (son sí o no; media
  barra sería una cifra inventada).
- Las métricas se calculan una vez por carga (`_metrics`), no una por logro.
- `max_streak` es la **racha actual** más alta entre los hábitos activos (`_max_current_streak`), no
  la mejor histórica.
- La página: recuento «N / total desbloqueados» en oro, filtros (Todos, Desbloqueados y una por
  rareza), una `SectionBand` por rareza (legendaria → común) con la rejilla de `AchievementCard`, y
  a la derecha «El más cercano» (`NextAchievement`: el bloqueado con más progreso, si es > 0) sobre
  «El repartimiento» (un punto por logro y rareza).

## Métricas en la v2

| Métrica | Logros | En la v2 |
|---|---|---|
| `habit_logs` (total de marcas) | `first_blood` (1) | `COUNT(*) FROM habit_logs` |
| `max_streak` | `iron_constancy` (7), `iron_month` (30), `streak_60` (60), `streak_centurion` (100) | la racha actual que ya calcula `GET /habits`, máxima entre los activos |
| `habit_categories` (distintas, activos) | `polymath` (4) | `COUNT(DISTINCT category) FROM habits WHERE active = 1` |
| `pomodoros` (completados) | `focus_centurion` (100), `focus_legend` (250) | `COUNT(*) FROM pomodoro_sessions WHERE completed = 1` |
| `level` | `ascension` (5), `contemplator` (10), `archon` (15), `ether_being` (20) | `xp::xp_to_level(users.xp)` |
| `diary_entries` | `archivist` (30), `diary_century` (100) | entradas escritas (`written = 1`) |
| `tasks_done` | `task_centurion` (100) | `COUNT(*) FROM tasks WHERE status = 'done'` |
| `checkin_streak`, `reviews`, `quests_claimed`, `ledger_*`, `months_closed`, `relics`, `training_*`, `strength_goals` | `introspection`, `great_review`, `quest_devotee`, los del erario y los de la palestra | **0** hasta que se porte su módulo |

## Decisiones

1. **Los logros de módulos sin portar se muestran** bloqueados y con progreso 0 (Johan, 2026-11-16).
   Cada módulo portado enciende su métrica en su propio plan.
2. **El progreso es una función pura del dominio** (`achievements::progress(key, &Metrics) -> f64`)
   con la tabla de la v1. El worker solo cuenta.
3. **Los conteos van en un solo `batch`** de D1. `max_streak` reutiliza la función del listado de
   hábitos, sin una consulta por hábito.

## Diferencias permitidas con la v1

| v1 | v2 | Por qué |
|---|---|---|
| `diary_entries` cuenta `content != ""` | cuenta las entradas escritas (`diary::is_written`) | Es la regla con la que la v2 desbloquea `archivist` (`caracterizacion-v1.md`, fila 35); la barra y el desbloqueo no pueden contar distinto. |
| `level` es `users.level` guardado | `xp_to_level(users.xp)` | La v2 no guarda el nivel (`xp::level_progress`). |
| métricas de check-ins, revisiones, misiones, erario y palestra | 0 | Sus módulos no existen todavía. |

---

## 5.1.1 — Casos de la v1

Casos concretos de entrada → salida, sacados de `PROGRESS_METRICS` y `list_achievements` de la v1,
como tabla en este archivo («Hallazgos») y como tests de la 5.1.2:

- Desbloqueado: `progress` 1 sin mirar métricas.
- `polymath` con 3 categorías: 0,75. `iron_constancy` con racha 10: 1 (tope). `first_blood` con 0
  marcas: 0.
- `total_discipline`, `project_master` y `full_ledger`, bloqueados: 0 aunque las métricas tengan valores.
- `focus_legend` con 100 pomodoros: 0,4. `ascension` con nivel 4: 0,8.
- Que las 34 claves del catálogo de la v2 (`0003_achievements.sql`) estén todas en la tabla o en la
  lista de «sin métrica»: un logro nuevo sin decidir rompe un test.

Terminado: la tabla de casos escrita.

## 5.1.2 — Dominio

- `achievements::Metrics` (los contadores de la tabla de arriba, `u32`) y
  `achievements::progress(key: &str, unlocked: bool, m: &Metrics) -> f64`.
- Tests: los de la 5.1.1.

Terminado: `cargo test -p grimoire-domain` en verde, con `fmt` y `clippy`.

## 5.1.3 — Worker

- `GET /achievements` (con token): el catálogo en el orden de la v1 (por `id` allí; aquí, `rowid`, que sigue el orden del `INSERT`
  de `0003`) y, en el mismo `batch`, los
  conteos; `max_streak` con la función del listado de hábitos; nivel con `xp_to_level`. Respuesta:
  `key`, `name`, `description`, `icon`, `tier`, `unlocked`, `unlocked_at`, `progress`.
- Test de `grimoire-worker` contra SQLite (rusqlite) con las consultas de conteo.
- **CPU:** se mide en producción tras el deploy (5.1.5) con el seed de la 0.3 (21 hábitos, ~9 400
  marcas). Si pasa de 10 ms, se para y se anota.

Terminado: verificación de `AGENTS.md` en verde y `curl` local con un token desechable que devuelve
los 34 logros con su progreso.

## 5.1.4 — App

- `app/src/api/achievements.ts`: query `['achievements']`, persistida en disco como las demás
  (`PERSISTED_QUERIES` en `sync.ts`), e invalidada con todo lo demás al vaciar la cola.
- `pages/Achievements.tsx`: port de la página de la v1 con los componentes ya portados. Teléfono:
  una columna, filtros en una fila con scroll horizontal; `lg:`: las dos columnas de la v1.
- Ruta `/logros` (ya está en `NAV`).
- Test de la página con datos de ejemplo: el recuento, el filtro por rareza y «El más cercano».

Terminado: `npm run typecheck && npm test && npm run build`, y capturas en el teléfono (≈393×852)
y la tablet horizontal (≈1280×800) en `docs/capturas/`, mirando que el progreso y el recuento
cuadran con los datos.

## 5.1.5 — Deploy y cierre

- Con el «sí» de Johan: `npm run build` y `wrangler deploy`; CPU de `GET /achievements` medida con
  `wrangler tail`. APK de release recompilada e instalada en el teléfono y la tablet (`install -r`).
- `ROADMAP.md`: el cambio de orden (fase 5 antes que la 4) y la lista de módulos.

Terminado: la pestaña en los tres dispositivos y la CPU anotada.

---

## Hallazgos

- **5.1.1 y 5.1.2** (2026-11-16). Casos de la v1, como tests de `achievements::progress`:

  | Logro | Estado y métricas | `progress` |
  |---|---|---|
  | cualquiera | desbloqueado | 1 |
  | `polymath` | 3 categorías (meta 4) | 0,75 |
  | `iron_constancy` | racha 10 (meta 7) | 1 (tope) |
  | `iron_month` | racha 10 (meta 30) | 1/3 |
  | `focus_legend` | 100 pomodoros (meta 250) | 0,4 |
  | `ascension` | nivel 4 (meta 5) | 0,8 |
  | `first_blood` | 0 marcas / 1 marca | 0 / 1 |
  | `archivist`, `diary_century` | 15 entradas escritas | 0,5 / 0,15 |
  | `task_centurion` | 50 hechas | 0,5 |
  | `total_discipline`, `project_master`, `full_ledger` | métricas altas | 0 (sin métrica) |

  Las 34 claves de `0003` están en `PROGRESS` (15), `NO_METRIC` (3) o `NOT_PORTED` (16); un logro
  nuevo sin decidir rompe `every_catalog_key_is_decided`. Las dos listas son `#[cfg(test)]`: el
  código de producción solo necesita `PROGRESS`, y todo lo que no está ahí da 0.
- **5.1.3** (2026-11-16). `GET /achievements` en `worker/src/achievements.rs`: catálogo (`ORDER BY
  rowid`) y conteos en un `batch`; `max_streak` con `habits::max_current_streak`, que sale de
  extraer de `GET /habits` la carga de hábitos con marcas (`with_marks`, misma ventana y misma
  ampliación del ADR 0007). Así `GET /achievements` hace dos viajes a D1: el `batch` y la carga
  de hábitos (más la ampliación si algún hábito está en el borde). Las marcas de hábitos
  archivados cuentan para `first_blood` (v1: `COUNT(HabitLog.id)` sin filtro); las categorías,
  solo de los activos. En local (D1 de desarrollo): 34 logros, progreso coherente con racha 1 y
  nivel 1, y 401 sin token. Tests: 47 del worker y 100 del dominio.
- **5.1.4** (2026-11-16). `pages/Achievements.tsx` en `/logros`, con la query `['achievements']`
  persistida (`PERSISTED_QUERIES`). `Achievement.id` sale del tipo: el endpoint identifica por
  `key`. `AchievementCard` gana `h-full` en la cara: el `<button>` centraba su contenido y, en una
  fila con una vecina más alta, la rejilla se veía escalonada. Capturas en `docs/capturas/fase-5-logros-*`
  con la D1 local: 2/34, reparto 0/6 · 0/7 · 1/12 · 1/9 y «El más cercano» Ascenso al 20 % (nivel 1,
  meta 5). Tests: 222 de la app (2 nuevos: `byTier` y la página).
- **5.1.5** (2026-11-16). Desplegado con el «sí» de Johan: versión `2aeac274`. Los dos primeros
  `wrangler deploy` fallaron por el apagón del PC: `crates/worker/build/package.json` (salida de
  `worker-build`, no versionada) quedó en 208 bytes nulos; se borró `build/` y se regeneró.
  **CPU** de `GET /achievements` con `wrangler tail`, D1 de producción con el seed del bench (21
  hábitos): 18 ms en frío (en la misma ráfaga `/tasks` 22 y `/pomodoro/today` 23), y en caliente
  10, 4, 3, 4, 4 ms (mediana 4). Cabe en los 10 ms; el pico es de la misma clase que los de la
  fase 0. **Tablet (SM-P620):** release recompilada (`cap sync` + `assembleRelease`, JDK 21),
  huella `e744e9a0…8bf8cc9`, `install -r`: Logros muestra 6/34 (1/6 · 1/7 · 1/12 · 3/9) y «El más
  cercano» Ascenso al 60 % (nivel 3, meta 5). **Pendiente: el teléfono** (no estaba conectado).

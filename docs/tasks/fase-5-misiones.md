# Fase 5.5 — Misiones

**Estado: plan aprobado por Johan el 2026-12-15** (decisiones 1 a 5 con la opción propuesta).

Depende de: hábitos, tareas, pomodoro y diario (sus columnas de día local), XP y `xp_log` con
`mark_id`, logros (`quest_devotee` hoy está en `NOT_PORTED`), `domain::reviews::iso_week_of` (la
clave de la semana), y `QuestsCard` y `QuestRings`, que la fase 1 ya portó y nadie usa (fila 45 de
`fase-2-transversal.md`: «Misiones es fase 5+»).

Objetivo: las misiones diarias y semanales del Inicio de la v1: su progreso en vivo, reclamarlas por
+XP y el logro «Buscador de designios». **No hay página propia**: en la v1 solo existe la tarjeta del
Inicio, y la v2 hace lo mismo.

Por dispositivo: se prueba e instala en la tablet; el teléfono se actualiza después, de una vez.

Cada tarea es una sesión de agente. Al terminar: verificación de `AGENTS.md` en verde, un commit por
tarea (`fase-5: <tarea>`) y una línea en «Hallazgos» si apareció algo.

---

## Lo que hace la v1

`backend/routers/quests.py` (138 líneas), `constants.QUEST_TEMPLATES` y
`frontend/src/components/ui/QuestsCard.tsx`:

| Pieza | v1 | En la v2 |
|---|---|---|
| Plantillas | 9: 3 diarias (3 hábitos, 50 min de foco, 2 tareas), 3 semanales (120 min, 15 hábitos, 3 entradas de diario), `daily_ledger`, `weekly_ledger_5` y `weekly_training_3` | 6; las 3 de erario y entrenamiento entran con sus módulos (decisión 2) |
| `GET /quests` | **Escribe**: siembra una fila por plantilla y periodo, y borra las de más de 60 días. Devuelve progreso (tope en la meta) y `completed` | Sin escritura (decisión 1) |
| `POST /quests/{id}/claim` | 404 si no existe, 400 si ya está reclamada o no cumplida. Marca, paga el `xp_reward` y evalúa `quest_claim` | `POST /quests/{template_key}/claim` (decisiones 1 y 3) |
| Progreso | `habits_completed` (marcas de todos los hábitos), `focus_minutes`, `tasks_completed`, `diary_entries` (no vacías), por fechas de servidor | Por día local (decisión 4) |
| Logro `quest_devotee` | 10 misiones reclamadas, contadas **entre las filas que sobreviven a la purga** | Cuenta de por vida (decisión 1) |
| Periodos | Diaria = la fecha; semanal = `AAAA-Www` | Igual, con el día local de Bogotá |

## Decisiones

1. **Qué se guarda.** En la v1 cada plantilla y periodo es una fila con el título, el XP y la meta
   copiados, y `GET` las crea al leer. Propuesta **A**: la v2 no siembra nada. Las plantillas son una
   constante del dominio, el progreso se calcula al leer, y lo único que se guarda es el reclamo:
   `quest_claims (template_key, period_key, claimed_at)` con clave primaria compuesta. Sin escrituras en
   un `GET`, sin purga, y reclamar dos veces es imposible por construcción. Consecuencia: `quest_devotee`
   cuenta todas las reclamadas y no solo las de los últimos 60 días, lo que corrige un error de la v1
   (la purga borraba lo que el logro cuenta). Si cambias el XP o la meta de una plantilla, los
   periodos pasados ya reclamados no se ven afectados porque el XP pagado queda en `xp_log`. Alternativa
   **B**: copiar el modelo de filas sembradas de la v1; pierde esas tres ventajas y no gana nada.
2. **Plantillas de módulos que aún no existen.** Propuesta: la v2 arranca con las 6 que dependen de
   hábitos, foco, tareas y diario. `daily_ledger`, `weekly_ledger_5` (erario) y `weekly_training_3`
   (entrenamiento) se agregan a la lista cuando se porten sus módulos, igual que `NOT_PORTED` en
   logros. Mostrarlas con progreso 0 fijo sería prometer algo que no se puede cumplir.
3. **Reclamar tarde.** La cola (ADR 0008) puede enviar un reclamo después de la medianoche, cuando ya
   cambió el periodo. Propuesta: el cuerpo lleva el `period_key` que el usuario vio, y el servidor
   acepta **el periodo actual y el inmediatamente anterior** (la diaria de ayer; la semana pasada) si
   el progreso de ese periodo, calculado con su propia ventana, cumple la meta. Otro periodo, 422. Es
   el mismo criterio de la decisión 2 de la 5.4 (una semana pasada sí vale). Alternativa: solo el
   periodo actual; un reclamo en cola que cruza la medianoche se pierde, con su XP.
4. **Fechas y métricas.** Todo por día local (`local_date` de marcas y pomodoros, `completed_on` de
   tareas, `local_date` de entradas escritas). `habits_completed` cuenta las marcas de **todos** los
   hábitos, archivados incluidos, como la v1: es una cuenta de actos hechos, sin denominador, así que
   la razón de la fila 52 (la tasa podía pasar de 100 %) no aplica. Una entrada de diario cuenta si
   `written = 1`, la regla del dominio y no la comparación `content != ""` de la v1 (fila 35).
5. **Lo que queda igual.** El XP del reclamo no lleva multiplicador de racha (v1). Reclamar y luego
   deshacer lo que cumplía la misión no devuelve el XP: la v1 tampoco lo hace, y una misión reclamada
   es un hecho del día. Si te molesta, se anota para después; no entra aquí.

## 5.5.1 — Dominio

- `domain/src/quests.rs`:
  - `Scope { Daily, Weekly }`, `Metric { HabitsCompleted, FocusMinutes, TasksCompleted,
    DiaryEntries }` y `TEMPLATES: [QuestTemplate; 6]` con clave, alcance, métrica, meta, título,
    ícono y XP, copiados de `QUEST_TEMPLATES`.
  - `period_key(scope, today) -> String` (la fecha, o `iso_week_of`) y `window(scope, today) ->
    (NaiveDate, NaiveDate)` (el día, o `week_bounds`).
  - `claim_period(scope, requested_key, today) -> Result<Period, InvalidPeriod>`: actual o
    inmediatamente anterior; si no, `Err`.
  - `progress(target, value) -> (u32, bool)`: valor con tope en la meta y `completed = value >=
    target`.
- Tests de `domain/tests/quests.rs`: las 6 plantillas coinciden con las de la v1 (título, meta, XP);
  ventanas de lunes a domingo; la diaria del 31 de diciembre y del 1 de enero; la semana que cruza año
  (2026-W53 y 2027-W01); periodo actual, anterior, anterior de anterior, futuro y mal formado; tope en
  la meta.

Terminado: tests del dominio en verde y una fila de `caracterizacion-v1.md` por diferencia
(decisiones 1, 2, 3 y 4).

## 5.5.2 — Migración, worker y logro

- `migrations/0010_quest_claims.sql`: `quest_claims (template_key TEXT NOT NULL, period_key TEXT NOT
  NULL, claimed_at TEXT NOT NULL, PRIMARY KEY (template_key, period_key))`. Aditiva.
- `worker/src/quests.rs`:
  - `GET /quests`: un solo `batch` con las cuatro sumas del periodo (y las de la semana, para las
    semanales) y los reclamos del periodo actual. Devuelve por plantilla: `template_key`, `scope`,
    `period_key`, título, ícono, meta, `xp_reward`, `progress`, `completed` y `claimed`.
  - `POST /quests/{template_key}/claim` con `{ "period_key": "..." }` (`deny_unknown_fields`): decide
    en SQL. Inserta el reclamo con `INSERT OR IGNORE` y paga con `INSERT … SELECT … WHERE NOT EXISTS
    (SELECT 1 FROM xp_log WHERE mark_id = 'quest:<clave>:<periodo>')`, todo en un `batch`; el progreso
    se vuelve a calcular en el servidor y no se confía en el cliente. Plantilla desconocida, 404;
    periodo inválido, 422; sin cumplir, 409; ya reclamada, 200 sin pagar de nuevo (la cola reintenta).
- `domain/src/achievements.rs`: `quest_devotee` sale de `NOT_PORTED` (el contador baja de 15 a 14 y el test que lo comprueba se ajusta) y entra en `PROGRESS_METRICS` con `|m| m.quests_claimed`, meta 10. El worker cuenta las
  filas de `quest_claims` y desbloquea al reclamar.
- Tests del worker contra SQLite: reclamar paga una vez, reclamar dos veces no paga, un reclamo sin
  cumplir da 409, periodo anterior sí y el de hace dos días no, la décima reclamada desbloquea
  `quest_devotee`, y un seed pequeño con una semana que cruza de año.
- Medir CPU de `GET /quests` y del `POST` con `wrangler tail` contra el bench: el `GET` hace cuatro
  sumas sobre tablas que crecen (marcas, pomodoros, tareas, diario) y el límite son 10 ms. Si pasa,
  se acota con índices por día local, no con caché.

Terminado: verificación de `AGENTS.md` y `curl` local con token desechable (200, 404, 409, 422, 401
sin token).

## 5.5.3 — App

- `pages/Home.tsx` (el Inicio) usa `QuestsCard`, ya portada. El orden de las secciones lo define la v1 (`Dashboard.tsx`).
- `api/quests.ts`: query `['quests']` y la mutación de reclamar por la cola, con el `period_key` que
  la tarjeta mostraba.
- Al reclamar se invalidan `['user']`, `['achievements']` y `['stats']`; al marcar un hábito, cerrar una
  tarea, terminar un pomodoro o guardar el diario se invalida `['quests']` (el progreso depende de
  ellos).
- Teléfono (≈393×852): los anillos y la leyenda caben apilados; tablet (≈1280×800): la disposición de
  la v1.
- Tests: la tarjeta pinta progreso, el botón «+N» solo aparece con la misión cumplida y sin reclamar,
  reclamar encola un `POST`, y una misión reclamada se ve tachada.

Terminado: `npm run typecheck && npm test && npm run build`, y capturas en el teléfono y la tablet.

## 5.5.4 — Deploy y cierre

- **CPU** de `GET /quests` y del `POST` con `wrangler tail` contra producción, que tiene el seed del bench
  (pasó aquí desde la 5.5.2). Si pasa de 10 ms: migración 0011 con un índice en `tasks.completed_on`,
  la única de las cuatro sumas que recorre la tabla.
- Con el «sí» de Johan: migración 0010 en la D1 de producción, `wrangler deploy` y APK de release en
  la tablet. En la tablet: cumplir una diaria, reclamarla (+XP), reclamar otra vez (sin XP), recargar.
- `ROADMAP.md`: Misiones tachado. `quest_devotee` deja de aparecer en 0 fijo.
- Quitar el reclamo de prueba o anotarlo en «Hallazgos» (la base se vacía antes de la fase 4).

---

## Hallazgos

- **5.5.2** (2026-12-15). `curl` local: 401, 404, 422 (periodo y clave de más), 409, 200 que paga
  +20 y 200 que no paga al reintentar. La medición de CPU pasó a la 5.5.4, contra producción tras el
  deploy, como en la 5.4.4 (decidido por Johan). `EXPLAIN QUERY PLAN`: marcas, pomodoros y diario
  van por índice; tareas recorre la tabla (`completed_on` sin índice).
- **5.5.3** (2026-12-15). Las invalidaciones que pide el plan ya las hace la cola: al vaciarse
  invalida todas las queries (`queryClient.ts`), así que no hay código propio para `['quests']` ni
  para `['user']`, `['achievements']` y `['stats']`. Un reclamo que sube tarde se cuenta como
  «misión» en el toast de sincronizado y no como «marca» (`summarizeResults`). El Inicio vuelve a las
  tres columnas de la v1 (Pomodoro y Misiones en la del medio). Capturas con `wrangler dev` y D1
  local (393×852 y 1280×800): en el teléfono los anillos y la leyenda quedan apilados; en la tablet,
  en la columna del medio de la v1. Reclamar desde la tablet sumó los 25 XP y tachó la misión.
- **5.5.4** (2026-12-15). Desplegado con el «sí» de Johan: migración 0010 en la D1 de producción y
  versión `52b0e664`, tras la verificación completa del worker y de la app. **CPU** con `wrangler
  tail` contra producción, que tiene el seed del bench (21 hábitos): `GET /quests` 10 ms (la primera
  carga tras el deploy), 2 y 3 ms; `POST /quests/daily_habits_3/claim` 5 ms. Cabe en los 10 ms, así
  que **no hace falta la migración 0011** (índice en `tasks.completed_on`); si el historial de tareas
  crece, es lo primero que hay que volver a medir. Los dos primeros `POST /habits/{id}/complete`
  tras el deploy marcaron 26 y 15 ms: es el arranque en frío ya visto en la fase 0, no Misiones (la
  lectura de logros solo suma un `COUNT(*)` sobre `quest_claims`).
  **Teléfono (Infinix X6831)** en vez de la tablet, que no estaba conectada (decidido por Johan):
  release con la huella `e744e9a0…8bf8cc9`, `install -r` sobre el release del 2026-11-16, así que el
  teléfono queda con toda la fase 5 hasta aquí. Prueba manejada por `adb`: 3 hábitos del bench
  marcados, «Triple rito del día» en 3/3, reclamada: tachada y el XP pasó de 1444 a 1469 (+25). Un
  segundo toque no envía nada (el botón desaparece); el reintento que no paga ya se probó con `curl`
  en la 5.5.2. Tras `force-stop` y abrir de nuevo, el XP y el tachado siguen. En la D1: 1 fila en
  `quest_claims` y 1 en `xp_log` con `mark_id` `quest:…`. «Buscador de designios» no se miró en
  pantalla; con 1 reclamo su progreso es 1/10. **El reclamo de prueba queda en producción**
  (`daily_habits_3/2026-12-15`, +25 XP, más las 3 marcas): la base se vacía antes de la migración de
  la fase 4. **Pendiente: la tablet**, que sigue con el release de la 5.4.

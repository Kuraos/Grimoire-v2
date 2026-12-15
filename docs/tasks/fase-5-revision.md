# Fase 5.4 — Revisión semanal

**Estado: plan aprobado por Johan el 2026-12-15** (decisiones 1 a 5 con la opción propuesta).

Depende de: XP y `xp_log` con `mark_id` (el patrón del diario, para no pagar dos veces), logros
(`great_review` hoy está en `NOT_PORTED`), `GET /habits/heatmap` (371 días), `YearWheel`, y las
rutas `/revision` que ya existen en `App.tsx`, `Sidebar`, `BottomNav` y `CommandPalette`.

Objetivo: la pestaña «Revisión semanal» de la v1: un resumen de la semana en curso frente a la
anterior, tres preguntas, una nota de 1 a 5, +30 XP la primera vez que se guarda cada semana, el
historial y la rueda del año.

Por dispositivo: se prueba e instala en la tablet; el teléfono se actualiza después, de una vez.

Cada tarea es una sesión de agente. Al terminar: verificación de `AGENTS.md` en verde, un commit por
tarea (`fase-5: <tarea>`) y una línea en «Hallazgos» si apareció algo.

---

## Lo que hace la v1

`backend/routers/reviews.py` (138 líneas) y `frontend/src/pages/WeeklyReview.tsx` (302):

| Pieza | v1 | En la v2 |
|---|---|---|
| `GET /weekly-reviews/summary` | Semana lunes–domingo de hoy y la anterior: XP y delta %, marcas hechas y programadas **hasta hoy**, pomodoros (conteo y minutos), tareas cerradas y abiertas, energía y ánimo medios | Igual, salvo energía y ánimo (decisión 3) |
| `GET /weekly-reviews` | Todas, de la más reciente a la más antigua | Igual |
| `POST /weekly-reviews` | `week_iso` (opcional, cualquiera), tres textos, `rating` 1–5. Si la semana ya existe, actualiza y **no** paga XP; si no, crea, paga +30 XP (`weekly_review`) y evalúa logros | Decisiones 1, 2 y 4 |
| Página | Rúbrica con el resumen y «Los siete días» (barras del heatmap), reflexión guiada, reseñas anteriores y la rueda del año | Port; los siete días salen de `['habits/heatmap']` como en la v1 |
| Logro `great_review` | 4 reseñas | Pasa de `NOT_PORTED` a métrica real (5.4.2) |

La v1 no tiene ruta para leer una reseña por semana ni para borrar: el historial se carga entero.

## Decisiones

1. **Conflictos entre dispositivos.** Propuesta **A**: la última escritura gana, sin `save_id` ni
   tabla de conflictos. Una reseña se escribe una vez por semana y casi siempre en un solo
   dispositivo; el costo de pisar un texto es bajo y el diario ya cubre el caso donde sí importa.
   Alternativa **B**: copiar el modelo del diario (`save_id` y `*_conflicts`), con una tabla y una
   pantalla más.
2. **`week_iso` del cliente.** En la v1 acepta cualquier cadena, incluso una semana futura o
   inventada, que luego cuenta para el logro. Propuesta: formato `AAAA-Www` válido (semana ISO real)
   y **no posterior a la semana de hoy**; si no, 422. Puede ser una semana pasada: así una reseña en
   cola sin señal no cae en la semana equivocada si se envía después del domingo. Es una diferencia
   nueva en la tabla de caracterización.
3. **Energía y ánimo.** La v2 no tiene check-ins (caracterización, fila 53). Propuesta: el resumen no
   trae `avg_energy` ni `avg_mood`, y las dos filas no se dibujan, con una nota («llegan con los
   check-ins»). Alternativa: portar antes los check-ins, que no están en el orden de la fase 5.
4. **XP idempotente.** La v1 decide «¿ya existía la semana?» y paga en la misma petición. En la v2
   el pago es una fila de `xp_log` con `mark_id` igual al id de la reseña y una guarda
   `NOT EXISTS`, como el diario: reintentar la cola no paga dos veces, y si se guarda dos veces la
   misma semana, la segunda actualiza y no paga. Sin multiplicador de racha (v1: `BASE_XP`).
5. **Semana de lunes a domingo, no ventana móvil.** `GET /stats?period=week` son los últimos 7 días;
   la revisión usa la semana ISO en curso, hasta hoy, contra la anterior completa. El resumen es un
   endpoint propio y reutiliza las funciones de `domain::stats` (`scheduled_occasions`, `rate`) y
   las mismas reglas de la 5.2: marcas solo de hábitos activos y tasa con tope en 100 (fila 52),
   día local del XP con `date(created_at, '-5 hours')` (decisión 3 de la 5.2).

## 5.4.1 — Dominio

- `domain/src/reviews.rs`:
  - `iso_week_of(NaiveDate) -> String` y `parse_iso_week(&str) -> Result<IsoWeek, InvalidWeek>`.
  - `week_bounds(NaiveDate) -> (NaiveDate, NaiveDate)` (lunes y domingo).
  - `validate_week(week, today)`: formato válido y no futura (decisión 2).
  - `xp_delta_pct(actual, previa) -> Option<f64>`: `None` si la previa es 0, un decimal como la v1.
  - `REVIEW_XP = 30` y el rating 1–5 (`InvalidRating`).
- Tests de `domain/tests/reviews.rs`: años de 53 semanas (2026 tiene 53), la semana que cruza año
  (2026-12-31 y 2027-01-01 caen en `2026-W53`; 2027-01-04 abre `2027-W01`; verificado con `isocalendar`), lunes y domingo como bordes, `W00`, `W54` y
  `W53` en un año de 52, semana futura, delta con previa 0, y rating 0 y 6.

Terminado: tests del dominio en verde y una fila nueva en `caracterizacion-v1.md` por cada
diferencia (decisiones 2, 3 y 4).

## 5.4.2 — Migración, worker y logro

- `migrations/0009_weekly_reviews.sql`: `weekly_reviews (id TEXT PK, week_iso TEXT NOT NULL UNIQUE,
  what_worked, what_failed, next_change TEXT, rating INTEGER CHECK (rating BETWEEN 1 AND 5 OR rating
  IS NULL), created_at, updated_at)`. Aditiva, sin tocar tablas existentes.
- `worker/src/reviews.rs`:
  - `GET /reviews/summary`: un `batch` de D1 (XP de las dos semanas, marcas, hábitos activos,
    pomodoros, tareas cerradas y abiertas). Sin cargar marcas por hábito.
  - `GET /reviews`: lista, de la más reciente a la más antigua.
  - `PUT /reviews/{week_iso}`: upsert por semana, con el pago de XP y la evaluación de logros en el
    mismo `batch` (decisión 4). Prefiero `PUT` a `POST` porque la semana es la clave y reintentar es
    seguro por construcción; es una diferencia de rutas, no de comportamiento. Cuerpo con
    `deny_unknown_fields`.
- `domain/src/achievements.rs`: `great_review` sale de `NOT_PORTED` y entra en `PROGRESS_METRICS`
  con `|m| m.reviews`, meta 4; `worker/src/achievements.rs` cuenta las reseñas y desbloquea al
  guardar. Ajustar el contador de `NOT_PORTED` (16 → 15) y el test que lo comprueba.
- Tests del worker contra SQLite: crear paga 30 una sola vez, actualizar no paga, repetir el mismo
  `PUT` no paga, semana futura 422, rating fuera de rango 422, la cuarta reseña desbloquea
  `great_review`, y el resumen cuadra con un seed pequeño (incluida la semana del 28 de diciembre de 2026, que cruza de año).
- Medir CPU de `GET /reviews/summary` y `GET /reviews` con `wrangler tail` contra el bench (el límite
  es 10 ms; `GET /reviews` crece sin tope, una reseña por semana, ~52 al año).

Terminado: verificación de `AGENTS.md` y `curl` local con token desechable (200, 422 de semana
futura, 422 de rating 6, 401 sin token; los acentos desde Python, no desde `curl` en Git Bash).

## 5.4.3 — App

- `pages/WeeklyReview.tsx` en `/revision`: port de la v1 con `Card`, `SectionBand`, `PageHeader` y
  `YearWheel`. Los siete días salen de `['habits/heatmap']`.
- Queries `['reviews/summary']` y `['reviews']`; guardar va por la cola (ADR 0008) como `PUT`, así
  que se puede escribir sin señal. El botón dice «Guardar reseña (+30 XP)» o «Actualizar reseña»
  según haya una de la semana.
- Al guardar se invalida `['user']`, `['achievements']` y `['stats']`, como el diario.
- Teléfono (≈393×852): la rúbrica se apila, sin barras horizontales de más. Tablet (≈1280×800): la
  disposición de la v1.
- Tests: guardar encola un `PUT`, la segunda vez dice «Actualizar», y la rueda marca las semanas
  del año en curso y no las de otro año.

Terminado: `npm run typecheck && npm test && npm run build`, y capturas en el teléfono y la tablet.

## 5.4.4 — Deploy y cierre

- Con el «sí» de Johan: migración 0009 en la D1 de producción, `wrangler deploy` y APK de release en
  la tablet. En la tablet: guardar una reseña, ver +30 XP, guardar otra vez sin XP nuevo, y recargar.
- `ROADMAP.md`: Revisión semanal tachada. `great_review` deja de aparecer en 0 fijo en Logros.
- Quitar la reseña de prueba de producción o dejarla anotada en «Hallazgos» (antes de la
  migración de la fase 4 la base se vacía, así que no estorba).

---

## Hallazgos

- **5.4.2** (2026-12-15): la CPU se midió en la 5.4.4 (abajo). En local, con la D1 de desarrollo: `summary` lee 38 filas en un `batch`, `GET /reviews` 2, y el `PUT` 36 + 7 (el catálogo de logros entra entero en la lectura de estado, como en el diario).
- **5.4.3** (2026-12-15): la v1 filtraba la rueda por `getFullYear()`, así que del 1 al 3 de enero de 2027 (aún `2026-W53`) habría apagado todas las semanas de 2026. La v2 usa el año ISO de la semana en curso (`reviewedWeeks`). Queda un borde de `YearWheel`, que se porta tal cual: dibuja 52 radios, y la semana 53 (28-12-2026 a 3-01-2027) cae encima del radio de la W01. Se ve una sola semana al año; no lo toqué.
- **5.4.3**: capturas de la D1 local en `docs/capturas/fase-5-revision-*` (teléfono 393×852 en tres tramos, porque el scroll vive en `<main>`; tablet 1280×800 en dos).
- **5.4.4** (2026-12-15). Desplegado con el «sí» de Johan: migración 0009 en la D1 de producción y versión `a5b2ac94`, tras la verificación completa del worker y de la app. **CPU** con `wrangler tail` contra producción, que tiene el seed del bench (21 hábitos; el bench propio no se usó): `GET /reviews/summary` 2 y 2 ms, `GET /reviews` 0, 0 y 1 ms, `PUT /reviews/2026-W51` 8 ms (el que pagó) y 3 ms (el que actualizó). Cabe en los 10 ms. **Tablet (SM-P620):** release con la huella `e744e9a0…8bf8cc9`, `install -r`. Prueba manejada por `adb`: «Prueba de deploy 5.4.4» con 4 estrellas. El botón pasó a «Actualizar reseña» y el XP del usuario de 1354 a 1384. Guardar otra vez no cambió nada: el XP de la semana siguió en 30. Tras `force-stop` y abrir de nuevo, la reseña, el XP y el «Completada» siguen ahí. En Logros, «Gran revisión» marca 25 % (1 de 4). **La reseña de prueba queda en producción** (`2026-W51`, +30 XP): la base se vacía antes de la migración de la fase 4. Si Johan escribe la suya esta semana, la pisa y no paga de nuevo. **Pendiente: el teléfono**, que se actualiza de una vez más adelante.

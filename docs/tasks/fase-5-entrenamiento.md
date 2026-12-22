# Fase 5.7 — Entrenamiento

**Estado: terminada el 2026-12-22.** Plan aprobado por Johan ese mismo día (decisiones 1 a 11 con la opción propuesta).

Depende de: hábitos (`POST /habits/{id}/complete`, con su `local_date` y su id del cliente), XP y
`xp_log` con `mark_id`, logros (los siete de la palestra están en `NOT_PORTED`), misiones
(`quests::TEMPLATES`, fila 60), la cola sin conexión (ADR 0008) y los componentes que la fase 1 ya
portó y nadie usa: `ExerciseProgress`, `VolumeByGroup`, `BodyTrend` y `StrengthGoalRail`, más `Card`,
`SectionBand`, `Segmented`, `Figure`, `Modal` y `HoldButton`. `formatWeight`, `formatVolume` y
`bodyMetricUnit` ya están en `utils.ts`.

Objetivo: la página Entrenamiento de la v1. Incluye la rúbrica del día, la bitácora de sesiones
(fuerza con series, HEMA y cardio), asentar una sesión que marca un hábito, la curva de progresión
por ejercicio, el catálogo de calistenia con sus plantillas y la pista de progresión, el volumen
semanal por grupo muscular, las metas de fuerza y las métricas corporales. También entran sus
acoples: 5 XP por día de entrenamiento, 50 XP por meta, los siete logros y la misión
`weekly_training_3`.

Por dispositivo: se prueba e instala en la tablet. **La tablet sigue en la 5.4**, así que el primer
APK de esta fase le lleva también Misiones y Calendario. El teléfono se actualiza después, de una vez.

Cada tarea es una sesión de agente. Al terminar: verificación de `AGENTS.md` en verde, un commit por
tarea (`fase-5: <tarea>`) y una línea en «Hallazgos» si apareció algo.

---

## Lo que hace la v1

`backend/routers/training.py` (1027 líneas), `backend/calistenia_catalog.py` (153),
`models.py` (`MuscleGroup`, `Exercise`, `RoutineTemplate`, `RoutineTemplateItem`,
`TrainingSession`, `TrainingSet`, `StrengthGoal`, `BodyMetric`), `constants.py` (techos,
`MUSCLE_GROUP_DEFAULTS`, `BODY_METRIC_UNITS`, `estimated_1rm_g`), `achievements.py` (eventos
`training_session` y `strength_goal`), `frontend/src/pages/Training.tsx` (1053) y 24 tests en
`test_api.py` (1684–2104).

La tesis de la v1, que se porta tal cual: **el XP premia asentar, nunca la carga**. Un récord se
dibuja y no paga. El peso corporal no da XP, racha ni logro. No entrenar no resta nada.

### Modelos

| Pieza | v1 | En la v2 |
|---|---|---|
| `muscle_groups` | Tabla con nombre, color hex e ícono; 6 sembrados al arrancar (`MUSCLE_GROUP_DEFAULTS`); CRUD en la API, **sin UI** | Constante del dominio, sin tabla (decisión 2) |
| `exercises` | Nombre único (sin distinguir mayúsculas), grupo, `archived`, `progresses_from_id`, `notes`, `mastery_reps` | Igual, con UUID v5 del nombre (decisión 3) |
| `routine_templates` e `items` | Solo las crea el catálogo; la UI las lista para precargar el formulario | Constante del dominio, sin tablas (decisión 2) |
| `training_sessions` | Una tabla para `strength`, `hema` y `cardio`; `occurred_on` es fecha; campos de cada modalidad anulables; `habit_id` y `habit_log_id` | Igual, con UUID, `local_date` y `habit_mark_id` (decisiones 4 y 5) |
| `training_sets` | `reps > 0`, `weight_g >= 0` (gramos enteros), `rpe` 1–10, `position` | Igual, escritas en un solo `INSERT … SELECT FROM json_each` |
| `strength_goals` | Ejercicio, peso y reps objetivo, `deadline`, `achieved_at` sellado una vez, color e ícono, `archived` | Igual, sin color ni ícono propios (decisión 9) |
| `body_metrics` | `kind` (`weight`, `waist`, `chest`, `arm`, `thigh`, `hip`), `measured_on`, `value_milli`, único por tipo y día | Igual |
| `users.weight_unit` | `kg` o `lb`; solo se cambia por `PATCH /user`, **la UI no lo expone** | Fijo en kg (decisión 9) |

### Endpoints

| Endpoint | v1 | En la v2 |
|---|---|---|
| `GET/POST/PATCH/DELETE /training/muscle-groups` | CRUD; borrar falla si un ejercicio lo usa | No se portan: sin UI y el grupo es constante |
| `GET /training/exercises` | Lista, con `include_archived` y búsqueda `q` | Dentro de `GET /training` (decisión 7) |
| `POST /training/exercises` | Idempotente por nombre: reusa la fila, la desarchiva y le pone el grupo | Igual, por la cola, con id v5 (decisión 3) |
| `PATCH /training/exercises/{id}` | Grupo, archivo, antecesor (rechaza ciclos), notas, dominio. **Sin UI** | No se porta (fila 72) |
| `DELETE /training/exercises/{id}` | Archiva si tiene series o metas; si no, borra. **Sin UI** | No se porta (fila 72) |
| `GET /training/sessions` | Hasta 500 con sus series (la UI pide 500) | Las 8 últimas en `GET /training`; el resto, paginado (decisión 7) |
| `POST /training/sessions` | Valida modalidad, escribe series, marca el hábito si la fecha es hoy, paga el día, sella metas; devuelve `habit_marked` y `habit_note` | Igual, menos el hábito, que va aparte (decisión 5) |
| `GET /training/sessions/{id}` | La sesión | No se porta: la UI no la usa |
| `PATCH /training/sessions/{id}` | Edita y reemplaza series; sella metas pero **no informa su XP**. **Sin UI** | No se porta (fila 72) |
| `DELETE /training/sessions/{id}` | Borra sesión y series; no desmarca el hábito ni devuelve XP; 404 si no existe | Igual, idempotente: 204 aunque no exista |
| `GET /training/summary` | Sesión de hoy, sesiones, días y volumen de la semana, hábito sugerido por modalidad, `weight_unit` | Dentro de `GET /training` |
| `GET/POST /training/goals` | Lista con progreso derivado (`best_weight_g`, `qualifying_sets`); crear no sella aunque ya se levante | Dentro de `GET /training`; crear por la cola |
| `PATCH /training/goals/{id}` | Edita cifra, plazo, color; nunca sella. **Sin UI** | No se porta (fila 72) |
| `DELETE /training/goals/{id}` | Sellada: se archiva; sin sellar: se borra | Igual, idempotente |
| `GET /training/body-metrics` y `/series` | Lista y serie con media móvil de 4 medidas | La serie del tipo elegido, `GET /training/body-metrics?kind` (decisión 7) |
| `POST /training/body-metrics` | Upsert por tipo y día: medir dos veces es corregir | Igual, por la cola |
| `PATCH/DELETE /training/body-metrics/{id}` | Existen. **Sin UI** | No se portan (fila 72) |
| `GET /training/exercises/{id}/progress` | Por día: peso máximo, reps a ese peso, mejor 1RM de Epley, `low_confidence` (> 10 reps), `is_record`; últimos 40 días con series | Igual, con el récord contra todo el historial (fila 69) |
| `GET /training/stats?weeks` | Volumen semanal por grupo (10 semanas) y totales por modalidad y de volumen | Solo el volumen, dentro de `GET /training`: la UI no muestra los totales |
| `POST /training/catalog/calistenia` | Instala 47 ejercicios y 4 plantillas; idempotente por nombre; rellena solo lo vacío | Igual, fuera de la cola (decisión 2) |
| `GET /training/templates`, `DELETE /training/templates/{id}` | Lista; borrar sin UI | Las plantillas cuyos ejercicios existen, dentro de `GET /training` |
| `GET /training/progression-hints` | Ejercicio con sucesor dominado en sus 2 últimas sesiones (≥ 3 series con `mastery_reps`) y ningún sucesor entrenado | Igual, en el dominio |

### Reglas, logros y misión

| Pieza | v1 | En la v2 |
|---|---|---|
| XP del día | 5 XP, una vez por día del **acto** (`date(earned_at)`), no de la sesión; una sesión de fecha vieja paga; borrar y reponer no repaga | Igual; el día del acto lo manda el cliente (decisión 6) |
| Marca del hábito | Solo si `occurred_on` es hoy; nunca tumba la sesión; la razón va en `habit_note` | Petición de hábito aparte, en la cola (decisión 5) |
| Meta de fuerza | 50 XP planos al sellarse; se mira al escribir series; cuenta las series del ejercicio con `reps >= target_reps` | Igual, pero la serie que sella tiene que estar en la escritura (fila 68) |
| Epley | `peso × (1 + reps/30)`; con 1 rep, el peso | Entero con mitades hacia arriba (fila 73) |
| Ritmo, volumen | Derivados: `s/km` si hay distancia > 0; volumen = Σ reps × gramos | Igual |
| Tendencia corporal | Media móvil de las 4 últimas medidas con `round()` | Entera con mitades hacia arriba (fila 73) |
| `first_session`, `training_50`, `training_200` | Sesiones existentes ≥ 1, 50, 200 | Igual |
| `training_month` | 12 días distintos (`occurred_on`) en un mismo mes, sobre todo el historial | Solo el mes de la sesión que llega; mismo resultado (decisión 10) |
| `triathlete` | Las tres modalidades en una semana ISO, sobre todo el historial | Solo la semana de la sesión; mismo resultado |
| Cuándo se evalúan | **Solo cuando la sesión paga el día** | En cada sesión nueva (fila 70) |
| `first_strength_goal`, `strength_goal_hoard` | Metas selladas ≥ 1 y ≥ 3, archivadas incluidas | Igual |
| `weekly_training_3` | Días distintos con sesión en la semana ≥ 3; 60 XP | Entra (fila 60): `Metric::TrainingDays` por `local_date` |
| Validación de fecha | Ninguna: una sesión del 2030 se guarda y cuenta para logros y misiones | 422 si es posterior a hoy (fila 71) |

### Vista (`Training.tsx`)

| Pieza | v1 | En la v2 |
|---|---|---|
| Cabecera | Sesiones y volumen de la semana; «Registrar sesión» y «Métrica corporal» | Igual |
| `TodayRubric` | Sesión de hoy o tres botones para empezar por modalidad | Igual |
| Bitácora | 8 filas y «Ver las N sesiones» (hasta 500); borrar con confirmación | 8 filas y «Ver más», paginado; borrar con `HoldButton` |
| Progresión | Fichas de los 6 ejercicios con más series en lo cargado; `ExerciseProgress` | Los 6 con más series en los últimos 90 días, del servidor |
| Calistenia | Botón de instalar o pistas de progresión | Igual |
| Volumen semanal | `VolumeByGroup`, 10 semanas | Igual |
| Metas | `StrengthGoalRail`; declarar (crea el ejercicio al vuelo) y retirar | Igual |
| Métricas | Fichas por tipo, última medida, número de medidas y `BodyTrend` | Igual |
| `SessionModal` | Modalidad, fecha, nombre, hábito sugerido con el aviso «se marcará» o «fecha pasada», plantilla, `SetsEditor` (crea ejercicios al escribir), intensidad y técnicas (HEMA), tipo y distancia (cardio), duración, notas | Igual; en el teléfono, hoja inferior |
| `GoalModal`, `BodyMetricModal` | Formularios | Igual |

### Errores y huecos de la v1 (filas nuevas de `caracterizacion-v1.md`)

Los cuatro primeros se comprobaron corriendo la v1 sobre una base temporal (2026-12-22).

| # | Diferencia | v1 | v2 propuesta | Motivo |
|---|---|---|---|---|
| 68 | Qué sella una meta | Cualquier escritura de series del ejercicio sella si el **mejor de todo el historial** alcanza la meta: con 70 kg ya levantados, una meta de 50 kg se sella con una serie de **10 kg** | Sella solo si una serie **de esta escritura** tiene `reps >= target_reps` y `weight_g >= target_weight_g` | La regla escrita en la propia v1 («hace falta una serie posterior que la alcance») no es la que corre. El progreso mostrado sigue siendo el mejor histórico |
| 69 | `is_record` en la curva | El récord arranca en 0 dentro de la ventana de 40 días: con más historial, el primer punto siempre es «récord» (40 kg marcado tras un 60 anterior) | Récord contra todo el historial previo del ejercicio | El rombo de récord mentía |
| 70 | Cuándo se evalúan los logros | Solo en la sesión que paga el día: la segunda sesión del día (o una de fecha pasada en un día ya pagado) no desbloquea `triathlete` ni los de cantidad hasta otra sesión de otro día | En cada sesión nueva, y en cada meta sellada | Mismo error de la fila 4: logros que llegan tarde o sin aviso |
| 71 | Fecha futura | Una sesión del 2030 da 201 y cuenta para `training_month`, `triathlete` y la misión | 422 si `local_date` > hoy | Como la fila 55 |
| 72 | Rutas sin UI | `PATCH` de sesión, ejercicio, meta y medida; `DELETE` de ejercicio, medida y plantilla; CRUD de grupos; `GET` de una sesión | No se portan | La UI de la v1 no las llama. Se agregan cuando una vista las pida |
| 73 | Redondeo de Epley y de la tendencia | `round()` de Python en float | Entero, mitades hacia arriba | Como la fila 1. Comprobado: con pesos múltiplos de 10 g (0–300 kg, 2–100 reps) no hay ninguna diferencia; solo cambian pesos sueltos en gramos (de libras) |
| 74 | Grupos musculares y plantillas | Tablas, con CRUD de grupos en la API | Constantes del dominio | Decisión 2 |
| 75 | Marca del hábito desde la sesión | En la misma petición; `habit_note` la escribe el servidor | Petición de hábito aparte en la cola; el aviso lo arma el cliente y un rechazo llega como 409 del hábito | Decisión 5 |
| 76 | Unidad de peso | `weight_unit` `kg`/`lb` en el usuario, sin UI | Siempre kg | Decisión 9 |

---

## Decisiones

1. **Ids.** Sesiones, metas y medidas: UUID v7 del cliente, como el resto (ADR 0004). Las series no
   tienen id propio expuesto: viajan dentro de la sesión y se reescriben con ella, así que la tabla
   usa `(session_id, position)` como clave primaria. Ejercicios: decisión 3.

2. **Catálogo, grupos y plantillas.**
   - **A (propuesta).** El catálogo de calistenia (47 ejercicios, sus cadenas y umbrales), los 6
     grupos musculares y las 4 plantillas son **constantes del dominio** (`training::CATALOG`,
     `MUSCLE_GROUPS`, `TEMPLATES`), copiadas de `calistenia_catalog.py` y `MUSCLE_GROUP_DEFAULTS`
     con un test que las compara con la v1. Los grupos y las plantillas no se guardan:
     `exercises.muscle_group` es la clave del grupo (`'legs'`, `'back'`, …) con `CHECK`, y su color
     sale de un token `--gr-cat-*` en la app, no del hex de la v1. Una plantilla se muestra si todos
     sus ejercicios existen sin archivar. Los ejercicios del catálogo **sí** se escriben, con la
     acción explícita de la v1 (`POST /training/catalog/calistenia`), porque las series los
     referencian y el usuario puede tener los suyos con el mismo nombre. Instalar es idempotente por
     id (decisión 3) y rellena solo lo vacío, como la v1. Versionar = cambiar la constante en git:
     reinstalar agrega lo nuevo sin pisar nada. Un nombre del catálogo no se renombra nunca (es su
     identidad). Va fuera de la cola, como el `.ics`: es una acción con informe.
   - **B.** Sembrar el catálogo en una migración. Lo instala para todos sin pedirlo (la v1 lo dejó
     explícito a propósito), choca con los ejercicios de Johan del mismo nombre en la migración de la
     fase 4 y cada cambio del catálogo es una migración nueva.
   - **C.** Tablas de grupos y plantillas como la v1. Dos tablas y cinco rutas que ninguna vista
     edita.

3. **Ids de ejercicio: UUID v5 del nombre normalizado** (`trim` + minúsculas, como la v1). El
   formulario de sesión crea ejercicios al escribir; sin conexión, el cliente necesita el id para
   ponerlo en las series antes de que el servidor responda, y dos dispositivos que escriben «Press
   banca» deben caer en la misma fila. Con v5 el cliente lo calcula (`uuid` ya trae `v5`), lo encola
   (`POST /training/exercises`, `INSERT … ON CONFLICT(id) DO UPDATE SET archived = 0`) y lo usa en
   la sesión; el servidor recalcula y da 422 si no coincide. Es el mismo recurso que la 5.6 usó para
   el `.ics`. **Para la fase 4:** los ejercicios de la v1 se migran con el v5 de su nombre.
   Alternativa: v7 y una consulta por nombre en el servidor; sin conexión crea duplicados que hay
   que fusionar.

4. **Fechas.** Una sesión pertenece a un día, no a un instante (v1): `local_date` (`YYYY-MM-DD`,
   Bogotá), elegida en el formulario. No hay horas de pared, así que el ADR 0009 no aplica. Las
   medidas, igual (`measured_on`). `created_at` y `achieved_at` son instantes UTC RFC 3339 (ADR
   0004). `deadline` es fecha. Las semanas (rúbrica, volumen, `triathlete`, misión) son ISO, con
   `reviews::week_bounds`.

5. **El hábito que marca la sesión.**
   - **A (propuesta).** El cliente encola dos peticiones: la sesión y, si la fecha es hoy y se eligió
     un hábito, la marca de siempre (`POST /habits/{id}/complete` con su UUID y `local_date`). Se
     reusa toda la lógica de Hábitos (racha, XP, gracia, logros) sin duplicarla, y la sesión nunca
     depende de la marca. La sesión guarda `habit_id` (para sugerirlo la próxima vez) y
     `habit_mark_id`; «marcó el rito» se lee con un `LEFT JOIN habit_logs`. Si el hábito ya está
     marcado hoy según la lista en caché, el cliente no encola la marca y lo dice («ya estaba marcado
     hoy»), como el `habit_note` de la v1. Si el servidor la rechaza igual (meta semanal cumplida, o
     marcada desde otro dispositivo), llega el 409 de Hábitos con su mensaje, que ya dice por qué.
   - **B.** La sesión marca en el servidor, en la misma petición, como la v1. Hay que llamar desde
     `training` a la marca de hábitos (lectura del estado, racha, logros) y su CPU se suma a la de la
     sesión, que ya sella metas y evalúa logros.

6. **XP del día y día del acto.** La v1 paga 5 XP una vez por día de calendario del **acto**, no de
   la sesión. Con la cola, el acto puede llegar al servidor otro día. Propuesta: el cuerpo lleva
   `logged_on` (el día local en que se pulsó guardar). Vale si está entre hoy − 2 y hoy (la gracia
   del ADR 0005); si es más viejo, paga hoy. El pago es una fila de `xp_log` con `source =
   'training_day'` y `source_id = logged_on`, con guarda `NOT EXISTS`, como la revisión (fila 57):
   reintentar o asentar dos sesiones el mismo día no repaga, y borrar tampoco devuelve. La meta paga
   50 con `mark_id` = id de la meta y `UPDATE … WHERE achieved_at IS NULL`.

7. **Lecturas.** La v1 hace 11 peticiones al abrir y trae 500 sesiones con sus series. Propuesta:
   - `GET /training`, un `batch`: rúbrica (sesión de hoy, sesiones, días y volumen de la semana),
     las **8** últimas sesiones con sus series, ejercicios, metas con progreso, plantillas
     disponibles, pistas, volumen de 10 semanas, los 6 ejercicios con más series en 90 días y el
     hábito sugerido por modalidad.
   - `GET /training/sessions?before=<local_date>&before_id=<id>&limit=50`: la bitácora completa,
     paginada como `GET /tasks/history`.
   - `GET /training/exercises/{id}/progress`: la curva de un ejercicio (40 días con series, récord
     contra todo su historial).
   - `GET /training/body-metrics?kind=weight`: la serie de un tipo (90 medidas), con la tendencia y
     la última.

   Cuatro lecturas en vez de once, y ninguna recorre todas las series (riesgos, abajo).

8. **Cola sin conexión (ADR 0008).** Entran: crear ejercicio, crear y borrar sesión, crear y borrar
   meta, guardar medida, y la marca del hábito (la de siempre). Todas idempotentes: mismo id con el
   mismo cuerpo da 200; `DELETE` da 204 aunque no exista; la medida es upsert por `(kind,
   measured_on)`. Quedan fuera: instalar el catálogo (acción con informe, necesita conexión, como el
   `.ics`). Vista optimista con `applyQueue`: la sesión aparece en la bitácora y la rúbrica, la meta
   en su lista y la medida en la serie. **No se predicen** volumen, curva, pistas ni el sello de una
   meta: llegan con la lectura tras vaciar la cola, como la racha.

9. **Lo que se recorta.** Unidad siempre en kg: `weight_unit` no tiene UI en la v1, no existe en la
   v2 y `PATCH /user` solo acepta `name` (fila 54); los gramos guardados no cambian, así que `lb` se
   puede agregar después sin migrar datos. Las metas no guardan color ni ícono: la v1 nunca los
   deja elegir y siempre son los mismos; van fijos en `StrengthGoalRail`. Las rutas sin UI de la
   fila 72 no se portan.

10. **Logros sin historial completo.** `training_month` y `triathlete` en la v1 recorren todas las
    sesiones en cada evaluación. Una sesión nueva solo puede completar **su** mes y **su** semana,
    así que basta contar esos (dos consultas acotadas por el índice de `local_date`). El resultado
    es el mismo; lo anterior lo cubre el backfill de la migración (ADR 0006), como la fila 8. Los de
    cantidad cuentan filas de `training_sessions` (crece unas 200 al año).

11. **¿ADR nuevo?** Propuesta: **no**. Nada contradice un ADR: los ids siguen siendo UUID del cliente
    (0004), las fechas son días locales (0004), la cola sigue su contrato (0008) y no hay reglas
    temporales nuevas (0005). Lo único que se repite es el UUID v5 determinista (`.ics` en la 5.6,
    ejercicios aquí): propongo un párrafo en «Consecuencias» del ADR 0004 que lo registre, sin
    cambiar su decisión. Alternativa: un ADR 0010 corto solo para eso.

---

## 5.7.1 — Dominio I: sesiones, metas y medidas

- `domain/src/training.rs`:
  - `Kind { Strength, Hema, Cardio }`, `CardioKind { Run, Bike, Other }`, `BodyMetricKind` con su
    unidad, `MUSCLE_GROUPS` (6, con la clave y el nombre).
  - Techos de la v1: `MAX_WEIGHT_G`, `MAX_REPS`, `MAX_DISTANCE_M`, `MAX_DURATION_S`; y
    `MAX_SETS = 100` por sesión.
  - `validate_session(...)`: campos de otra modalidad (series fuera de fuerza, distancia fuera de
    cardio, intensidad o técnicas fuera de HEMA), rangos, `local_date` no posterior a hoy (fila 71).
  - `epley_g(weight_g, reps)`, `pace_s_per_km(distance, duration)`, `volume_g(sets)`,
    `low_confidence(reps)`, enteros con mitades hacia arriba.
  - `training_day(logged_on, today) -> NaiveDate` (decisión 6).
  - `goal_reached(goal, new_sets) -> bool` (fila 68) y `goal_progress(goal, sets) -> (best,
    qualifying)`.
  - `body_trend(values) -> Vec<i64>` (media móvil de 4).
  - `exercise_id(name) -> Uuid` (v5 de `trim().to_lowercase()`; decisión 3) y `normalize_name`.
- Tests de `domain/tests/training.rs` a partir de los de la v1: Epley con 1, 5 y 12 reps (100 000,
  93 333, `low_confidence`); ritmo 6400 m en 2040 s = 319, sin distancia y con 0; volumen 72,5×10 +
  77,5×8 + 82,5×6 = 1 840 000; los tres rechazos de modalidad; meta plana (120 kg sella una de 100);
  meta de 0 kg con 8 y con 10 reps; la serie de 10 kg que la v1 dejaba sellar (fila 68); tendencia
  con menos de 4 medidas; día del acto dentro y fuera de la gracia; fecha de mañana; el id v5 de
  «Press Banca » coincide con el de `uuid.uuid5` de Python y con el de `uuid` de npm.

Terminado: tests en verde y las filas 68, 71 y 73 en `caracterizacion-v1.md`.

## 5.7.2 — Dominio II: catálogo, progresión, logros y misión

- `training::CATALOG` (47), `TEMPLATES` (4) y la cadena de antecesores, copiados de
  `calistenia_catalog.py`. Los esperados del test salen de correr la v1 (nombres, grupos,
  antecesores, dominio y series), no a mano.
- `progression_hints(candidates, last_sessions, children_trained)`: 2 sesiones, 3 series
  (`HINT_SESSIONS`, `HINT_SETS`).
- `exercise_points(days, prior_record, limit)`: por día, peso máximo, reps a ese peso, mejor 1RM y
  récord contra lo anterior (fila 69).
- `weekly_volume(rows, today, weeks)`: 10 cubetas de lunes, por grupo.
- `achievements.rs`: reglas de los siete de la palestra (cantidad, mes, semana, metas) y quitarlos
  de `NOT_PORTED`.
- `quests.rs`: `Metric::TrainingDays` y `weekly_training_3` (60 XP, meta 3) en `TEMPLATES`, en el
  orden de la v1.
- Tests: el catálogo no repite nombres y todo antecesor y ejercicio de plantilla existe (el test de
  la v1); la pista del test de la v1 (02, 04, 06, 08 y 10 de marzo); 45 días con un 60 y luego 40
  (fila 69); semana que cruza año en el volumen; `training_month` con 11 y 12 días; `triathlete` con
  dos modalidades y con tres; las 7 misiones coinciden con la v1.

Terminado: tests en verde y las filas 69, 70 y 74 en `caracterizacion-v1.md`.

## 5.7.3 — Migración y escrituras del worker

- `migrations/0012_training.sql`:
  - `exercises (id TEXT PRIMARY KEY, name TEXT NOT NULL, muscle_group TEXT CHECK (…), archived
    INTEGER NOT NULL DEFAULT 0, progresses_from_id TEXT REFERENCES exercises(id), notes TEXT,
    mastery_reps INTEGER, created_at TEXT NOT NULL)`. Sin índice único por nombre: la unicidad la
    da el id v5 del nombre normalizado (decisión 3).
  - `training_sessions (id, kind CHECK, local_date, name, duration_s, notes, intensity, techniques,
    cardio_kind, distance_m, habit_id REFERENCES habits ON DELETE SET NULL, habit_mark_id,
    created_at)` con los `CHECK` de la v1.
  - `training_sets (session_id REFERENCES training_sessions ON DELETE CASCADE, position,
    exercise_id REFERENCES exercises, reps, weight_g, rpe, PRIMARY KEY (session_id, position))`.
  - `strength_goals (id, exercise_id, target_weight_g, target_reps, deadline, achieved_at, archived,
    created_at)`.
  - `body_metrics (id, kind CHECK, measured_on, value_milli CHECK > 0, note, created_at, UNIQUE
    (kind, measured_on))`.
  - Índices: los de la sección de riesgos.
- `worker/src/training.rs`:
  - `POST /training/exercises` (decisión 3).
  - `POST /training/sessions`: id del cliente; repetirlo da 200 sin efecto. Valida en el dominio,
    escribe sesión y series (`json_each`), paga el día, sella las metas que la escritura alcanza y
    evalúa logros, todo en un `batch`. Respuesta con la sesión, el XP sumado y `achievements_unlocked`
    (lista, fila 4).
  - `DELETE /training/sessions/{id}`: 204 siempre; no toca `habit_logs` ni `xp_log`.
  - `POST /training/goals` (no sella al crear, como la v1) y `DELETE /training/goals/{id}` (archiva
    si está sellada).
  - `POST /training/body-metrics`: upsert por `(kind, measured_on)`.
  - `POST /training/catalog/calistenia`: un `INSERT … SELECT FROM json_each … ON CONFLICT(id) DO
    UPDATE SET` solo de lo vacío; informe de creados y existentes.
- Tests contra SQLite: el día paga una vez con tres sesiones; borrar y reponer no repaga; sesión de
  hace 9 días paga; `logged_on` de hace 5 días paga hoy; meta que sella con 55 de XP y no resella;
  reintentar la sesión no duplica series ni XP; dos `DELETE`; medida corregida el mismo día;
  catálogo instalado dos veces (0 nuevos la segunda); 422 por id v5 que no coincide; 404 por ejercicio
  inexistente en una serie.

Terminado: verificación de `AGENTS.md`, filas 72, 75 y 76, `curl` local con token desechable (401,
422, 404, 200, 201, 204) y CPU de `POST /training/sessions` con 20 series en `wrangler tail` local.

## 5.7.4 — Lecturas del worker, logros y misión

- `GET /training`, `GET /training/sessions` (paginada), `GET /training/exercises/{id}/progress` y
  `GET /training/body-metrics?kind` (decisión 7).
- `weekly_training_3` en `GET /quests` y el reclamo (cuenta de `local_date` distintos en la semana).
- Logros de metas al sellar; `first_session` y compañía también desde la migración (backfill del ADR
  0006, anotado para la fase 4).
- `EXPLAIN QUERY PLAN` de cada consulta: ninguna con `SCAN training_sets` sin índice.
- `scripts/bench_seed.py`: entrenamiento de 3 años (≈ 450 sesiones, ≈ 9 000 series, 300 medidas).
  **Ojo con el límite de escrituras de la cuenta** (100 000 filas al día, compartidas con
  producción): sembrar en la D1 local; en producción solo en la 5.7.7 y con el «sí» de Johan.
- Tests: paginación sin huecos ni repetidos con dos sesiones el mismo día; plantilla oculta si falta
  un ejercicio; pista oculta tras entrenar el sucesor; misión con tres días y con tres sesiones el
  mismo día (cuenta 1).

Terminado: verificación de `AGENTS.md`, `curl` local y CPU y filas leídas de `GET /training` con el
seed local.

## 5.7.5 — App I: datos, rúbrica, bitácora y formulario de sesión

- `api/training.ts`: queries `['training']`, `['training','sessions',cursor]`,
  `['training','progress',id]`, `['training','metrics',kind]`; peticiones de la cola (decisión 8)
  y `applyQueue`. El id v5 de un ejercicio nuevo, con el mismo test de la 5.7.1.
- `pages/Training.tsx`, primera mitad: cabecera, `TodayRubric`, bitácora (8 y «Ver más») y
  `SessionModal` con `SetsEditor`, plantillas, el aviso del hábito (hoy / fecha pasada / ya marcado)
  y la marca encolada tras la sesión (decisión 5). Borrar con `HoldButton`.
  - Teléfono: el formulario en hoja inferior; las filas de series apiladas (ejercicio arriba, reps,
    peso y RPE debajo); áreas de 44 px.
  - Tablet: la columna única de la v1.
- La ruta `/entrenamiento` ya está en la barra lateral, en «Más» y en la paleta de comandos: solo se conecta la página.
- Tests: sesión sin conexión que aparece en la bitácora; ejercicio nuevo encolado antes que la
  sesión, con el mismo id en las series; sin marca si la fecha no es hoy; sin marca si ya estaba
  marcado; filas de serie vacías que no se envían.

Terminado: `npm run typecheck && npm test && npm run build` y capturas (teléfono y tablet) de la
rúbrica, la bitácora y el formulario de fuerza, HEMA y cardio.

## 5.7.6 — App II: progresión, calistenia, volumen, metas y métricas

- La segunda mitad de la página con los componentes ya portados: `ExerciseProgress` con las fichas,
  la tarjeta de Calistenia (instalar fuera de la cola, con el informe en un toast; pistas),
  `VolumeByGroup`, `StrengthGoalRail` con `GoalModal` y la tarjeta de métricas con `BodyTrend` y
  `BodyMetricModal`. Colores de grupo en `var(--gr-cat-*)`.
- Teléfono: metas y métricas una debajo de otra; fichas con desplazamiento horizontal.
- Tablet: metas y métricas en dos columnas (`lg:grid-cols-2`, `items-start`), como la v1.
- Tests: la curva pide el ejercicio de la ficha; declarar una meta con un ejercicio nuevo encola
  ejercicio y meta en orden; la métrica del mismo día reemplaza en la vista optimista.

Terminado: `npm run typecheck && npm test && npm run build` y capturas (teléfono y tablet) de la
página completa con el seed local, la pista, una meta sellada y la tendencia.

## 5.7.7 — Deploy y cierre

- **CPU y filas leídas** con `wrangler tail` contra producción: `GET /training`, la página 2 de la
  bitácora, la curva del ejercicio con más series, `POST /training/sessions` con 20 series e
  instalar el catálogo.
- Con el «sí» de Johan: migración 0012 en la D1 de producción, `wrangler deploy` y APK de release en
  **la tablet**, que se pone al día con Misiones, Calendario y Entrenamiento. En la tablet:
  - las misiones y el calendario abren (smoke de la 5.5 y la 5.6);
  - instalar el catálogo, asentar una sesión de fuerza desde una plantilla que marca un hábito de
    prueba, y ver el +5 una sola vez con una segunda sesión;
  - una sesión sin conexión (modo avión) que sube al volver;
  - declarar una meta y sellarla; anotar dos pesos el mismo día (queda uno);
  - borrar la sesión: el hábito sigue marcado.
- `ROADMAP.md`: Entrenamiento tachado.
- Quitar los datos de prueba o anotarlos en «Hallazgos» (la base se vacía antes de la fase 4).

---

## Riesgos de los límites de Cloudflare

El historial de entrenamiento crece como las marcas: con 4 sesiones por semana y ~20 series por
sesión de fuerza, unas 200 sesiones y 4 000 series al año. La v1 recorre tablas enteras en varios
sitios; portarlas igual rompería los 10 ms de CPU (ADR 0007: ~9 400 filas ≈ 22 ms) y gastaría la
cuota de 5 M de filas leídas al día.

| Consulta | v1 | Riesgo | En la v2 |
|---|---|---|---|
| Bitácora | 500 sesiones con todas sus series al abrir | Miles de filas por apertura | 8 en `GET /training`; páginas de 50 por `(local_date DESC, id DESC)` con índice `training_sessions (local_date, id)` |
| Progreso de metas | `SELECT` de **todas** las series, en cada lista de metas y cada sello | Crece sin tope | `MAX(weight_g)`/`COUNT` por meta con índice `training_sets (exercise_id, reps, weight_g)` (cubre la consulta) |
| Curva de un ejercicio | Todas las series del ejercicio | Acotado por ejercicio (cientos) | Igual, agrupado por día en SQL (`GROUP BY local_date`), con `training_sets (exercise_id, …)` y la PK de la sesión |
| Pistas | Todas las series de candidatos y sucesores | Crece con el catálogo instalado | Solo las 2 últimas sesiones de cada candidato (`ROW_NUMBER() OVER (PARTITION BY exercise_id …)`) y un `EXISTS` por sucesor, con el mismo índice |
| Volumen semanal | Rango por `occurred_on` + joins | Acotado (10 semanas) | Igual: `training_sessions (local_date)` y `training_sets (session_id)` (la PK `(session_id, position)` ya lo cubre) |
| Totales (`total_volume_g`, por modalidad) | `SUM` de todas las series | Escaneo completo | No se portan: la UI no los muestra |
| Ejercicios destacados | Contados en el cliente sobre 500 sesiones | — | Últimos 90 días, rango por `local_date` |
| `training_month`, `triathlete` | Todas las sesiones | Escaneo completo por sesión | El mes y la semana de la sesión (decisión 10) |
| `first_session`…`training_200` | `COUNT(*)` | Recorre el índice (≈ 200 filas/año) | Igual; aceptable. Si pesara, se cuenta solo cuando cruza el umbral |
| Hábito sugerido | 3 consultas `ORDER BY … LIMIT 1` | Escaneo si no hay índice | Índice `training_sessions (kind, local_date)` |
| Día pagado | `xp_log` por fecha | — | `xp_log_source (source, source_id)` ya existe |
| Serie corporal | `ORDER BY measured_on DESC LIMIT 90` | — | `UNIQUE (kind, measured_on)` la cubre |
| Escribir una sesión | Una sentencia por serie | Límite de parámetros de D1 | Un `INSERT … SELECT FROM json_each`, como el `.ics`; tope de 100 series |

Escrituras: una sesión de 20 series son ~22 filas más índices. El seed del bench se hace en local
(memoria: el límite de 100 000 filas escritas al día es de la cuenta y bloquea producción).

## Por dispositivo

Se prueba e instala en la tablet. Como sigue en la 5.4, el APK de la 5.7.7 es el primero con
Misiones y Calendario allí: el smoke de esos dos módulos entra en la prueba. El teléfono ya tiene
Calendario y se actualiza después, de una vez.

---

## Hallazgos

- **5.7.1** (2026-12-22). `domain::training` con 26 tests en `domain/tests/training.rs`. Los esperados de Epley, ritmo y tendencia salen de correr `estimated_1rm_g`, `_pace_s_per_km` y la media de `body_metric_series` de la v1; los de las metas, de sus tests (1812–1910). **Dependencia nueva en el dominio:** `uuid` 1.29 con solo la *feature* `v5` (la misma versión que ya usa el worker, compila a wasm: `cargo check --target wasm32-unknown-unknown` en verde), para `exercise_id`. **Detalle que el plan no fijaba:** el nombre que entra al v5 es `urn:grimoire:exercise:<clave>` con `NAMESPACE_URL`, como `urn:grimoire:ics:` de la 5.6; «Press Banca » da `95f169bb-b41f-5419-b7fe-3552cbaeaaa6` en Rust, en `uuid.uuid5` de Python y en `uuid` de npm. **Más estricto que la v1** (va en la fila 71): un campo de otra modalidad se rechaza aunque sea 0 o vacío; la v1 dejaba pasar `distance_m: 0` o `techniques: ""` en fuerza por ser falsos en Python. El ritmo también redondea mitades hacia arriba (fila 73: 0,5 s/km da 1, la v1 daba 0). Agregados que el plan no listaba pero necesita la 5.7.3: `validate_goal` (los topes de `StrengthGoalCreate`) y las constantes `TRAINING_DAY_XP` (5) y `STRENGTH_GOAL_XP` (50). Las claves de los grupos musculares son `legs`, `back`, `chest`, `shoulders`, `arms` y `core`.

- **5.7.2** (2026-12-22). `training::catalog` (47 ejercicios y 4 plantillas), `progression_hints`, `exercise_points`, `weekly_volume`, `best_month_days` y `best_week_kinds`; `achievements::earned_on_training_session` y `earned_on_strength_goal`, los siete de la palestra con su métrica en `PROGRESS` (fuera de `NOT_PORTED`), y `weekly_training_3` como séptima misión (`Metric::TrainingDays`), en el orden de la v1. 17 tests en `tests/training_progress.rs`, uno más en `achievements` y la misión en `tests/quests.rs`. El catálogo es la salida de correr `calistenia_catalog.py` (generado con un script, no a mano); la misma salida está en `tests/training_catalog_v1.json` y el test la compara entera. Está fuera de `tests/golden/` porque `golden_user` lee como golden todo lo que hay ahí. Los ids del catálogo salen de `exercise_id(nombre)`. Los esperados de la pista (02 a 10 de marzo), la curva (con `?limit=2`) y el volumen (3 semanas que cruzan el año, hoy 2027-01-06 con `_today` parcheado) salen de ejecutar la v1 sobre una base temporal. **Cambio sobre el plan, con el «sí» de Johan:** la misión y las métricas nuevas rompían dos `match` de `worker/src/quests.rs` y el literal de `Metrics` en `worker/src/achievements.rs`. Allí van en **0** hasta la 5.7.4: hasta entonces `GET /quests` muestra «Tres días de palestra» con progreso 0 (ningún dispositivo lo ve: no se despliega hasta la 5.7.7), y la suma de entrenamiento del test de reclamos es `unimplemented!`. `quest_devotee` no cambia. Dos sesiones del mismo día en la pista se ordenan por id (UUID v7, la última primero); la v1 dependía del orden de la consulta. **Para la fase 4:** `validate_session` rechaza un campo de otra modalidad aunque venga en 0 o vacío (fila 71), así que la migración debe pasar a `NULL` `distance_m = 0`, `cardio_kind`, `intensity` y `techniques = ''` de las sesiones que no son de su modalidad antes de validar; también traducir `muscle_group_id` a su clave (fila 74) y darle a cada ejercicio el v5 de su nombre (decisión 3).
- **5.7.3** (2026-12-22). Migración `0012_training.sql` y `worker/src/training.rs` con las siete rutas de escritura y 21 tests contra SQLite (las sentencias reales, con claves foráneas). La parte que decide (`plan_session`: día ya pagado, metas que sella esta sesión, logros) la usan igual el handler y los tests. Agregados al dominio, con test: `session_xp` (5 del día si no estaba pagado + 50 por meta) y `validate_body_metric`. **Cómo queda el pago:** lo decide el SQL (`INSERT … WHERE NOT EXISTS … RETURNING amount`) y la respuesta suma lo que de verdad se insertó, así que dos sesiones del mismo día que se cruzan pagan una vez; `users.xp` suma solo los ids de `xp_log` de la petición. Las series van en un solo `INSERT … SELECT FROM json_each`, como la importación de Calendario. Los logros se evalúan con el nivel que deja la sesión. **Detalles que el plan no fijaba:** un índice más, `strength_goals (exercise_id)`, para las metas abiertas que toca una sesión; `habit_mark_id` sin `habit_id` da 422 y un `habit_id` que no existe, 404; `POST /training/goals` devuelve el progreso calculado en SQL (MAX y COUNT por `training_sets_exercise`; un test lo compara con `goal_progress`); instalar el catálogo da 201 si crea alguno y 200 si ya estaban todos. `curl` local con token desechable: 401 sin token; 422 (id que no es el v5 del nombre, fecha de mañana, peso negativo, medida 0); 404 (ejercicio inexistente en una serie y en una meta); 201 y 200 al repetir ejercicio, meta, sesión y medida (la segunda medida del día corrige: mismo id, 82 000); 204 dos veces en `DELETE` de sesión y de meta (la meta sellada quedó archivada); catálogo 47 creados y luego 0. La sesión de 20 series contra una meta de 100 kg pagó 55, la selló y desbloqueó `first_session` y `first_strength_goal`; sus reintentos, 0. `EXPLAIN QUERY PLAN`: todas las lecturas y escrituras van por índice; la única excepción es que el *upsert* del catálogo recorre `exercises` para la clave foránea `progresses_from_id` (tabla de ~50 filas, acción que se hace una vez). **No se pudo hacer como dice el plan: la CPU con `wrangler tail` local.** `wrangler tail` (4.156) solo se conecta a un worker desplegado, no a `wrangler dev`. Lo único medible en local es el tiempo de pared: `POST /training/sessions` con 20 series tardó 51, 69 y 72 ms (estado: ~46 filas leídas; escritura: 53 leídas y 65 escritas). Incluye la E/S de la D1 local, así que no es la CPU. Johan aceptó el 2026-12-22 medirla en producción en la 5.7.7, que ya la lista. Los datos de prueba quedaron solo en la D1 local.
- **5.7.4** (2026-12-22). Lecturas en `worker/src/training.rs`: `GET /training` (un `batch` de 10 sentencias: rúbrica, 8 sesiones con sus series y `next_cursor`, ejercicios, metas con progreso, plantillas disponibles, pistas, volumen de 10 semanas, los 6 ejercicios con más series en 90 días y hábito sugerido), `GET /training/sessions?cursor=día,id` (50 por página, `(local_date, id) < (?, ?)` por `training_sessions_date`, como `GET /tasks/history`), `GET /training/exercises/{id}/progress` y `GET /training/body-metrics?kind` (90 medidas con tendencia y el total del tipo; sin `kind`, el peso). Cada sesión trae `habit_marked` (existe su `habit_mark_id` en `habit_logs`). La suma real de `weekly_training_3` en `GET /quests` y el reclamo (`COUNT(DISTINCT local_date)`), y los cuatro contadores de la palestra en `GET /achievements` (mejor mes y mejor semana ISO en SQL; un test los compara con `best_month_days` y `best_week_kinds`): fuera los ceros de la 5.7.2 y el `unimplemented!`. Los logros de metas al sellar ya salían de la sesión (5.7.3): ninguna otra ruta sella. El backfill de los logros de la palestra queda anotado en el ADR 0006. Agregado al dominio, con test: `available_templates`. **Detalles que el plan no fijaba:** el parámetro es `cursor` (como Tareas), no `before`/`before_id`; el seed es `scripts/bench_seed_training.py` (aprobado), no `bench_seed.py`, para no cambiar la secuencia del de hábitos; la curva lee todas las series del ejercicio y agrupa por día en Rust (Epley tiene que salir del dominio), con un `ponytail:` por si un ejercicio pasa de ~2 000 series; `FEATURED_EXERCISES`, `VOLUME` y la pista usan `CROSS JOIN` para empezar por las sesiones de la ventana, porque sin estadísticas el planificador empezaba por `training_sets` y las recorría todas. **Seed** (455 sesiones, 9 270 series, 300 medidas, 5 metas, solo en la D1 local): `GET /training` leía **21 423 filas**: pistas 9 743, metas 7 004, destacados 1 903, volumen 1 893, hábito sugerido 463, resto 417. **Migración 0013** (aprobada): índice `training_sets (exercise_id, weight_g)` con el mejor peso por `ORDER BY weight_g DESC LIMIT 1` y el conteo solo en las metas de 0 kg (`qualifying_sets` es `null` en las demás); `training_sets_exercise` se quita porque su prefijo lo cubre (`EXPLAIN`: curva, sucesores, metas y las claves foráneas del catálogo van por el nuevo); índice parcial `training_sessions_habit (kind, local_date) WHERE habit_id IS NOT NULL`; y la pista mira solo los últimos 90 días (fila 77). **Arreglo propio:** el último `JOIN` de la pista buscaba las series por `exercise_id` (toda la historia del candidato) en vez de por la sesión; con `+t.exercise_id` va por la clave primaria, de 4 966 a 1 654. **Después:** **6 711 filas**: destacados 1 903, volumen 1 893, pistas 1 654, metas 841, resto 417, hábito sugerido 3. Tiempo de pared 134–142 ms la primera petición y 53–54 ms después; `/training/sessions` 1 060–1 455 filas por página (30–57 ms), `/progress` del ejercicio con más series (898) 2 497 (26–41 ms), `/body-metrics` 390, `GET /quests` 17. **Johan aceptó las ~6 700** en vez de juntar destacados, volumen y pistas en una sola lectura del worker: eso baja lecturas de D1, que no son el límite (5 M al día; ~750 aperturas diarias con este seed), y sube la CPU, que sí lo es (10 ms), al deserializar ~1 300 filas crudas en wasm. Las tres lecturas grandes van por ventanas fijas (90 días, 10 semanas) y no crecen con el historial, y el seed es pesimista (~33 series por sesión de fuerza frente a ~20). **Para la 5.7.7:** si la CPU de `GET /training` en producción pasa de 10 ms, las salidas son acortar ventanas o partir la respuesta, no juntar las lecturas en el worker. `curl` local con token desechable: 401 sin token; 422 (cursor sin coma, id que no es UUID, fecha 2026-13-01, `kind=altura`, id de ejercicio que no es UUID); 404 (ejercicio inexistente en `/progress`); 200 en las cuatro rutas. La bitácora entera por cursor: 458 sesiones en 9 páginas, sin huecos ni repetidos y en orden. Los logros de la palestra del seed salen con progreso 1,0 sin desbloquear, porque el seed escribe directo en la base: es el caso que cubre el backfill. **Visto y sin arreglar, preexistente (no es de Entrenamiento):** `GET /achievements` lee ~11 800 filas con los seeds locales, ~10 000 de ellas por `COUNT(*)` de `habit_logs`; se revisa aparte.
- **5.7.5** (2026-12-22). `api/training.ts` (consultas, `exerciseId` con el v5 de la 5.7.1, `planSession` y `applyTrainingQueue`) y la primera mitad de `pages/Training.tsx`, con 13 tests. Borrar usa `confirm({ danger: true })`, que por dentro es el `HoldButton`. **Las capturas mostraron lo que los tests no:** (1) «ENTRENAMIENTO» se cortaba en el teléfono (337 px a 34 px, hay 285): un título con una palabra de 13 letras o más baja a 28 px, 278 px (DESIGN_SYSTEM.md, decidido por Johan); (2) en la tablet el campo Ejercicio quedaba en ~70 px, porque la tabla de series de la v1 no cabe en `max-w-md`: `Modal` tiene ahora `wide` (`lg:max-w-2xl`); (3) «8,4 t» se partía en dos líneas; (4) los km salían con punto junto a toneladas con coma; (5) «1 series». **Cambio sobre el plan, con el «sí» de Johan:** `['training']` va a disco, sin las páginas de la bitácora ni las curvas, para abrir la vista y el formulario tras reiniciar sin señal; Calendario sigue sin guardarse. Una serie a medias se avisa en vez de descartarse (fila 78). Probado en el navegador contra `wrangler dev`: sesión asentada sin conexión, que aparece en la rúbrica y la bitácora y al volver sube en orden (ejercicio 201, sesión 201, marca 200); borrar da 204; «Ver más» trae 58 filas; reiniciar con `/training` caído muestra las 8 guardadas y abre el formulario. Tras recompilar `app/dist` hay que reiniciar `wrangler dev`: sigue con la lista de archivos vieja y responde 500 o 401 a los nuevos. En la D1 local quedan el ejercicio de prueba y su marca de hábito.
- **5.7.6** (2026-12-22). La segunda mitad de la página: curva con las fichas, Calistenia (instalar fuera de la cola, pistas), volumen por grupo, metas con `GoalModal` y medidas con `BodyMetricModal`. En `api/training.ts`: `planGoal`, `metricRequest`, `applyMetricQueue` y las metas en `applyTrainingQueue`. Los colores de `MUSCLE_GROUPS` son los hex de la v1, que ya eran los de `--gr-cat-*` (ninguno es el dorado); el de la meta en curso, `--gr-arcane`, también era el mismo. **Vista optimista:** una meta en la cola sale con «—» y «El progreso llega al sincronizar» (`best_weight_g: null`, no 0). La medida sí recalcula su tendencia en el cliente: es la media de 4 de `body_trend`, sin datos que falten. **Más estricto que la v1:** el formulario de medidas no acepta una fecha futura (el servidor sí). **Las capturas mostraron:** Metas y Métricas se salían del teléfono (la fila de fichas ensanchaba la rejilla; `grid-cols-1`), «Meta alcanzada» recortaba el objetivo (baja de línea en el teléfono), «33 series» partido en la bitácora y el eje corporal con punto decimal junto a cifras con coma. La curva y las medidas no van a disco: sin señal tras reiniciar lo dicen. 6 tests nuevos. Probado en el navegador contra `wrangler dev`: sin conexión, una meta con ejercicio nuevo y dos pesos el mismo día (queda uno, 301 medidas); al volver suben en orden (201, 201, 201, 200); retirar la meta da 204; reinstalar el catálogo, 200 con «0 nuevos · 47 ya estaban». La primera instalación desde la interfaz queda para la 5.7.7. En la D1 local quedan el ejercicio «Meta prueba 576» y un peso de hoy.
- **5.7.7** (2026-12-22). Migraciones 0012 y 0013 en la D1 de producción, `wrangler deploy` (versión `0721fd08`) y APK de release en la tablet, instalada encima de la 5.4 con la sesión y los datos intactos. **En la tablet, contra producción:** Misiones, minicalendario y Calendario abren; el catálogo se instala desde la interfaz (47 nuevos); una sesión desde la plantilla «Nivel 0 — base» marcó el hábito y desbloqueó «Primer asalto»; con la meta declarada, una segunda sesión en modo avión salió como «1 pendiente» y al volver subió y selló la meta. El XP del día subió 75 = 20 (hábito) + 5 (el día, una vez con dos sesiones) + 50 (meta). Dos pesos el mismo día dejan una medida. Al borrar la sesión el hábito sigue marcado. **CPU** (`wrangler tail`, ms, en orden de llegada): `GET /training` 21, 19, 22, 12, 11 en los primeros minutos tras el deploy y luego 2–8 (161–573 filas); `POST /training/sessions` 22 (16 series) y 33 (1 serie) al principio, y **4 y 6 con 20 series** en caliente (estado: 52–53 filas); instalar el catálogo 8 (188 leídas, 94 escritas); curva 1–5; medidas 1–6 salvo la primera (18). `GET /habits` hace lo mismo (19 → 3–8), así que lo alto parece el arranque en frío y no la ruta; ninguna petición falló. **Sin medir:** la página 2 de la bitácora, y la CPU de `GET /training` y de la curva con historial largo (el seed local leía 6 711 y 2 497 filas): producción solo tenía datos de prueba y sembrarla gastaría la cuota de escrituras. Se mide en la fase 4, con los datos migrados; si pasa de 10 ms en caliente, acortar ventanas o partir la respuesta. **Arreglo:** el aviso del catálogo salía cortado en la tablet («0 ya esta…»); ahora dice «47 ejercicios nuevos» o «Ya estaba completo». Está en el código, no en el worker ni en el APK desplegados: sale con el próximo release. **Datos de prueba en producción:** se borraron las cuatro sesiones y la marca del hábito; quedan el catálogo, el ejercicio «Press prueba», su meta sellada, un peso de hoy, dos logros de la palestra y 55 XP. El teléfono queda en la 5.6.

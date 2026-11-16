# Fase 5.2 — Estadísticas de punta a punta

**Estado: plan aprobado por Johan el 2026-11-16** (decisiones 1 y 4 con la opción propuesta).

Depende de: hábitos, tareas, pomodoro y XP (fase 2); `cadence::scheduled_on` y las rachas del
dominio; `GET /habits` (racha por hábito) y `GET /habits/heatmap` (371 días, caracterización,
diferencia 9); los gráficos ya portados en la fase 1 (`XPBarChart`, `MoodEnergyLine`,
`CategoryRadar`, `ProjectHoursBar`, `HabitHeatmap`) y `Card`, `Figure`, `Segmented`, `SectionBand`,
`PageHeader`.

Objetivo: la pestaña Estadísticas de la v1 en la v2. Es de solo lectura: no escribe nada ni pasa
por la cola.

Cada tarea es una sesión de agente. Al terminar: verificación de `AGENTS.md` en verde, un commit
por tarea (`fase-5: <tarea>`) y una línea en «Hallazgos» si apareció algo.

---

## Lo que hace la v1

`backend/routers/stats.py` (145 líneas) y `frontend/src/pages/Stats.tsx` (147):

- `GET /stats?period=week|month|year` (otro valor: 422). Inicio del periodo: hoy − 6, − 29 o
  − 364 días; fin: hoy.
- Del periodo: `xp_total` y `xp_by_day` (todos los días, con 0 si no hubo XP);
  `habits_completed` (marcas), `habits_possible` (`scheduled_occasions`) y `habits_rate`
  (porcentaje, un decimal); sesiones y minutos de pomodoro completados; tareas cerradas;
  `xp_by_category` (XP de fuente `habit` por la categoría actual del hábito); medias y serie de
  energía y ánimo de los check-ins.
- Sin periodo: `top_streaks` (racha actual de los 5 hábitos activos con más racha, con color y
  frecuencia), `hours_by_project` (horas de pomodoro por proyecto **de siempre**) y `heatmap`
  (marcas por día, 365 días).
- `scheduled_occasions(start, end)`: por hábito activo, desde `max(start, creado)`. Diario: días
  programados del rango. Semanal: semanas ISO tocadas × `target_per_week`. Test de la v1
  (`test_habits_possible_counts_only_the_occasions_a_habit_asked_for`): un L–V da 5 en una
  semana; un 2×/semana, 2 o 4 según cuántas semanas ISO toque la ventana.
- Página: cabecera con el periodo, la rúbrica (cuatro cifras y el XP diario), tres paneles
  (energía/ánimo/XP, radar de categorías, horas por proyecto con las rachas vivas) y el pozo con el
  mapa de 12 meses y dos cifras.

## Decisiones

1. **Check-ins.** La v2 no tiene la tabla. Propuesta: `GET /stats` no devuelve `avg_energy`,
   `avg_mood` ni `mood_energy`, y el panel muestra solo el XP del periodo con una nota («Energía y
   ánimo llegan con los check-ins»). Se completa cuando se porten. Alternativa: portar antes los
   check-ins (tabla, `POST`, `EnergyCheckin` ya está), que no están en el orden de la fase 5.
2. **Rachas y heatmap no salen de `/stats`.** La página lee `['habits/list']` (ya trae `streak`,
   `color` y `frequency`) y `['habits/heatmap']` (ya persistidas). Así `/stats` no carga las
   marcas, que es lo que cuesta CPU en `GET /habits`, y el heatmap sigue con 371 días.
3. **Día local del XP.** `xp_log` no tiene `local_date`. Igual que el resumen del diario
   (decisión 8 de la fase 2): rango de `created_at` y agrupación por `date(created_at, '-5
   hours')`. Bogotá no tiene horario de verano, así que el desfase fijo es exacto. Marcas,
   pomodoros y tareas usan sus columnas locales (`local_date`, `completed_on`).
4. **Numerador de la tasa.** En la v1, `habits_completed` cuenta las marcas de todos los hábitos,
   archivados incluidos, y `habits_possible` solo los activos: la tasa puede pasar de 100 %.
   Propuesta: contar solo marcas de hábitos activos, como el denominador. Va a la tabla de
   diferencias de `caracterizacion-v1.md`.
5. **Lo demás, igual que la v1:** horas por proyecto de siempre (no del periodo); XP por categoría
   con la categoría actual, archivados incluidos; tareas por `completed_on`.

## 5.2.1 — Casos de la v1

Leer `stats.py` y `scheduled_occasions` y anotar como tabla en este archivo («Hallazgos») los
casos que serán tests de la 5.2.2: inicio de cada periodo, días rellenos de `xp_by_day`,
ocasiones (L–V en una semana = 5; 2×/semana = 2 o 4; hábito creado a mitad del periodo; semanal
creado en domingo), tasa con 0 posibles = 0 y redondeo a un decimal.

## 5.2.2 — Dominio

- `stats.rs`: `period_start(period, today)`, `scheduled_occasions(&[HabitCadence], start, end)`,
  `fill_days(start, end, &[(NaiveDate, i64)])` y `rate(completed, possible)`.
- Tests: los de la 5.2.1. Nota: el redondeo a un decimal de Rust y el de Python pueden diferir en
  un empate de la última cifra (`round` de Python es al par); no se persigue.

## 5.2.3 — Worker

- `GET /stats?period=` (con token; período inválido → 422): un `batch` con XP del periodo por día,
  marcas de hábitos activos, hábitos activos (para las ocasiones, sin marcas), pomodoros
  completados, tareas cerradas, XP por categoría y horas por proyecto.
- Test de `grimoire-worker` contra SQLite con las consultas.
- **CPU:** se mide en producción tras el deploy con el bench (21 hábitos), con `period=year`. Si
  pasa de 10 ms en caliente, se para y se anota.

Terminado: verificación de `AGENTS.md` en verde y `curl` local con token desechable de los tres
periodos.

## 5.2.4 — App

- `app/src/api/stats.ts`: query `['stats', period]`, persistida (`PERSISTED_QUERIES`) e
  invalidada con lo demás al vaciar la cola.
- `pages/Stats.tsx`: port de la página de la v1. Teléfono: una columna, `Segmented` arriba;
  `lg:`: los tres paneles en fila como la v1. Ruta `/estadisticas` (sale de `PENDIENTES`).
- Tipo `Stats` sin `heatmap`, `top_streaks` ni los campos de check-ins (decisiones 1 y 2).
- Test de la página con datos de ejemplo: cifras de la rúbrica, cambio de periodo y rachas vivas.

Terminado: `npm run typecheck && npm test && npm run build`, y capturas en el teléfono (≈393×852)
y la tablet horizontal (≈1280×800) en `docs/capturas/`, mirando que las cifras cuadran con los datos.

## 5.2.5 — Deploy y cierre

- Con el «sí» de Johan: `npm run build` y `wrangler deploy`; CPU de `GET /stats` con `wrangler
  tail`. APK de release en la tablet y el teléfono (`install -r`).
- `ROADMAP.md`: Estadísticas tachado en el orden de la fase 5.

Terminado: la pestaña en los tres dispositivos y la CPU anotada.

---

## Hallazgos

- **5.2.1 y 5.2.2** (2026-11-16). Casos de la v1, como tests de `domain/tests/stats.rs`:

  | Caso | Entrada | Salida |
  |---|---|---|
  | `Period::parse` | `week`/`month`/`year` · `SIGLO` | el periodo · `None` (422) |
  | `period_start` (hoy 2026-11-16) | semana/mes/año | 11-10 / 10-18 / 2025-11-17 |
  | L–V creado hace 60 días | cualquier ventana de 7 días (fin dom, mié, sáb) | 5 |
  | 2×/semana | lun–dom · mié–mar | 2 · 4 |
  | diario creado el jueves | lun–dom | 4 |
  | creado tras el periodo | — | 0 |
  | L–V creado el sábado | lun–dom | 0 |
  | 3×/semana creado el domingo | lun–dom | 3 (la meta entera, como la v1) |
  | `fill_days` | 2 días con XP en una semana · un año vacío | 7 filas con ceros · 365 |
  | `rate` | 0/0 · 2/3 · 5/4 | 0 · 66,7 · 100 |

  `scheduled_occasions` no reutiliza `habits::total_units`: esa tiene piso de 1 (un L–V creado
  el sábado pediría 1 el fin de semana) y cuenta semanas sin multiplicar por la meta. `rate`
  reutiliza `completion_rate` (mitades al par, como `round` de Python, y tope en 100) y da 0 sin
  ocasiones. Filas 52 y 53 en `caracterizacion-v1.md`. Tests: 108 del dominio (8 nuevos).
- **5.2.3** (2026-11-16). `GET /stats` en `worker/src/stats.rs`: un solo viaje a D1 (`batch` de 7
  sentencias), sin cargar marcas. El día local del XP sale en SQL con `date(created_at, '-5
  hours')` y el rango `[inicio 05:00Z, fin+1 05:00Z)`. El diario lo hace por fila con `Intl`,
  pero eso, para un año de XP, son miles de llamadas. La cadencia se lee con
  `habits::cadence_of`, extraída de `Habit::cadence`, y el día de creación con `local_date_of`
  (una llamada por hábito activo). Las horas por proyecto redondean como `rate`, con mitades al
  par. En local, con un token desechable: los tres periodos responden, `SIGLO` da 422 y sin token
  401. `xp_by_day` tiene 7/30/365 filas que suman `xp_total`. Ocasiones y marcas recalculadas
  aparte en Python sobre la D1 local, iguales a la API: 2/134 (1,5 %), 121/447 (27,1 %) y
  3015/3460 (87,1 %). Tests: 52 del worker (5 nuevos: borde de medianoche local, categorías con
  archivados, marcas solo de activos, pomodoro/tareas/proyectos y redondeo de horas) y 108 del
  dominio.
- **5.2.4** (2026-11-16). `pages/Stats.tsx` en `/estadisticas`, con la query `['stats', period]`
  persistida. Rachas vivas (`liveStreaks`) desde `['habits','list',false]`, mapa y «Marcas en 12
  meses» desde `['habits','heatmap']`. Colores del radar, del catálogo de categorías. El panel de
  energía muestra «Energía y ánimo llegan con los check-ins.» y no duplica el XP diario, que ya
  está en la rúbrica. **Rúbrica a 34 px en el teléfono** (decidido por Johan, anotado en
  `DESIGN_SYSTEM.md`): a 44 px «ESTADÍSTICAS» mide 343 px y la cabecera de 393 px deja 285. A
  34 px son 265 px. Con 44 px tampoco caben «Calendario» (328 px), ni «Entrenamiento» (437; a 34
  px, 337), que se decide en su fase. Las capturas de `docs/capturas/fase-5-estadisticas-*` (D1
  local) cuadran con el `curl` de la 5.2.3: semana 40 XP · 2 · 1,5 %, y año 681 XP · 3015 ·
  87,1 %. El radar muestra «Otro» con 491 de 681 XP. Heredado de la v1, sin cambiar: «Constancia
  media» bajo el mapa de 12 meses es la tasa del periodo elegido, no la de 12 meses. El test de la
  página mockea `@number-flow/react`, porque happy-dom no actualiza su custom element. Tests: 224
  de la app (2 nuevos).
- **5.2.5** (2026-11-16). Desplegado con el «sí» de Johan: versión `70dbd9ea` (sin migraciones
  pendientes). **CPU** con `wrangler tail`, D1 de producción con el bench (21 hábitos):
  `GET /stats?period=year` dio 5, 5, 4, 7, 8 y 11 ms (mediana 6), y `period=week` 4, 7, 6, 8 y
  un pico de 28 ms. Cabe en los 10 ms. Los picos son de la misma clase que los de la fase 0 y
  `/habits`, a vigilar como errores 1102 (`ROADMAP.md`). **Tablet (SM-P620):** release con la
  huella `e744e9a0…8bf8cc9`, `install -r`. Semana: 265 XP · 10 · 6,9 % · 4 tareas. Año: 1354 XP,
  igual al XP total del usuario que muestra el Inicio, y 3042 · 87 %. Las horas por proyecto son
  de siempre: «Hfjsjs» tiene barra aunque la semana marque 0 m de foco, como en la v1. El título
  cabe a 44 px en la tablet horizontal. **Pendiente: el teléfono** (no estaba conectado), junto
  con el release de Logros.

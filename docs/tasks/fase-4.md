# Fase 4 — Cambio: migración de la v1

**Estado: plan aprobado por Johan (2026-12-23).**

Depende de: la fase 3 y la fase 5 en los dos dispositivos, cumplidas. **Cambio hecho el 2026-12-27; queda
la 4.5.**

Objetivo: los datos reales de la v1 en producción, verificados contra la v1, y la v1 en solo lectura.
Las reglas de conversión están en el ADR 0006; aquí va lo que salió de contar los datos reales y el
orden de trabajo.

Cada tarea termina con la verificación de `AGENTS.md`, un commit (`fase-4: <tarea>`) y una línea en
«Hallazgos». Nada remoto sin el permiso de Johan en el punto marcado con ⛔. **Ni los datos reales ni
el SQL generado entran al repo**, y los scripts imprimen conteos, nunca textos ni montos.

---

## Lo que hay en la v1 (copia del 2026-12-23)

`integrity_check` = `ok`. Último registro: 2026-11-14.

| Tabla | Filas | Destino |
|---|---|---|
| `users` | 1 (XP 2015 = suma de `xp_log`; nivel 4, el mismo que calcula la v2; 0 vidas) | La fila de usuario de la v2 |
| `habits` / `habit_logs` / `habit_categories` | 21 / 70 / 7 | Iguales |
| `projects` / `tasks` / `checklist_items` | 10 / 95 / 320 | Iguales, más 3 proyectos recreados (decisión 5) |
| `pomodoro_sessions` | 23, todas con `finished_at` | Igual |
| `diary_entries` | 10, 4 vacías | 6 (decisión 4) |
| `daily_checkins` | 6, sin notas | Tabla nueva (decisión 2) |
| `quests` | 62, ninguna reclamada | Nada; 3 reclamos salen de un respaldo (decisión 3) |
| `achievements` | 34, 4 desbloqueados | `unlocked_at` de esos 4 |
| `accounts` / `ledger_categories` / `category_budgets` / `savings_goals` / `ledger_entries` | 1 / 8 / 7 / 1 / 7 | `ledger_*` |
| `exercises` | 47, todos del catálogo | `exercises`, con el v5 del nombre |
| `body_metrics` | 1 | Igual |
| `muscle_groups`, `routine_templates`, `routine_template_items` | 6 / 4 / 22 | Nada: son constantes del dominio (fila 74) |
| `xp_log` | 134 | Igual |
| `calendar_events`, `training_sessions`, `training_sets`, `strength_goals`, `weekly_reviews`, `ledger_month_reviews` | 0 | Nada |

Los conteos que el ADR 0006 pedía antes de escribir (Erario, niveles, sesiones sin fin) dan todos 0.
Sin destino y se dejan: `users.obsidian_vault_path`, `users.weight_unit` (`kg`) y los íconos.

## Decisiones

Aprobadas por Johan el 2026-12-23.

1. **Las fechas sin microsegundos están en UTC; las demás, en hora de Bogotá.** El ADR 0006 suponía
   que todas eran de Bogotá. Las que escribió la app llevan microsegundos y hora local; las que puso
   `CURRENT_TIMESTAMP` no los llevan y son UTC. Pruebas: el check-in del 2 de julio tiene `created_at`
   2026-07-03 03:44:03; y las 87 tareas y 8 proyectos de las 22:05:08 del 19 de septiembre se
   insertaron justo después de un respaldo cuyo nombre dice 22:04:25 y cuyo archivo es de las 17:03
   locales. `local_date` sale de la fecha ya pasada a Bogotá. Ninguna marca cambia de día.
2. **Check-ins:** migración `0015` con `daily_checkins` (`id`, `local_date` único, `energy` y `mood`
   de 1 a 5, `note`, `created_at`), sin API ni interfaz. Es la excepción a «nada de andamiaje»: tiene
   datos reales desde el primer día.
3. **Misiones cobradas:** la v1 purga las viejas, así que los 3 reclamos se leen del respaldo
   automático `grimoire-auto-20261020-024423.db`: `daily_habits_3` y `daily_task_2` del 2026-08-16, y
   `weekly_habits_15` de la 2026-W33. Sus pagos en `xp_log` llevan
   `mark_id` = `quest:<plantilla>:<periodo>` y `source_id` = la plantilla.
4. **Diario:** las 4 entradas vacías no se migran. No pagaron XP.
5. **Proyectos borrados:** se recrean Ondas y Fluidos, Astrofísica Extragaláctica y Álgebra Lineal 1
   (Honores), en estado `closed`, desde `grimoire-fusion-20260810-210603.db`. Así 14 sesiones (11
   completadas, 330 min) conservan su proyecto. **Reemplaza** la regla del ADR 0006 de pasarlas a
   `NULL`. Si aparece otro proyecto colgante, el script se detiene.
6. **Se migra a una D1 nueva, no se vacía la actual.** El `ROADMAP.md` decía vaciarla. Con una base
   nueva y el cambio de `database_id` (runbook, sección B; ensayado en la 3.3), la base de hoy queda
   intacta y volver atrás es un deploy. Hay que cambiar también la base que exporta la Action de
   respaldo. La vieja se borra después, con el «sí» de Johan.
7. **Vidas:** se copian las 0 vidas, con `settled_through` = `last_streak_eval` − 1 (2026-11-04),
   porque en la v1 esa fecha significa «evaluado hasta ayer». Sin penalización: la v2 mira 14 días
   atrás y la última marca es del 19 de septiembre.

### Reglas del script que salieron de los datos

- **Marcas ↔ XP:** las 70 casan por hábito y fecha, con 0,018 s de diferencia máxima. Tolerancia: 1 s,
  el par más cercano. Quedan 12 entradas sin marca (6 positivas y 6 negativas, del 17 de junio), que
  se copian sin `mark_id`.
- **Tareas ↔ XP:** las 5 hechas casan una a una (0,006 s): `grant_id` de la tarea = `mark_id` del pago.
  15 pagos son de tareas borradas: se copian con `source_id` en `NULL`.
- **Diario ↔ XP:** por `source_id`; los 2 que no lo tienen, por `updated_at` o por la fecha de la
  entrada, **solo entre las escritas**. Ojo: el pago del 5 de julio es de la entrada del 10 de febrero
  (escrita ese día), no de la del 5 de julio, que está vacía.
- **Pomodoro:** `mark_id` = id nuevo de la sesión, como lo escribe la v2.
- **Check-in y día de libro:** `source_id` = la fecha local del pago.
- **`rank`:** por columna, en el orden `position`, prioridad, vencimiento, id (`position` se repite en
  17 grupos). Ninguna clave termina en `0`.
- **Logros:** se espera que el backfill no desbloquee ninguno. Si alguno sale, se lista.
- **Ids:** v7 con la fecha de creación de la fila y aleatorios derivados de tabla e id viejo, para que
  repetir la corrida dé el mismo SQL.

---

## 4.1 — Migración `0015` y `scripts/migrate_v1.py`

- `0015_daily_checkins.sql`.
- El script (`python -I`) lee **copias**, abiertas en solo lectura: la base y los dos respaldos. Escribe
  el SQL fuera del repo y se niega si la ruta está dentro. Se detiene ante cualquier caso que el plan
  no cubra: moneda distinta de COP, FK rota desconocida, formato de fecha nuevo, valor fuera de rango.
- Quita las semillas que reemplaza (categorías de hábitos, partidas y arca).
- `scripts/test_migrate_v1.py` con una v1 **sintética** que tenga cada caso raro de arriba.

Terminado: el test pasa y el SQL carga en SQLite sobre las migraciones, con `foreign_key_check` vacío.

## 4.2 — Ensayo local y verificación

- `scripts/verify_migration.py` compara la v1 con la v2 migrada: conteos por tabla (con las diferencias
  de este plan, una por una), XP total y por fuente, marcas por hábito y día, minutos por proyecto,
  saldo de cada arca, gasto e ingreso por mes, y lo ahorrado en cada reliquia.
- Carga en una D1 local con `wrangler dev`: la API responde y las rachas y el nivel coinciden con la v1.
- **Johan mira** Inicio, Hábitos, Tareas, Diario y Erario en local, en 393×852 y 1280×800.

Terminado: cero diferencias sin explicar y el visto bueno de Johan.

## 4.3 — Teléfono al día

- ⛔ APK de release en el teléfono y smoke de Entrenamiento y Erario. Necesita el teléfono por USB.

## 4.4 — Día del cambio ⛔

Johan elige la fecha y no escribe en ninguna de las dos apps durante la ventana.

1. **¿Hay algo real en la v2 de hoy?** Se listan los registros de producción que no son `Bench` ni de
   prueba, y Johan dice qué se conserva. **Sin esa respuesta no se sigue.**
2. Colas vacías en el teléfono, la tablet y el PC. Dump de producción por la Action.
3. Cerrar la v1, copia final con `backup_v1.py` y otra corrida de los conteos: si algo cambió frente a
   la tabla de arriba, se explica antes de seguir.
4. D1 nueva, migraciones, import y `verify_migration.py` sobre su export. Son pocas filas, muy por
   debajo de las 100 000 escrituras diarias; se revisa lo ya gastado ese día UTC.
5. **Primero los tokens:** los tres rotados y `GRIMOIRE_TOKEN` borrado; con los viejos ya no se puede
   escribir. **Después** el `database_id` nuevo y `wrangler deploy`. Al revés, un dispositivo con el token
   viejo podría escribir en la base nueva. Con el 401, `TokenGate` borra las lecturas guardadas de la base
   vieja y pide el token; la cola se conserva, por eso tiene que estar vacía (paso 2). El token nuevo se
   escribe en cada dispositivo solo al terminar el deploy. APK de la 4.3 en la tablet.
6. Action de respaldo apuntada a la base nueva y una ejecución en verde.
7. La v1 queda en solo lectura y sin uso. Su tarea programada de respaldo se retira.

Vuelta atrás: el `database_id` anterior y `wrangler deploy`. Los datos de la v1 no se tocan en ningún
paso.

Terminado: los tres dispositivos leen y escriben sobre los datos migrados.

## 4.5 — Después del cambio

- CPU con `wrangler tail` y los datos reales, sobre todo `GET /habits` (llegó a 66 ms al abrir la app
  en la 5.8.7), y errores 1102 durante el primer mes.
- A los 30 días, con el «sí» de Johan, borrar la base vieja.

## Hallazgos

- **4.1** (2026-12-23). `0015_daily_checkins.sql`, `scripts/migrate_v1.py` y su test (13 casos sobre
  una v1 sintética). Sobre la copia real: 70 de 70 marcas y 5 de 5 tareas con su pago, 13 proyectos (3
  recreados), 6 entradas de diario, 3 reclamos, 134 filas de `xp_log`, ningún logro por desbloquear y
  llaves foráneas en orden. Dos corridas dan el mismo SQL (203 988 bytes).
- **4.1, límites del script:** se detiene si alguna tabla que hoy está vacía en la v1 llega con filas
  (sesiones de entrenamiento, eventos, revisiones, cierres), y si una racha *podría* alcanzar un logro:
  la acota, no la calcula. Solo importa si la v1 se vuelve a usar antes del cambio.
- **4.1, el respaldo diario falla si `main` va por delante de producción.** La Action clona `main` y
  `verify_dump.py` exige su última migración: el del 2026-12-22 falló porque la `0012` y la `0013`
  estaban en `main` sin aplicar. Regla: una migración se sube a `main` después de aplicarla en producción,
  o el mismo día antes del respaldo. **Los commits de la 4.1 quedan sin push hasta que producción tenga
  la `0015`.**
- **4.1:** `test_sin_ultima_migracion_falla` suponía que la última migración no crea tablas; fallaba
  desde la `0014`. Corregido.
- **4.1, producción** (2026-12-23, con el «sí» de Johan). Migración `0015` aplicada en la D1 de producción y
  los commits de la 4.1 en `main` después, por la regla del respaldo.
- **4.2** (2026-12-23). `scripts/verify_migration.py`: 28 comparaciones de tablas con SQL propio y, con
  `--api`, 9 entre las respuestas de la v1 y las de la v2. Sobre la copia real, cargada en una D1 local
  limpia: **sin diferencias**. Se probó con 9 daños a propósito (un día corrido, un pago suelto, cinco
  horas de más, un peso de más…) y los detecta todos.
- **4.2, dos diferencias esperadas entre las APIs**, escritas en el script: el cumplimiento no se compara
  (la v2 mira 90 días, fila 10; hoy da 0 % en todos los hábitos porque las marcas son anteriores), y
  «Buscador de designios» va en 3/10 donde la v1 dice 0, por los reclamos recuperados.
- **4.2:** capturas de Inicio, Hábitos, Tareas, Diario y Erario en 393×852 y 1280×800, sin errores de red
  ni de página. No van al repo: tienen datos reales. **Falta el visto bueno de Johan.**
- **4.2:** `wrangler d1 export --local` no admite `--persist-to`. La D1 local se copia con la API de backup de
  SQLite; el script acepta el `.sql` de un export remoto o un archivo SQLite.
- **4.2:** visto bueno de Johan (2026-12-23). **Terminada.**
- **4.3** (2026-12-23). El teléfono (Infinix X6831) ya tenía el release de la 5.8.7, instalado el 2026-12-22 a las
  22:05: el SHA-256 del APK instalado es el del compilado en el repo. Abre con la sesión puesta, y
  Entrenamiento y Erario cargan contra producción. **No se probó escribir** (registrar una sesión, un
  asiento, la cola sin conexión).
- **4.3, defecto visual:** en el teléfono, el título «ENTRENAMIENTO» se salía de su tarjeta (26px) y
  «ESTADÍSTICAS» también (13px). La pantalla mide 360px, no los 393 de las capturas. Corregido en
  `theme.css` y medido en el navegador a 360, 392, 393 y 1280px. APK de release instalado en el teléfono el
  2026-12-23; **falta mirarlo en su pantalla y la tablet sigue con el APK de la 5.8.7.**
- **4.3, `npm test` terminaba en error** desde los tests de Erario, con los 309 en verde: `happy-dom` deja
  suelta la promesa `finished` al cancelar una animación. Corregido en `Erario.test.tsx`.
- **4.4, paso 1, adelanto** (2026-12-23). Lo que hay en producción, en solo lectura: 6 tareas, 1 proyecto, 1
  entrada de diario, 4 eventos, 9 sesiones de 1 minuto, 21 hábitos `Bench` o de prueba, 1 revisión y 1
  reliquia, todos con nombre o contenido de prueba, y una medida de peso del 2026-12-22. **Johan confirmó que
  también es de prueba: nada de producción pasa a la base nueva.** Fecha del cambio: 2026-12-27
  (estaba prevista para el 24 y no se hizo).
- **4.4** (2026-12-27). Respaldos previos en verde: la v2 por la Action y la v1 en la Release `v1-2026-12-27`.
  Copia final de la v1 con `integrity_check` = `ok` y los mismos conteos de la tabla de arriba.
- **4.4, base nueva:** `grimoire-prod` (`ca927617-…`), 15 migraciones y un import de 779 consultas con 2 713 filas
  escritas. Sobre su export, `verify_dump.py` pasa y `verify_migration.py` da 28 de 28 iguales. La comparación
  con `--api` no se repitió: es la de la 4.2, con los mismos conteos.
- **4.4, cambio:** los tres tokens rotados (Johan confirmó 401 con los viejos; `GRIMOIRE_TOKEN` ya no existía) y
  después el deploy, versión `79a9855a`. `/health` 200 y `/user` sin token 401.
- **4.4, dispositivos:** el teléfono ya tenía el APK de la 4.3; la tablet se actualizó con `install -r`. Johan
  revisó las vistas en los tres y los dos títulos en el teléfono. Llegaron 15 marcas, de 15 hábitos distintos,
  cada una con un solo pago, y `users.xp` = `SUM(xp_log.amount)`. **Que vinieran de los tres dispositivos y
  que unas se hicieran en modo avión lo dice Johan:** la base no guarda el origen.
- **4.4, al abrir la app** `settled_through` pasó del 2026-11-04 al 2026-12-24, sin penalización, como
  preveía la decisión 7.
- **4.4, respaldo:** la Action apunta a `grimoire-prod` y pasó en verde. La Release mensual no se ha
  probado con el nombre nuevo: la primera es la del 2027-01-01. La tarea «Grimoire respaldo v1» quedó
  deshabilitada, sin borrar.
- **4.4, el nombre de la base estaba en más sitios:** `wrangler d1 … grimoire --local` falla con el `wrangler.toml`
  nuevo. `AGENTS.md`, los seeds y `replay_golden.py` usan ahora el binding `DB`, y `bench_seed.py` apunta a bench.
  La D1 local va por `database_id`: la de desarrollo empieza vacía y hay que aplicarle las migraciones.
- **4.4, vuelta atrás:** desde la primera marca, volver a la base vieja (`7295c42d-…`, intacta) pierde lo escrito.

# Fase 5.6 — Calendario

**Estado: terminado el 2026-12-16** (plan aprobado por Johan ese mismo día, decisiones 1 a 5 con la opción propuesta). Pendiente: la APK en la tablet.

Depende de: marcas de hábitos (`habit_logs.local_date`), tareas (`due_date`, `completed_on`),
pomodoros (`local_date`, `finished_at`), la cola sin conexión (ADR 0008) y los componentes ya
portados: `MiniCalendar`, `MoonPhase` (`MoonDisc`, `moonPath`, …), `Segmented`, `SectionBand`,
`Card`, `Modal`, y `monthCells`, `toRoman`, `fmtTime` y `DOT_COLORS` de `utils.ts`. La ruta
`/calendario` ya está en la barra lateral, en «Más» y en la paleta de comandos.

Objetivo: la página Calendario de la v1. Incluye la vista de mes con puntos por día (eventos,
hábitos, tareas hechas y vencimientos), la de semana con eventos y pomodoros por hora, el panel
del día y el de la luna, y crear, editar y borrar eventos con repetición diaria o semanal.
También importar un `.ics` (el horario de clases) y, si se aprueba la decisión 5, el
minicalendario del Inicio.

Por dispositivo: se prueba e instala en la tablet. El teléfono se actualiza después, de una
vez. Antes de empezar, la tablet sigue con el release de la 5.4.

Cada tarea es una sesión de agente. Al terminar: verificación de `AGENTS.md` en verde, un commit
por tarea (`fase-5: <tarea>`) y una línea en «Hallazgos» si apareció algo.

---

## Lo que hace la v1

`backend/routers/calendar.py` (172 líneas), `backend/ics.py` (234), `models.CalendarEvent`,
`frontend/src/pages/Calendar.tsx` (454) y 5 tests en `test_api.py` (130, 212, 235, 244, 1542).

| Pieza | v1 | En la v2 |
|---|---|---|
| Modelo | `calendar_events`: título, categoría, color hex, `start_dt` y `end_dt` *naive*, notas, `recurrence` (`none`, `daily`, `weekly`), `recurrence_until` (fecha) e `ics_uid` | Igual, con UUID y hora de pared (decisión 1) |
| `GET /calendar/events?start&end` | Expande las series dentro de la ventana; sin ventana devuelve los maestros | `GET /calendar?from&to` con todo lo del mes (decisión 4) |
| `GET /calendar/events/{id}` | El maestro sin expandir, para no editar una repetición con su fecha (bug ya arreglado) | No hace falta: cada ocurrencia trae la fecha de la serie (decisión 2) |
| `POST`, `PATCH`, `DELETE /calendar/events` | CRUD. Editar o borrar afecta a toda la serie | Igual, por la cola |
| `POST /calendar/import-ics` | Parser propio (RFC 5545 mínimo). `WEEKLY` con varios `BYDAY` da un evento por día de la semana. `INTERVAL` y otras `FREQ` dan aviso. Idempotente por `ics_uid` (sintético si falta). Hora tal cual está escrita | Igual, en el dominio; las horas en `…Z` se pasan a Bogotá (decisión 3) |
| Puntos del mes | Eventos, días con hábitos (`stats("year").heatmap`), tareas hechas (`completed_at`) y vencimientos abiertos | Del mismo `GET /calendar`, por día local |
| Semana | De 7:00 a 22:00. Eventos y pomodoros por hora de inicio o fin (`/pomodoro/range`) | Igual; `/pomodoro/range` no se porta (fila 33) |
| Luna | Fase, iluminación, día de la lunación y ocho discos del mes | Igual (ya portada) |
| Minicalendario del Inicio | Puntos de eventos y hábitos; lleva a `/calendario` | Decisión 5 |
| Logros | Ninguno depende del calendario | — |

## Decisiones

1. **Cómo se guarda la hora de un evento.** ADR 0004 guarda los *instantes* en UTC. Un evento,
   en cambio, es una cita en el reloj de pared: «Ondas, martes a las 9:30». La v1 lo guarda
   *naive* y el importador lo deja así a propósito. Propuesta **A**: `start_at` y `end_at` como
   texto `YYYY-MM-DDTHH:MM` en hora de pared de `GRIMOIRE_TZ`, sin zona, y `start_date` como
   `YYYY-MM-DD` para filtrar por ventana. La repetición se expande sobre fechas locales, así que
   un martes sigue siendo martes. Esto se escribe como **ADR 0009** (no contradice el 0004, que
   habla de instantes medidos; lo acota). Alternativa **B**: UTC, que obliga a pasar zonas al
   dominio para expandir. Con 20:00 en Bogotá, que ya es el día siguiente en UTC, una clase
   semanal de la noche cambiaría de día al expandirla.
2. **Editar una repetición.** En la v1 la lista devuelve ocurrencias con el id del maestro. El
   formulario pide `GET /events/{id}` antes de abrirse, para no guardar la fecha de la
   ocurrencia en la serie. Sin conexión esa petición no se puede hacer. Propuesta: cada
   ocurrencia trae `series_start` (el `start_at` del maestro) además del suyo. El formulario
   edita la serie con `series_start`, sin otra lectura. Queda el aviso de la v1 («Esto edita
   toda la serie»). No hay excepciones por ocurrencia, igual que en la v1.
3. **Importar `.ics`.**
   - *Dónde:* parser puro en `domain/src/ics.rs`, portado de `ics.py` con sus casos (BYDAY,
     entidades HTML dobles de Ellucian, `UNTIL` que descarta una rama, UID sintético).
   - *Ids:* el worker deriva el UUID del evento con **UUID v5 del `ics_uid`**. Reimportar cae en
     la misma fila (`INSERT … ON CONFLICT(id) DO UPDATE`), sin buscar antes. La v5 sale de
     `uuid` con la *feature* `v5`, sin dependencias nuevas.
   - *Fuera de la cola:* es una acción con informe (creados, actualizados, avisos) y necesita
     conexión, como Categorías. Reintentarla es idempotente igual.
   - *Horas en UTC:* la v1 quita la `Z` y deja `22:00Z` como 22:00, cinco horas corridas (Google
     Calendar exporta así). Propuesta: la `Z` se convierte a la hora de Bogotá en el worker, con
     `Intl` como `local_date`. Un `TZID` se sigue leyendo como hora de pared (v1); es correcto
     para el horario de Uniandes. Va en `caracterizacion-v1.md` como diferencia.
   - *Tamaño:* un archivo de más de 256 KB o de más de 200 `VEVENT` da 413/422, para no pasar
     de los 10 ms de CPU. El horario de un semestre tiene unos 10.
4. **Una lectura para la página.** La v1 hace cuatro peticiones: eventos, todas las tareas,
   estadísticas del año (solo para los días con hábitos) y pomodoros por rango. Propuesta:
   `GET /calendar?from=YYYY-MM-DD&to=YYYY-MM-DD`, ventana de 62 días como máximo (un mes más una
   semana a cada lado, como la v1), en un `batch`. Devuelve:
   - `events`: las ocurrencias expandidas;
   - `days`: por día, `habit_marks`, `tasks_done` (`completed_on`) y `tasks_due` (abiertas con
     `due_date`);
   - `sessions`: los pomodoros completados (`local_date`, `finished_at`, minutos).

   La v1 tomaba los días con hábitos de las estadísticas del año. Aquí se cuentan las marcas de
   todos los hábitos, archivados incluidos, igual que Misiones (decisión 4 de la 5.5). La hora
   de un pomodoro en la rejilla semanal se calcula en el cliente con `timeZone:
   "America/Bogota"`, no con la zona del dispositivo.
5. **Minicalendario del Inicio** (fila 47). Se quitó en la fase 2 porque «Calendario es fase
   5+», y tú descartaste además la versión con solo hábitos. Propuesta: volver a ponerlo como en
   la v1 (eventos y hábitos del mes, toca y lleva a `/calendario`), con `GET /calendar` del mes
   en curso. Es una lectura más al abrir el Inicio. Alternativa: dejarlo fuera y que el
   calendario solo se abra desde el menú.
6. **Lo que queda igual.** La repetición es solo `none`, `daily` o `weekly` con `until`
   opcional (`INTERVAL` da aviso). Borrar o editar afecta a toda la serie. El color es un dato
   del evento: hex `#rrggbb` validado en el servidor, elegido con `<input type="color">` como en
   la v1. Los colores de la interfaz siguen en `var(--gr-*)`. No hay XP ni logros.

## 5.6.1 — Dominio y ADR

- `docs/adr/0009-hora-de-pared-de-eventos.md` (decisión 1).
- `domain/src/calendar.rs`:
  - `Recurrence { None, Daily, Weekly }` y `EventTimes { start: NaiveDateTime, end:
    Option<NaiveDateTime>, recurrence, until: Option<NaiveDate> }`.
  - `occurrences(ev, from, to) -> Vec<NaiveDateTime>`: arranques en `[from, to]`, con `until`
    inclusivo hasta el fin del día. La duración se conserva en el worker.
  - `validate(...)`: fin no antes del inicio, `until` no antes del inicio, color hex.
- `domain/src/ics.rs`: `unfold`, `unescape`, `parse_events` y `expand`, portados de `ics.py`. Las
  horas salen como `Floating(NaiveDateTime)` o `Utc(NaiveDateTime)`; la conversión de `Utc` la
  hace el worker.
- Tests de `domain/tests/calendar.rs` y `domain/tests/ics.rs` a partir de la v1:
  - el `.ics` de `test_ics_import_expands_byday_and_decodes_entities` (2 VEVENT, 4 eventos,
    miércoles y viernes a las 9:30, `until` 2026-11-28, títulos con tildes);
  - el mismo sin UID da los mismos `ics_uid` (1542);
  - basura y archivo sin VEVENT;
  - `UNTIL` que descarta una rama sin correr los sufijos;
  - `INTERVAL=2` y `FREQ=MONTHLY` con aviso;
  - semanal que cruza de año;
  - diaria con `until`;
  - ocurrencia exactamente en el borde de la ventana;
  - evento sin fin.

Terminado: tests en verde y filas en `caracterizacion-v1.md` (decisiones 1 a 4; la 33 se cierra).

## 5.6.2 — Migración y worker

- `migrations/0011_calendar_events.sql`:
  - Tabla `calendar_events (id TEXT PRIMARY KEY, title TEXT NOT NULL CHECK (length(title) > 0),
    category TEXT, color TEXT NOT NULL, start_at TEXT NOT NULL, end_at TEXT, start_date TEXT NOT
    NULL, notes TEXT, recurrence TEXT NOT NULL DEFAULT 'none' CHECK (…), recurrence_until TEXT,
    ics_uid TEXT UNIQUE, created_at TEXT NOT NULL)`.
  - Índice en `start_date`.
  - Índice en `tasks (completed_on)`: es el que la 5.5.4 dejó pendiente, y aquí se lee por
    rango.
  - `habit_logs (local_date)` y `pomodoro_sessions (local_date)` ya tienen índice. Hay que
    comprobarlo con `EXPLAIN QUERY PLAN`.
- `worker/src/calendar.rs`:
  - `GET /calendar?from&to` (decisión 4). Para los eventos lee los maestros con `start_date <=
    to` y, de las series, solo las de `recurrence_until` nulo o `>= from`.
  - `POST /calendar/events`: id del cliente, idempotente; el mismo id con el mismo cuerpo da 200.
  - `PATCH /calendar/events/{id}`.
  - `DELETE /calendar/events/{id}`: idempotente, 204 aunque ya no exista, para que la cola
    pueda reintentar.
  - `POST /calendar/import-ics` (decisión 3), todo en un `batch`.
  - Errores: 422 por validación o ventana inválida, 404 al editar algo que no existe.
- Tests del worker contra SQLite:
  - serie semanal en una ventana de mes;
  - serie terminada antes de la ventana que no se lee;
  - reimportar no duplica y actualiza el título;
  - `DELETE` dos veces;
  - días con marcas, tareas hechas y vencimientos en sus días locales;
  - un pomodoro de las 23:30 en Bogotá que cae en su día local.

Terminado: verificación de `AGENTS.md`, `curl` local con token desechable (401, 422, 404, 200,
201, 204) y la CPU de `GET /calendar` y de la importación con `wrangler tail` (local aquí;
producción en la 5.6.4).

## 5.6.3 — App

- `api/calendar.ts`:
  - query `['calendar', from, to]` y mutaciones por la cola: crear con UUID v7, editar la serie
    y borrar;
  - vista optimista con `applyQueue`, como Tareas;
  - la importación va directo, fuera de la cola, con el informe en toasts como en la v1.
- `pages/Calendar.tsx` porta la página de la v1: `MonthGrid`, `WeekGrid`, el panel del día,
  `MoonPanel` y `EventForm`. Antes de escribir uno nuevo, buscarlo en `components/` (regla 1 de
  la interfaz).
  - Teléfono (≈393×852): mes arriba, día y luna debajo. Las celdas del mes sin `min-h-[96px]`,
    con la escala. La semana con desplazamiento horizontal, como en la v1 (`min-w-0`). El
    formulario en hoja inferior. Los botones de la cabecera en dos filas.
  - Tablet (≈1280×800): las dos columnas `1.75fr 1fr` de la v1.
- Invalidaciones: marcar un hábito, cerrar una tarea o terminar un pomodoro ya invalida todo al
  vaciarse la cola (5.5.3). Hay que confirmar que `['calendar']` entra en eso.
- Si se aprueba la decisión 5: `pages/Home.tsx` con `MiniCalendar` del mes, como en la v1
  (`Dashboard.tsx`).
- Tests:
  - la rejilla pinta los puntos de cada tipo;
  - una serie se edita con `series_start`, no con la fecha de la ocurrencia;
  - borrar encola un `DELETE`;
  - el formulario no envía sin título;
  - el pomodoro de las 23:30 cae en su día.

Terminado: `npm run typecheck && npm test && npm run build` y capturas en el teléfono y la tablet
(mes, semana, formulario y el día con eventos).

## 5.6.4 — Deploy y cierre

- **CPU** de `GET /calendar` (mes del seed del bench) y de importar el `.ics` de prueba, con
  `wrangler tail` contra producción.
- Con el «sí» de Johan: migración 0011 en la D1 de producción, `wrangler deploy` y APK de
  release en la tablet (que también se pone al día con Misiones). En la tablet:
  - crear un evento semanal, verlo en tres semanas y editar la serie desde una repetición;
  - importar el `.ics` del semestre e importarlo otra vez (0 creados);
  - borrar.
- `ROADMAP.md`: Calendario tachado.
- Quitar los eventos de prueba o anotarlos en «Hallazgos» (la base se vacía antes de la fase 4).

---

## Hallazgos

- **5.6.1** (2026-12-16). ADR 0009 y `domain::calendar` e `ics`, con 22 tests. Los esperados del importador salen de correr el `ics.py` de la v1 sobre sus fixtures, incluidos los tres UID sintéticos: el hash es el mismo, así que reimportar tras la migración no duplica. Dependencia nueva en el dominio: `sha1` 0.10 (puro, compila a wasm). Al portar salió un error más de la v1, que entra en la fila 66: el `DESCRIPTION` de un `VALARM` pisaba el del evento. También la fila 67: la v1 no validaba color, fin ni `until`. La tabla de entidades HTML se generó con `html.entities` de Python, no a mano.

- **5.6.2** (2026-12-16). Migración 0011, `worker/src/calendar.rs` y 10 tests contra SQLite. **Cambio sobre el plan:** sin columna `start_date`. `start_at` es texto que ordena igual que el tiempo, así que la ventana se filtra sobre él con el índice `calendar_events_start` (`start_at < date(?2, '+1 day')`). La importación escribe todo el archivo con un solo `INSERT … SELECT FROM json_each(?1)` en vez de una sentencia por evento: D1 limita los parámetros por sentencia, y un horario con `BYDAY` puede pasar de 200 eventos. Un evento importado que no pasa `validate` (`until` antes del arranque) se salta con aviso. `curl` local con token desechable: 401, 400 (sin `from`, el rechazo de `Query` de axum, como las demás rutas), 422 (ventana de 63 días, color, fin antes del inicio, clave de más, hora con segundos, `until` sin repetición, `.ics` basura), 201, 200 al repetir el id, 404 en `PATCH` y 204 dos veces en `DELETE`. Importar dio 4 creados y reimportar 0 creados y 4 actualizados. `01:00Z` quedó a las 20:00 del miércoles y `05:00Z` a las 00:00, no a las 24:00: el `Intl` de `workerd` sí tiene `sv-SE` y `hourCycle`. El id importado coincide con `uuid.uuid5(NAMESPACE_URL, "urn:grimoire:ics:evt-2#2")` de Python. `EXPLAIN QUERY PLAN`: eventos, marcas, tareas cerradas y pomodoros van por índice; **los vencimientos recorren `tasks`** (`due_date` sin índice). Con el seed local, `GET /calendar` leyó 83 filas; se mide en producción en la 5.6.4 antes de decidir un índice. **Para la migración de la fase 4:** el id de un evento que la v1 importó tiene que ser el UUID v5 de su `ics_uid` (`calendar::import_id`); si no, reimportar choca con el `UNIQUE` de `ics_uid`. **Sin arreglar, como en la v1:** una instancia modificada de una serie (`VEVENT` con `RECURRENCE-ID` y el mismo `UID`) pisa al maestro al importar. Los horarios de Ellucian no la traen; Google sí, si se movió una clase.

- **5.6.3** (2026-12-16). `api/calendar.ts` (lectura, cola y vista optimista), `pages/Calendar.tsx` portada de la v1 y el minicalendario del Inicio, con 12 tests. La vista optimista vuelve a expandir en el cliente solo las series que toca la cola (`occurrencesIn`, espejo de `domain::calendar::occurrences`, probado con los mismos casos); las demás quedan como las expandió el servidor. Las invalidaciones ya las hace la cola al vaciarse (todas las queries, `['calendar']` incluida), como en la 5.5.3. Las horas se leen del texto (`slice`), no con `new Date`: el `fmtTime` de la v1 dependía de la zona del dispositivo. El tipo `CalendarEvent` de la v1 (ids enteros, `start_dt`) se reemplazó; nadie lo usaba. En el teléfono, las celdas del mes y los botones de editar y borrar miden 44 px (`min-h-11`), y en `lg:` vuelven a los tamaños de la v1. Capturas con `wrangler dev` y D1 local (393×852 y 1280×800, en `.playwright-mcp/`): mes, día con notas en varias líneas, luna, semana con desplazamiento horizontal, el formulario en hoja inferior y el minicalendario del Inicio. **Editar desde la repetición del martes 15 abrió la serie con fecha 01/12** (decisión 2); guardar mandó un `PATCH` y las cuatro repeticiones cambiaron de título sin moverse. En la suite completa, un test de `pomodoro.test.ts` pasó del límite de 5 s una vez (29 procesos en paralelo); solo pasa en 3 s, y la suite repetida dio 251/251. `oxlint`: solo advertencias del mismo tipo que ya tienen `MiniCalendar` y `Pomodoro.tsx` (`only-export-components`, `purity`).

- **5.6.4** (2026-12-16). Desplegado con el «sí» de Johan: migración 0011 en la D1 de producción y versión `eee33369`, tras repetir la verificación del worker (`fmt`, `clippy`, 230 tests). **CPU** con `wrangler tail` contra producción: `GET /calendar` 1, 1, 2, 2, 3 y 3 ms (15 a 19 filas leídas: el recorrido de `tasks` por `due_date` es pequeño con los datos de hoy, así que **sin índice**; se revisa tras la migración de la fase 4), `POST /calendar/events` 4 ms, `PATCH` 4 ms, importar 6 ms (crear, 16 filas escritas) y 2 ms (reimportar). Cabe en los 10 ms. **Cambio sobre el plan: la APK fue al teléfono (Infinix X6831)**, el único conectado; ya tenía Misiones. Release con la huella `e744e9a0…8bf8cc9`, `install -r`. Prueba por `adb`: «Prueba de deploy 5.6.4» semanal desde el 16; se ve el 16, el 23 y el 30. Editada desde la repetición del 23: el formulario abrió con 16/12 y el aviso de «toda la serie», y la categoría cambió en las tres. Un `.ics` sintético (dos `VEVENT` con `BYDAY=WE,FR`, `\,` y `&Iacute\;` en el título) desde el selector de archivos de Android: 4 creados; otra vez, ninguno nuevo (la D1 sigue con 4 filas importadas) y el título quedó con `Í` (U+00CD). Borrar pide mantener pulsado (`HoldButton` de `confirm.tsx`, como en Hábitos y Tareas); la serie entera se fue con una fila escrita. **Quedan en producción** los 4 eventos importados de prueba (agosto a noviembre de 2026, categoría «Importado», títulos «PRUEBA 5.6.4 …»): la base se vacía antes de la fase 4. **Visto y sin arreglar:** en el teléfono el aviso de la importación se corta («2 eventos del archivo · 4…»), así que no se leen los creados y actualizados. **Pendiente: la tablet** (sigue en la 5.4).

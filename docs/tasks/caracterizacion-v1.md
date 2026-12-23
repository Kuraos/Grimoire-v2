# Tests de caracterización contra la v1

Objetivo: que «se comporta igual que la v1» sea algo que se verifica, no algo que se
cree. Antes de portar cada módulo se graban las respuestas reales de la v1 a escenarios
fijos y la v2 tiene que reproducirlas.

Se hace **una vez por módulo**, justo antes de portarlo. La primera vez (Hábitos) se
construye la herramienta; después solo se agregan escenarios.

## Herramienta: `scripts/characterize_v1.py`

- Python, se ejecuta con el intérprete del entorno de la v1
  (`C:\Users\jbust\OneDrive\Desktop\Proyectos\Grimoire\backend\.venv`) y `-I`, pasando la
  ruta del backend de la v1 como argumento. No se copia código de la v1 a este repo.
  ```
  <v1>/backend/.venv/Scripts/python.exe -I scripts/characterize_v1.py <v1>/backend
  ```
- Usa el mismo mecanismo que los tests de la v1 (`backend/tests/test_api.py`): base
  temporal vía `GRIMOIRE_DB` y `fastapi.testclient.TestClient(main.app)`. **Cada
  escenario corre en su propio subproceso** (mismo intérprete, `-I`) con su base
  temporal: `database.py` crea el engine al importar, así que cambiar `GRIMOIRE_DB`
  dentro del mismo proceso no cambia de base. El padre solo recoge el JSON del hijo.
- La v1 siembra 4 hábitos de ejemplo en una base vacía (`main.seed`); el hijo los borra
  con SQL y verifica que `GET /habits?include_archived=true` devuelve `[]` antes del
  primer paso.
- **Congela el reloj** sustituyendo `tz.datetime` por una subclase con `now()` fijo.
  Parchear los alias uno por uno (`services._today`, `routers.user._today`…) **no
  basta**: `models.py` usa `default=_now` en las columnas, y SQLAlchemy guarda el objeto
  función al importar. Como todos los `from tz import now as _now` son el mismo objeto
  `tz.now`, y este busca `datetime` en `tz` en cada llamada, un solo parche cubre alias
  y defaults. El hijo verifica que ningún módulo de la v1 tenga una función de `tz`
  distinta de `tz.now`/`today`/`to_naive` y que el `created_at` de cada hábito creado
  sea el instante congelado. Los únicos relojes fuera de `tz` (`rg` sobre el backend):
  `main.py:71` (`date.today()` en una migración que no corre en base nueva) y
  `backup.py:82` (mtime de archivos).
- Sin `GRIMOIRE_TZ`: el reloj congelado ya es la hora de pared en `America/Bogota`, y
  en Windows `ZoneInfo` exige `tzdata`, que el `.venv` de la v1 no tiene.
- Cada escenario es una secuencia de pasos `{ "hoy": "2026-03-02", "llamada": ..., }` y
  la salida guarda la respuesta relevante de cada paso. Para hábitos, las marcas se
  hacen avanzando el reloj día a día, porque la v1 marca siempre «ahora».
- Salida: `api/crates/domain/tests/golden/<modulo>/<escenario>.json` con entrada y
  respuestas esperadas. **Datos inventados**: nada del diario ni de las finanzas reales.

## Escenarios mínimos para Hábitos

1. Diario simple, 10 días seguidos: racha, XP por marca (con multiplicador desde el
   día 7), nivel y título.
2. Diario L–V: semana completa, fin de semana sin marcar, lunes siguiente. La racha no
   se rompe; `evaluate-streaks` no quita vida el sábado.
3. Racha rota: marca, salto de un día, evaluación al día siguiente → vida perdida.
   Repetir hasta 0 vidas → penalización de XP.
4. Día perfecto con 2 hábitos → vida recuperada (hasta el máximo).
5. Semanal 2×/semana: semana incompleta, semana completa, tercera marca rechazada.
6. Deshacer una marca (`DELETE /habits/{id}/complete`): XP devuelto, piso en 0.
7. Logros que dispara marcar hábitos (`first_blood` y los de racha).

## Escenarios de Tareas

Goldens en `api/crates/domain/tests/golden/tasks/` (8 escenarios, 355 pasos):

1. `crear_y_validar`: valores por defecto, todos los campos, rechazos 422, filtros, orden,
   etiquetas, editar con `null` y borrar.
2. `completar_xp`: XP, segundo intento rechazado, subida de nivel, borrar lo completado.
3. `descompletar_piso`: devolver XP, piso en 0, ciclos repetidos, `xp_reward` editado.
4. `kanban_estado`: sincronía entre `status` y `completed`, y `position`.
5. `checklist`: posiciones, conteos, rechazos y borrado en cascada.
6. `proyectos`: CRUD, contadores, orden y qué pasa con las tareas al borrar.
7. `logros_tareas`: `project_master`, `ascension` y `task_centurion`.
8. `logro_por_patch`: terminar por `PATCH` y evaluar logros después.

## Escenarios de Pomodoro

Goldens en `api/crates/domain/tests/golden/pomodoro/` (6 escenarios, 341 pasos):

1. `sesion_xp`: 15 XP sin importar los minutos, valores por defecto, `started_at` con y sin zona,
   `total_today_minutes` y subida de nivel.
2. `sesion_incompleta`: se guarda sin XP, sin logros y fuera de los totales y de las horas.
3. `tarea_y_proyecto`: herencia del proyecto, proyecto explícito, referencias inexistentes,
   `pomodoro_hours` y qué queda al borrar la tarea o el proyecto.
4. `logros_pomodoro`: `focus_centurion` (100), `focus_legend` (250) y `ascension` por nivel.
5. `rango_dias`: el día es el de `finished_at`, orden de `today` y `range`, y rangos raros.
6. `validacion_sesion`: lo que la API acepta sin mirar y lo que rechaza por tipo.

## Escenarios del Diario

Goldens en `api/crates/domain/tests/golden/diary/` (7 escenarios, 208 pasos):

1. `xp_una_vez`: 5 XP la primera vez con texto; vaciar y reescribir no paga; días pasados y futuros.
2. `get_no_crea`: un día sin entrada da `id: null` y no crea fila; `updated_at` conservado.
3. `solo_espacios`: una entrada de espacios no paga, pero cuenta como escrita (fila 35).
4. `logros_diario`: `archivist` (30) y `diary_century` (100), solo al pagar.
5. `busqueda`: comodines literales, mayúsculas ASCII sí y con tilde no, orden y vacías fuera.
6. `etiquetas_y_validacion`: etiquetas conservadas, borradas o con espacios; rechazos 422; `PATCH`.
7. `resumen_dia`: hábitos, sesiones, minutos, XP del día y check-in.

## Escenarios de usuario

Golden en `api/crates/domain/tests/golden/user/` (1 escenario, 965 pasos):

1. `usuario_niveles`: `GET /user` con los cuatro campos de progreso de `_enrich`
   (`xp_for_current_level`, `xp_for_next_level`, `xp_into_level`, `xp_span`) en XP 0 (base nueva),
   en XP 0 tras una penalización con piso, y uno antes y justo en el umbral de los niveles 2, 3, 4,
   5, 10, 13, 15, 20 y 21 (399/400, 899/900, 1 599/1 600, 2 499/2 500, 9 999/10 000,
   16 899/16 900, 22 499/22 500, 39 999/40 000, 44 099/44 100). El 15 y el 20 son los dos últimos
   saltos de título; se agregaron en la 2.5.2 por la revisión de Hermes sobre `98f4f60`.

## Casos del Inicio en el cliente de la v1

No son goldens de backend: la v1 los calcula en `frontend/src/pages/Dashboard.tsx` (v1 en
`f85381f`) con lo que devuelven `GET /habits` y `GET /tasks`. Son los casos de los tests de la 2.5.3
(`fase-2-transversal.md`); el resultado esperado sale de leer el código, no de ejecutarlo.

**Bono de racha** (`Dashboard.tsx:122-123`, `utils.ts:135-145`):
`bestStreak = habits.reduce((m, h) => Math.max(m, h.streak), 0)` y
`streakMultiplier(bestStreak)`: el último umbral alcanzado de 7 → 1,10, 14 → 1,20, 30 → 1,35,
60 → 1,50 y 100 → 1,75. `XPBar` solo pinta el bono si es mayor que 1.

| Hábitos (`streak`) | Mejor racha | Bono | `XPBar` |
|---|---|---|---|
| ninguno | 0 (valor inicial del `reduce`) | 1 | sin bono |
| todos en 0 | 0 | 1 | sin bono |
| 6 y 3 | 6 | 1 | sin bono |
| 7 y 3 | 7 | 1,10 | «×1.10» |
| 13, 14 y 2 | 14 | 1,20 | «×1.20» |
| 29 y 30 | 30 | 1,35 | «×1.35» |
| 100 | 100 | 1,75 | «×1.75» |

- Entran **todos** los hábitos que devuelve `listHabits()` (activos, sin archivados), también los
  semanales: la racha de un semanal cuenta semanas, y 7 semanas dan 1,10 aunque ningún diario lo
  tenga.
- El bono es solo informativo: el XP de cada marca lo multiplica el servidor con la racha de **ese**
  hábito.

**Tareas prioritarias** (`Dashboard.tsx:41` y `:46`): `GET /tasks?completed=false&sort=priority` y
`slice(0, 4)`. El servidor (`routers/tasks.py:55-66`) filtra `completed == false` y ordena con
`sorted` por (prioridad `high` 0, `medium` 1, `low` 2, otra 1; sin fecha al final; fecha
ascendente). `sorted` es estable y la consulta no tiene `ORDER BY`, así que los empates quedan en el
orden en que SQLite devuelve las filas, en la práctica el de creación (no garantizado por SQL).

| Abiertas (en orden de creación) | Resultado |
|---|---|
| A low, B high, C medium, D high sin fecha, E high con fecha 03-05 | E, B, D, C |
| B high, D high (sin fecha las dos) | B, D: el empate respeta el orden de creación |
| A medium 03-10, B medium 03-02, C medium sin fecha | B, A, C |
| A low, B low | A, B: menos de 4, se muestran las que hay |
| ninguna abierta | lista vacía, «Nada pendiente. ✦» |
| A high completada, B low abierta | B: las completadas no entran |

**Grupos por categoría** (`Dashboard.tsx:127-132`): se recorren los hábitos y cada categoría nueva
abre un grupo al final; los hábitos quedan en su grupo en el orden en que llegan. **Ese orden lo pone
el servidor:** `routers/habits.py:71` ordena por `category, name` (orden binario de SQLite: mayúsculas
antes que minúsculas, letras con tilde después de la «z»). El resultado es categorías y nombres en
orden alfabético, no de creación.

| Hábitos creados (categoría · nombre), en este orden | Grupos |
|---|---|
| Salud · Correr, Mente · Leer, Salud · Agua | Mente [Leer], Salud [Agua, Correr] |
| Otro · B, Otro · A | Otro [A, B] |
| ninguno | ningún grupo; «Sin hábitos. Créalos en la sección Hábitos.» |
| Cuerpo · X, Ánimo · Y | Cuerpo [X], Ánimo [Y] (la «Á» va después de la «C») |

## Cómo los usa la v2

- `grimoire-domain` tiene un test que lee cada golden y reproduce la secuencia con las
  funciones puras, comparando campo por campo.
- Los goldens graban la v1 tal cual, aunque haya bugs. Lo que la v2 hace distinto
  está en la tabla de abajo; el test lo señala en el paso afectado, con referencia a
  esta tabla, y no compara ese campo.
- Cualquier otra diferencia es un bug de la v2, o un bug de la v1 que se decide
  conscientemente no portar. En ese caso se agrega una fila a la tabla y se anota en el
  test.

### Diferencias permitidas

Decididas por Johan el 2026-10-30, salvo las dos primeras, que vienen de fase-0 y del
ADR 0005, y las que dicen su fecha.

| # | Diferencia | v1 (lo que graba el golden) | v2 | Motivo |
|---|---|---|---|---|
| 1 | Redondeo del multiplicador | `round()` de Python en float: mitades al par, con error binario (`25 × 1.10 → 28`, `30 × 1.35 → 40`) | Puntos básicos enteros, mitades hacia arriba (`40.5 → 41`) | ±1 XP solo en mitades exactas, a cambio de no depender de float (fase-0, 0.1). Ningún golden actual cae en una mitad. |
| 2 | Cuándo se asienta un día (vidas y penalización) | Al día siguiente, de forma irreversible | Al aceptar marcas de hasta anteayer, `D` se asienta cuando `hoy >= D + 3`; antes es provisional | Una marca sin conexión puede llegar tarde y debe contar (ADR 0005). Se compara el estado ya asentado. |
| 3 | Día que se evalúa | El día en que corrió `evaluate-streaks` nunca se evalúa (`last_streak_eval + 1`) | Se asientan todos los días: el siguiente es `settled_through + 1` | Es un bug: con uso diario las vidas casi nunca cambiaban (ADR 0005, Consecuencias). Afecta a `racha_rota`, `dia_perfecto`, `diario_lv` y `deshacer`. |
| 4 | Logros informados al marcar | `achievement_unlocked`: solo el primero desbloqueado | Lista de todos los logros desbloqueados por la marca | Los demás se desbloqueaban sin aviso (`logros`, 03-08: `total_discipline`). |
| 5 | `total_xp` del hábito tras deshacer con XP en 0 | Se registra 0 en `xp_log` y la concesión original sigue sumando | Deshacer anula lo que concedió la marca, aunque el XP del usuario ya esté en 0 | El total del hábito contaba XP de una marca borrada (`deshacer`, 03-16: 80 con 70 de marcas vivas). |
| 6 | `streak` en la respuesta de marcar | Racha previa + 1, la que decide el multiplicador, aunque la marca no cierre la semana | La racha real tras la marca, la misma que devuelve `GET` | La respuesta contradecía al `GET` en semanales (`semanal_2x`, 03-04 y 04-20). El **XP pagado no cambia**: sigue usando previa + 1, como en la v1. |
| 7 | `iron_constancy` con hábitos semanales | Cuenta semanas, con la racha real | **Igual que la v1** | Se conserva. Va aquí para que no se «arregle» por error. |
| 8 | Racha que dispara los logros de racha | La más larga entre **todos** los hábitos activos, recalculada en cada marca (`_max_current_streak`) | La del hábito que se marca | Marcar un hábito no cambia la racha de los demás, y leerlas todas costó 48–53 ms de CPU por marca (`docs/tasks/fase-2-habitos.md`, 2.1.3). Solo difiere si otro hábito ya tiene la racha y el logro sigue bloqueado; lo cubre el backfill del ADR 0006. Ningún golden lo muestra. |
| 9 | Días del heatmap | `GET /stats` devuelve 365 días, y `HabitHeatmap` pinta 53 semanas (371 celdas) | 371 días (`GET /habits/heatmap`) | Con 365, las celdas más viejas de la rejilla salían vacías aunque hubiera marcas. Ningún golden lo muestra. |
| 10 | `completion_rate` | Sobre todo el historial, desde la creación | Últimos 90 días (lectura acotada del ADR 0007), desde la creación si el hábito es más nuevo; en semanales, solo semanas enteras dentro de la ventana. Igual en la lista y en el detalle | El agregado sobre todo el historial era el 92 % de las filas de `GET /habits` y crecía con los años (cuota de 5 M de filas de D1), y para la tarjeta lo reciente dice más. Decidido por Johan el 2026-10-31. Ningún golden pasa de 90 días, así que ninguno lo muestra. |
| 11 | XP al descompletar | Suma todas las concesiones históricas de la tarea (`descompletar_piso`: −30 de 15) | Solo el saldo de la concesión vigente | Es un bug: quitaba XP legítimo. Aprobada por Johan el 2026-10-31, como las filas 12 a 22. |
| 12 | `PATCH status` hacia o desde `done` | Cambia `completed` sin XP, y repetir ciclos paga de nuevo (`kanban_estado`) | 422 hacia `done`; entrar y salir solo por `complete`/`uncomplete` | La UI nunca lo usó sin llamar antes a `complete` (`fase-2-tareas.md`, decisión 7). |
| 13 | Crear con `status: done` y `PATCH completed` | Estados contradictorios | 422; `completed` no se acepta y se deriva de `status` | Decisión 7. |
| 14 | Orden del tablero | `position` entera; mover reescribe la columna | `rank` fraccionario; mover escribe una fila. Tarea nueva: al final de su columna | Decisión 1. |
| 15 | Repetir `DELETE` de tarea, ítem o proyecto | 404 | 204 | Contrato de la cola (decisión 6). |
| 16 | Regla rechazada (ya completada, no completada) | 400 | 409, o 200 sin efecto si es el mismo id | 409 como en Hábitos (decisión 2). |
| 17 | `project_id` inexistente | 201 | 422 | Con la clave foránea fallaría igual. La cola mantiene el orden, así que crear proyecto y tarea sin conexión funciona. |
| 18 | Checklist con texto vacío | 201 | 422 en la API, sin `CHECK`, por si la migración trae vacíos | Es un ítem que no dice nada. |
| 19 | `PATCH position` de un ítem y `GET /tasks/{id}/checklist` | Existen; un id inexistente da 200 con `[]` | No existen; la checklist viene en la tarea | La UI de la v1 no reordena ni usa esa lectura sola. |
| 20 | Filtro `tag` | Subcadena en el servidor (`a` trae `casa`) | Token exacto sin distinguir mayúsculas, en el cliente | Es un falso positivo. Igual que Hábitos: filtro en el cliente. |
| 21 | Lista de etiquetas del filtro | `GET /tags`: hábitos, tareas y diario | Derivada de las tareas cargadas | Sin ruta nueva; módulo de etiquetas en la fase 5+. |
| 22 | `pomodoro_hours` del proyecto | En cada proyecto | Llega con Pomodoro | Aún no hay sesiones. Su UI se oculta hasta entonces. |
| 23 | `GET /tasks` | Todas las tareas | Abiertas y completadas en los últimos 90 días (`completed_on`); las anteriores, en `GET /tasks/history`, paginada | `GET /tasks` pasó de 10 ms de CPU con 500 tareas. Decidido por Johan el 2026-10-31. Ningún golden lo muestra: la réplica completa en el día actual. |
| 24 | Recordatorio vencido al abrir | En web avisa lo vencido hace menos de 24 h, sondeando la API cada 60 s | No avisa lo que venció antes de abrir, ni en web ni en el APK; en web revisa la lista ya cargada | Decidido por Johan el 2026-10-31 (un `remind_at` pasado no se dispara). Ningún golden lo cubre: el backend no procesa `remind_at`. |
| 25 | `finished_at` y día de la sesión | Hora del servidor al recibir la request | `ends_at` del cliente; `local_date` guardado | Una sesión sincronizada tarde conserva su día. Aprobada por Johan el 2026-11-01, como las filas 26 a 34 (`fase-2-pomodoro.md`, decisión 2). |
| 26 | Fase vencida con la app cerrada | No se registra: vuelve agotada y en pausa | Se registra completa, con su hora real, dentro del límite de la fila 34 | Decisión de Johan. Del cliente: ningún golden lo cubre. |
| 27 | Repetir el `POST` de una sesión | Otra sesión y otros 15 XP | `id` obligatorio; repetir da 200 sin efecto | Contrato de la cola (ADR 0004). |
| 28 | Validación de la sesión | 0, −5, 100 000 y un `started_at` en 2030 pagan (`validacion_sesion`) | 422 fuera de 1–90 minutos, si `started_at` ≥ `finished_at` o si `finished_at` está más de 5 min en el futuro | Es un bug. Solo en la API, sin `CHECK`, por si la migración trae valores así. |
| 29 | Referencia inexistente al crear una sesión | Guarda el id colgante (`task_id: 999`) | Guarda `NULL` y responde 200 | Una sesión nunca se rechaza por una referencia (decisión 6). |
| 30 | Borrar la tarea o el proyecto de una sesión | La sesión conserva el id colgante | `ON DELETE SET NULL` | Mismo efecto visible: «Sesión libre». Se migra igual. |
| 31 | Horas del proyecto | `pomodoro_hours` con `round()` de float: 87 min → 1.4 | `pomodoro_minutes` entero; el cliente muestra horas con mitades hacia arriba: 87 min → 1.5 | Sin float en la API, como la fila 1. ±0,1 h solo en mitades exactas. Reemplaza a la fila 22. |
| 32 | `streak` en la respuesta de una sesión | `null` | No se manda | No significa nada en una sesión. |
| 33 | `GET /pomodoro/range` | Existe; lo usa el calendario | No se porta: `GET /calendar` trae los pomodoros de la ventana (fila 64) | Una sola lectura para la página. Decidido por Johan el 2026-12-16 (fase-5-calendario.md, decisión 4). |
| 34 | Sesión vencida detectada tarde | No se registra | Hasta 12 h tras `ends_at`, 12 h justas incluidas: completa. Después: incompleta, sin XP y fuera de horas y totales | Limita la fila 26. Del cliente: ningún golden lo cubre. |
| 35 | Qué es una entrada escrita | XP con `strip()`; marcas, volumen, búsqueda y logros con `!= ""` (`solo_espacios`) | `trim` no vacío en todo | Una entrada de espacios cuenta para «Archivista» sin pagar. Aprobada por Johan el 2026-11-14, como las filas 36 a 42 (`fase-2-diario.md`). |
| 36 | Check-in en el resumen del día | Energía y ánimo, y sus 5 XP en `xp_earned` (`resumen_dia`) | No se muestra el check-in; `xp_earned` suma lo que haya en `xp_log` | Los check-ins llegan en la fase 5+. Los datos se migran igual. |
| 37 | `GET /diary/dates` | Todas las fechas escritas, sin orden (`xp_una_vez`) | No existe: las marcas salen de `GET /diary/volume` (12 meses) | El minicalendario solo muestra el mes en curso. |
| 38 | Búsqueda | Texto completo de todas las coincidencias (`busqueda`) | Fragmento; las 50 más recientes | No mandar el diario entero por la red, y respuesta acotada. |
| 39 | Guardar sobre una versión que el dispositivo no vio | Gana el último | Gana el último y lo pisado se guarda aparte | `fase-2-diario.md`, decisión 1, de Johan. Ningún golden lo cubre: la v1 tiene un solo cliente. |
| 40 | Repetir el `PUT` | Idempotente por contenido | Idempotente por `save_id`; `PATCH` no existe | Contrato de la cola (ADR 0004). |
| 41 | Exportar a Obsidian | `POST /diary/{date}/export-obsidian` | Se elimina | Decisión 9, de Johan: el diario es de la app, no del vault. |
| 42 | Tamaño de la entrada | Sin límite | 422 sobre 200 000 caracteres | `fase-2-diario.md`, decisión 10. |
| 43 | Día del XP en el resumen del diario | El de la concesión, que en la v1 es siempre el de la marca (`resumen_dia`) | El de la concesión, que puede ser posterior al día marcado: marca tardía en la ventana de gracia o escritura sincronizada después | `xp_log` no guarda `local_date`. Solo cambia el «XP ganado» del resumen. Salió en la 2.4.3; aprobada por Johan el 2026-11-15. |
| 44 | Refresco de `GET /user` | Cada 30 s, y `POST /user/evaluate-streaks` al abrir | Al volver a la app y tras cada lote de escrituras; `GET /user` asienta (ADR 0005) | Ya era así desde la 2.1.5. Aprobada por Johan el 2026-11-15, como las filas 45 a 50 (`fase-2-transversal.md`). |
| 45 | Misiones en el Inicio | `QuestsCard` | Está desde la 5.5.3, bajo el Pomodoro como en la v1 (filas 59 a 62) | Misiones es fase 5+. |
| 46 | Check-in en el Inicio | `EnergyCheckin` | No está | Check-ins es fase 5+, como la fila 36. |
| 47 | Minicalendario del Inicio | Eventos y días con hábitos; lleva al calendario | Está desde la 5.6.3, en la tercera columna como en la v1, con `GET /calendar` del mes en curso; sin datos no se muestra | Decidido por Johan el 2026-12-16 (fase-5-calendario.md, decisión 5). |
| 48 | Aviso sin conexión | Franja global bajo `TopBar`: «Sin conexión con el servidor — reintentando…» | Aviso global pequeño: «sin conexión · N pendientes», o «N pendientes» con red y la cola sin subir | La v2 funciona sin conexión: el aviso dice cuánto falta por subir. |
| 49 | Acceso | Sin autenticación (`127.0.0.1`) | Un bearer por dispositivo (teléfono, tablet, PC) en toda ruta de la API salvo `/health`, comparado en el worker sin D1 y revocable uno a uno; un 401 pide el token de nuevo | Invariante 6 de `AGENTS.md`; decisión C del plan. |
| 50 | `PATCH /user` | Renombra y guarda `obsidian_vault_path` | Solo `name` desde la 5.3 (fila 54); otra clave, 422 | La ruta del vault no tiene uso (fila 41). |
| 51 | Empates de prioridad en las tareas prioritarias del Inicio | Orden de creación (la consulta no tiene `ORDER BY` y `sorted` es estable) | Orden del tablero (`rank`, y `id` si empatan): `GET /tasks` viene así y `sortTasks` es estable | Es el orden que Johan eligió al arrastrar, y el Inicio coincide con Tareas. Decidido por Johan el 2026-11-15. |
| 52 | Numerador de «hábitos cumplidos» en `GET /stats` | Marcas de todos los hábitos, archivados incluidos; el denominador, solo activos: la tasa puede pasar de 100 % | Marcas de hábitos activos, y la tasa con tope en 100 (`stats::rate`) | Numerador y denominador sobre los mismos hábitos. Decidido por Johan el 2026-11-16 (fase-5-estadisticas.md, decisión 4). |
| 53 | Energía y ánimo en `GET /stats` | `avg_energy`, `avg_mood` y `mood_energy` | No están; el panel muestra solo el XP | La v2 no tiene check-ins todavía (decisión 1). Vuelven cuando se porten. |
| 54 | Nombre en `PATCH /user` | Recortado; vacío o solo espacios se ignora con 200; sin tope | Recortado; vacío o de más de 40 caracteres (contados en `char`), 422 (`user::normalize_name`) | Un 200 que no hace nada esconde el error. Decidido por Johan el 2026-11-16 (fase-5-ajustes.md, decisión B). |
| 55 | `week_iso` de la revisión semanal | Cualquier cadena, incluso una semana futura o inventada, que cuenta para `great_review` | `AAAA-Www` de una semana ISO real y no posterior a la de hoy; si no, 422 (`reviews::validate_week`). Una semana pasada sí vale | La cola puede enviar una reseña tarde sin que caiga en otra semana. Decidido por Johan el 2026-12-15 (fase-5-revision.md, decisión 2). |
| 56 | Energía y ánimo en el resumen de la revisión | `avg_energy` y `avg_mood` | No están; la página no dibuja esas filas | Como la fila 53: la v2 no tiene check-ins. Decidido por Johan el 2026-12-15 (fase-5-revision.md, decisión 3). |
| 57 | Pago de la revisión semanal | Decide «¿ya existía la semana?» y paga +30 en la misma petición | Fila de `xp_log` con `mark_id` = id de la reseña y guarda `NOT EXISTS`: reintentar o guardar dos veces la misma semana no paga de nuevo; la última escritura gana, sin conflictos | Contrato de la cola (ADR 0004), como el diario. Decidido por Johan el 2026-12-15 (fase-5-revision.md, decisiones 1 y 4). |
| 58 | Rutas de la revisión semanal | `/weekly-reviews`, `/weekly-reviews/summary` y `POST /weekly-reviews` con `week_iso` en el cuerpo (opcional: la de hoy) | `/reviews`, `/reviews/summary` y `PUT /reviews/{week_iso}` con la semana obligatoria; el cuerpo lleva el `id` del cliente y rechaza claves de más (422). La respuesta trae la reseña y `achievements_unlocked` (lista, fila 4) | La semana es la clave: reintentar es seguro por construcción (ADR 0008). Mismo comportamiento. |
| 59 | Qué se guarda de las misiones | `GET /quests` siembra una fila por plantilla y periodo y borra las de más de 60 días; `quest_devotee` cuenta solo las reclamadas que sobreviven a la purga | Las plantillas son constantes del dominio (`quests::TEMPLATES`) y el progreso se calcula al leer; solo se guarda el reclamo en `quest_claims (template_key, period_key)`. `GET` no escribe y `quest_devotee` cuenta todas las reclamadas | Sin escrituras al leer, sin purga, y reclamar dos veces es imposible por construcción; corrige que la purga borrara lo que el logro cuenta. Decidido por Johan el 2026-12-15 (fase-5-misiones.md, decisión 1). |
| 60 | Plantillas de misiones | 9, con `daily_ledger`, `weekly_ledger_5` y `weekly_training_3` | Las nueve: 6 en la 5.5; `weekly_training_3` entró con el entrenamiento (5.7.2), y `daily_ledger` y `weekly_ledger_5`, con el erario (5.8.2; cuentan días pagados, fila 90) | Una misión con progreso 0 fijo promete algo imposible. Decidido por Johan el 2026-12-15 (fase-5-misiones.md, decisión 2). |
| 61 | Periodo del reclamo | `POST /quests/{id}/claim` mide el progreso en la ventana de hoy, sea cual sea el periodo de la fila | El cuerpo lleva el `period_key`; vale el periodo actual o el inmediatamente anterior (ayer; la semana pasada), medido en su propia ventana (`quests::claim_period`). Otro, 422 | Un reclamo en cola que cruza la medianoche no pierde su XP. Decidido por Johan el 2026-12-15 (fase-5-misiones.md, decisión 3). |
| 62 | Métricas de las misiones | Fechas de servidor (`date(completed_at)`, `date(finished_at)`); una entrada de diario cuenta si `content != ""` | Día local (`local_date` de marcas y pomodoros, `completed_on` de tareas); una entrada cuenta si `written = 1` (fila 35). Las marcas de hábitos archivados siguen contando, como la v1 | Rachas y misiones sobre el mismo día; la razón de la fila 52 no aplica porque no hay denominador. Decidido por Johan el 2026-12-15 (fase-5-misiones.md, decisión 4). |
| 63 | Hora de los eventos | `start_dt` y `end_dt` *naive* con segundos; la API acepta también horas con zona y les quita la zona | `start_at` y `end_at` en hora de pared de Bogotá, `YYYY-MM-DDTHH:MM`, sin segundos ni zona; la repetición se expande sobre fechas locales (`calendar::occurrences`) | Un evento es una cita, no un instante: ADR 0009. La migración copia la hora tal cual y recorta los segundos. Decidido por Johan el 2026-12-16 (fase-5-calendario.md, decisión 1). |
| 64 | Lectura del calendario | `GET /calendar/events?start&end` (sin ventana, todos los maestros), más `GET /tasks`, `GET /stats?period=year` y `GET /pomodoro/range` | `GET /calendar?from&to` con fechas locales y una ventana de 62 días como máximo (`calendar::validate_window`); trae ocurrencias, puntos por día y pomodoros. Fuera de la ventana, 422 | Una lectura acotada en vez de cuatro. Los días con hábitos cuentan las marcas de todos los hábitos, como la fila 62. Decidido por Johan el 2026-12-16 (fase-5-calendario.md, decisión 4). |
| 65 | Editar una repetición | Cada ocurrencia trae el id del maestro e `is_occurrence`; el formulario pide `GET /calendar/events/{id}` antes de abrirse | Cada ocurrencia trae además `series_start`, y `GET /calendar/events/{id}` no existe | Sin conexión esa lectura no se puede hacer. Mismo resultado: se edita la serie con su propia fecha. Decidido por Johan el 2026-12-16 (fase-5-calendario.md, decisión 2). |
| 66 | Importar `.ics` | Horas en `…Z` leídas como hora de pared (cinco horas corridas); el `DESCRIPTION` de un `VALARM` pisa el del evento; `html.unescape` conoce todas las entidades de HTML5, también algunas sin `;`; sin tope de tamaño; error 400 | Las horas `…Z` se pasan a la hora de Bogotá antes de expandir; los componentes anidados se ignoran; entidades numéricas y las de Latin-1 con `;` (`ics::unescape`); 256 KB y 200 VEVENT como máximo; ids UUID v5 del `ics_uid`; fuera de la cola | Las dos primeras son errores de la v1. Las entidades cubren los exports de Ellucian. El UID sintético es el mismo hash de la v1, así que reimportar tras la migración no duplica. Decidido por Johan el 2026-12-16 (fase-5-calendario.md, decisión 3). |
| 67 | Validación del evento | Solo `min_length=1` en el título (pasa uno de espacios); el color, cualquier texto; el fin puede ir antes del inicio y `recurrence_until` antes del primer evento o en uno que no se repite | 422 si el título queda vacío tras recortar, si el color no es `#rrggbb`, si el fin va antes del inicio o si `until` va antes del primer día o en un evento sin repetición (`calendar::validate`) | Un evento así no se puede dibujar. Salió en la 5.6.1 al portar `_occurrences`. |
| 68 | Qué sella una meta de fuerza | Cualquier escritura de series del ejercicio sella si el mejor de **todo el historial** alcanza la meta: con 70 kg ya levantados, una meta de 50 kg se sella con una serie de 10 kg (comprobado en la v1) | Sella solo si una serie **de esa escritura** tiene `reps >= target_reps` y `weight_g >= target_weight_g` (`training::goal_reached`); el progreso mostrado sigue siendo el mejor histórico (`training::goal_progress`) | La regla escrita en la propia v1 («hace falta una serie posterior que la alcance») no era la que corría. Decidido por Johan el 2026-12-22 (fase-5-entrenamiento.md). |
| 69 | Récord en la curva de un ejercicio | `is_record` empieza en 0 dentro de la ventana de 40 días: con más historial, el primer punto siempre es récord (un día de 40 kg tras uno de 60, comprobado en la v1) | Récord contra todo el historial previo del ejercicio: lo anterior a la ventana entra como `prior_record` (`training::exercise_points`) | El rombo de récord mentía. Decidido por Johan el 2026-12-22 (fase-5-entrenamiento.md). |
| 70 | Cuándo se evalúan los logros de la palestra | Solo en la sesión que paga el XP del día: la segunda sesión del día, o una de fecha pasada en un día ya pagado, no desbloquea `triathlete` ni los de cantidad hasta otra sesión de otro día (comprobado: fuerza, cardio y HEMA el mismo día no dan `triathlete`) | En cada sesión nueva (`achievements::earned_on_training_session`) y en cada meta sellada (`earned_on_strength_goal`). `training_month` y `triathlete` miran solo el mes y la semana de la sesión (decisión 10): el resultado es el mismo y lo anterior lo cubre el backfill de la fase 4 | Mismo error que la fila 4: logros que llegaban tarde. Decidido por Johan el 2026-12-22 (fase-5-entrenamiento.md). |
| 71 | Fecha de una sesión de entrenamiento | Sin validación: una sesión del 2030 da 201 y cuenta para `training_month`, `triathlete` y la misión (comprobado en la v1). Un campo de otra modalidad que sea falso en Python (`distance_m: 0`, `techniques: ""`) pasa | 422 si `local_date` es posterior a hoy; un campo de otra modalidad se rechaza si viene, aunque sea 0 o vacío (`training::validate_session`) | Como la fila 55. La UI de la v1 nunca manda campos de otra modalidad. Decidido por Johan el 2026-12-22 (fase-5-entrenamiento.md). |
| 72 | Rutas sin UI | `PATCH` de sesión, ejercicio, meta y medida; `DELETE` de ejercicio, medida y plantilla; CRUD de grupos musculares; `GET` de una sesión | No se portan. Las escrituras de la v2 son `POST /training/exercises`, `POST` y `DELETE /training/sessions`, `POST` y `DELETE /training/goals`, `POST /training/body-metrics` y `POST /training/catalog/calistenia` (`worker/src/training.rs`) | La UI de la v1 no las llama. Se agregan cuando una vista las pida. Decidido por Johan el 2026-12-22 (fase-5-entrenamiento.md). |
| 73 | Redondeo de Epley, ritmo y tendencia corporal | `round()` de Python en float: mitades al par, con error binario (15 g × 3 reps → 16; 0,5 s/km → 0; media 76 900,5 → 76 900) | Enteros con mitades hacia arriba (17; 1; 76 901) (`training::epley_g`, `pace_s_per_km`, `body_trend`) | Como la fila 1. Comprobado: con pesos múltiplos de 10 g (0–300 kg, 2–100 reps) Epley no difiere nunca; solo cambian pesos sueltos en gramos (de libras). Decidido por Johan el 2026-12-22 (fase-5-entrenamiento.md). |
| 74 | Grupos musculares y plantillas de rutina | Tablas `muscle_groups` (6 sembradas al arrancar, CRUD en la API sin UI, color hex) y `routine_templates`/`routine_template_items` (solo las crea el catálogo) | Constantes del dominio: `training::MUSCLE_GROUPS` (clave `legs`, `back`, `chest`, `shoulders`, `arms`, `core`; color con `--gr-cat-*` en la app), `TEMPLATES` y `CATALOG`, transcritos de correr la v1. Una plantilla se muestra si todos sus ejercicios existen | Nadie las edita en la v1. La migración de la fase 4 traduce `muscle_group_id` a la clave por el nombre del grupo. Decidido por Johan el 2026-12-22 (fase-5-entrenamiento.md, decisión 2). |
| 75 | Marca del hábito desde la sesión | En la misma petición de la sesión; `habit_note` la escribe el servidor | La sesión solo guarda `habit_id` y `habit_mark_id`; la marca es una petición de Hábitos aparte en la cola. El aviso lo arma el cliente y un rechazo llega como 409 del hábito. Borrar la sesión no toca `habit_logs` ni `xp_log` | Una petición por regla: la marca ya tiene su lógica (racha, vidas, logros) en Hábitos y no cabe sumarla a la CPU de la sesión. Decidido por Johan el 2026-12-22 (fase-5-entrenamiento.md, decisión 5). |
| 76 | Unidad de peso | `weight_unit` `kg`/`lb` en el usuario, sin UI | Siempre kg: pesos en gramos enteros (`weight_g`), sin columna de unidad | Nadie podía cambiarla en la v1. Decidido por Johan el 2026-12-22 (fase-5-entrenamiento.md, decisión 9). |
| 77 | Ventana de la pista de progresión | Las dos últimas sesiones del ejercicio, fueran de cuando fueran: con el ejercicio dominado hace un año, seguía sugiriendo subir de variante | Solo cuentan las sesiones de los últimos 90 días (`training::HINT_WINDOW_DAYS`, `hint_window_start`): hace 90 días entra, hace 91 no | Tras más de 90 días sin el ejercicio, sugerir subir de variante es mal consejo. Además acota la lectura: la pista leía todas las series de cada candidato. Decidido por Johan el 2026-12-22 (fase-5-entrenamiento.md, 5.7.4). |
| 78 | Serie a medias en el formulario | Una serie sin repeticiones o sin peso legible se descarta en silencio al asentar | Una fila vacía se ignora; una a medias bloquea «Asentar» y dice qué falta (`planSession` en `app/src/api/training.ts`) | Descartarla perdía una serie sin avisar. Decidido por Johan el 2026-12-22 (fase-5-entrenamiento.md, 5.7.5). |
| 79 | Reparto del mes del erario | Un ingreso sin partida suma en la fila «Sin partida» **como gasto**: con 2 000 de gasto y 50 000 de ingreso sin clasificar, la fila dice 52 000 y el gasto del mes 2 000. Una partida archivada con cerco sale con él en su fila, aunque no cuenta en el total asignado | «Sin partida» son dos filas, una de gasto y otra de ingreso; una archivada sale sin cerco y su gasto va fuera de asignación (`ledger::month::month_summary`) | El reparto no cuadraba con los totales. Decidido por Johan el 2026-12-22 (fase-5-erario.md); lo de la archivada se agregó en la 5.8.2. |
| 80 | Meses con más de 200 asientos | La lista se corta en 200 sin avisar (205 anotados, 200 en la lista, 205 en el resumen) | `GET /ledger/months/{month}` devuelve el mes completo | Un libro que omite filas sin decirlo. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |
| 81 | Búsqueda en el libro | Las tildes cuentan y las mayúsculas acentuadas no se pliegan: «cafe» y «CAFÉ» no encuentran «Café» | En el cliente, sin tildes ni mayúsculas (el `fold` de `fuzzy.ts`), por subcadena (`filterEntries`) | También funciona sin conexión, y el concepto no viaja en una URL. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |
| 82 | Fecha futura de un asiento | Sin validación: un gasto de 2099 da 201 y ya baja el saldo de hoy (comprobado en la v1) | 422 si `local_date` es posterior a hoy (`ledger::validate_entry`) | Como las filas 55 y 71. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |
| 83 | Formato del mes del erario | `2026-8` pasa y se guarda así; como texto va después de `2026-12`: su cerco no rige de septiembre a diciembre y aparece en enero (comprobado en la v1) | `AAAA-MM` exacto; si no, 422 (`ledger::month::Month::parse`) | Comparar meses como texto solo vale con cero a la izquierda. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |
| 84 | Qué mes se puede cerrar | Cualquiera ya empezado, también vacío: cerrar cuatro meses vacíos de 2019 dio 120 XP, `full_ledger` y `closed_books`. Cerrar el mes en curso el día 1 congela casi cero y no se actualiza | Desde el último día del mes y con al menos un asiento (`ledger::month::can_close`); si no, 422 | El cierre premia revisar un mes vivido. Decidido por Johan el 2026-12-22 (fase-5-erario.md, decisión 6). |
| 85 | Borrar y reusar ids en el erario | Borrar una partida sin asientos deja su cerco, y la siguiente partida reusa el id y nace con él (300 000 en la prueba). Borrar un arca sin asientos pero con una reliquia la deja huérfana, y la próxima arca la hereda | El cerco cae con la partida (`ON DELETE CASCADE`); un arca con reliquias se archiva | UUID y claves foráneas. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |
| 86 | Borrar una reliquia sellada | Si ya no tiene aportes se borra, y crearla de nuevo vuelve a pagar: tres ciclos dieron 150 XP y 0 selladas. La UI no permite retirar ninguna | Una sellada siempre se archiva (`ARCHIVE_USED_GOAL`); «Retirar» en la vista (5.8.6) | Como las metas de fuerza. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |
| 87 | XP al editar un asiento | Editar puede sellar una reliquia y sumar 50 XP, pero la respuesta no lo dice | `PUT /ledger/entries/{id}` responde XP y logros, igual que al crear | La cabecera y el total no cuadraban. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |
| 88 | Partidas sembradas | Se siembran por nombre en cada arranque: al renombrar «Ocio», «Ocio» vuelve al reiniciar | Se siembran una vez, en `0014_ledger.sql` | Lo que el usuario quitó no vuelve solo. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |
| 89 | Gráficas del erario | El gasto diario trae solo 6 meses desde hoy: al ver uno anterior dice «Ningún gasto anotado». La serie por partida omite el gasto sin partida, y la altura de la barra no es el mes | El diario sale de los asientos del mes que se ve (5.8.5 y 5.8.6); la serie (`TREND`) trae el gasto sin partida en una fila `null`, y la suma de un mes es su gasto | Un mes con gasto salía vacío. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |
| 90 | Días de libro en logros y misiones | Días distintos de `created_at` de los asientos que existen (`first_entry` y `daily_ledger`, número de asientos): borrar el único de un día quita el día, aunque ya pagó | Los días pagados: filas de `xp_log` con `source = 'ledger_day'`, el día en `source_id` (`Metric::LedgerDays`, `achievements::earned_on_ledger_day`) | Una sola cuenta para el XP, los tres logros y las dos misiones, por índice. Decidido por Johan el 2026-12-22 (fase-5-erario.md, decisión 5). |
| 91 | Moneda y topes del erario | Código de tres letras, elegible solo en la primera arca; tope de 2^53 − 1 por monto; la apertura no tiene piso (−10^17 pasa) | Siempre COP, en pesos enteros y sin columna de moneda; montos y metas de 1 a 10^12 y apertura entre −10^12 y 10^12 (`ledger::MAX_AMOUNT`) | La v1 ya guardaba COP sin decimales: los valores se migran 1:1. Con ese tope, más de 9 000 asientos en el máximo siguen dentro del entero seguro de JavaScript. Decidido por Johan el 2026-12-22 (fase-5-erario.md, decisión 1). |
| 92 | Piezas del erario sin UI | `note` y `tags` del asiento, ícono de partida, color e ícono de reliquia, `PATCH` de reliquia, lista de cierres, `monthly` y los filtros por arca y partida | No se portan (`0014_ledger.sql`, `worker/src/ledger.rs`) | Como la fila 72. La migración de la fase 4 comprueba antes que no haya nada escrito en ellas. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |
| 93 | Formulario de edición del asiento | Cambiar un aporte a otra arca da 400 y el formulario no muestra que es un aporte. Si el arca o la partida está retirada, el desplegable muestra otra | Dice «Aporte a X» y permite quitarlo; ofrece también el arca y la partida que ya tenía, marcadas «(retirada)» (`EntryModal`) | No había salida desde la vista. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |
| 94 | Contrato de la API del erario | 400 para reglas; 404 al repetir un `DELETE`; un solo logro por respuesta | 422 para reglas y 409 para un nombre de partida repetido; `DELETE` siempre 204; `achievements_unlocked` es una lista; repetir un `POST` da 200 sin efecto | Como las filas 4, 15 y 16. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |
| 95 | Textos del erario | Un concepto, un arca o una partida de solo espacios pasa; «ocio» convive con «Ocio»; el color, cualquier texto | Se recortan, y vacíos dan 422; el nombre de partida es único por tipo sin distinguir mayúsculas (`ledger::category_key`; las tildes sí distinguen); el color de arcas y partidas, `#rrggbb` como en la fila 67 | Duplicados que parten el gasto en dos. Decidido por Johan el 2026-12-22 (fase-5-erario.md); el color se agregó en la 5.8.1. |
| 96 | Íconos de logros y misiones | `feather`, `receipt`, `scale`, `tags` y `diamond` no están en `TablerIcon`: salen con una estrella | Se agregan los cinco, y `shield-bolt` y `calendar-heart`, de la palestra. `TablerIcon.test.ts` falla si falta alguno | Mismo registro en la v2. Decidido por Johan el 2026-12-22 (fase-5-erario.md). |

## Hallazgos

Comportamientos de la v1 grabados tal cual en los goldens (v1 en `f85381f`). Lo que
se decidió sobre cada uno está en «Diferencias permitidas»; lo que no aparece allí se
porta igual.

- **Hábitos** (2026-10-30): goldens en `api/crates/domain/tests/golden/habits/`.
  - **`evaluate-streaks` nunca evalúa el día en que corrió** (`routers/user.py:66-72`).
    Guarda `last_streak_eval = hoy` («evaluado hasta ayer») y la siguiente llamada
    empieza en `last_streak_eval + 1`, saltándose ese día. Con una evaluación diaria
    —lo que hace la app al abrirse— no se evalúa ningún día: nunca se pierde ni se
    recupera una vida. En la práctica solo cuentan los días en que no se abrió la app.
    Los tests de la v1 no lo ven porque siempre ponen `last_streak_eval = NULL` antes de
    evaluar. Evidencia: `racha_rota` (el 03-11 se rompe la racha y las evaluaciones del
    11, 12 y 13 no lo cobran; los días marcados, por ser de evaluación, no devuelven la
    vida, así que un solo hábito llega a 0 vidas) y `dia_perfecto` (el 03-05 y el 03-08
    no cuentan). Los escenarios de vidas evalúan solo en ciertos días por esto. ADR 0005
    redefine la evaluación como función pura; conviene decidir allí si se porta.
  - **Multiplicador en la primera marca semanal** (ya anotado en fase-0, 0.1): la marca
    paga con racha previa + 1 aunque no cierre la semana. `semanal_2x`, 2026-04-20: con 6
    semanas cumplidas, la 1.ª marca de la semana 8 paga 22 XP (× 1.10) y responde
    `streak: 7`, mientras `GET /habits/{id}` sigue diciendo 6.
  - **`streak` de la respuesta de marcar ≠ racha real en semanales**: es la previa + 1
    usada para el multiplicador. `semanal_2x`, 03-04: la marca responde `streak: 1` y el
    `GET` siguiente, `streak: 0` (1 de 2 no cierra la semana).
  - **`iron_constancy` con semanales cuenta semanas**, y con la racha real, no con la del
    multiplicador: en `semanal_2x` se desbloquea el 04-23 (2.ª marca de la semana 8), no
    el 04-20, que ya pagó con racha 7. La descripción del logro dice «7 días».
  - **Solo se informa un logro por marca**: `achievement_unlocked` es el primero de la
    lista. En `logros`, el 03-08 se desbloquean `iron_constancy` y `total_discipline`,
    pero la respuesta solo trae el primero; el otro solo aparece en `GET /achievements`.
  - **El piso en 0 deja `total_xp` del hábito inflado**: si el deshacer se aplica con XP
    en 0, se registra 0 en `xp_log` y la concesión original queda. `deshacer`, 03-16:
    `xp_earned: 0` y el `total_xp` de Lectura sigue contando los 10 XP de la marca
    borrada (80 con 7 marcas vivas).
  - Con 0 vidas, cada día roto cuesta 15 XP y la respuesta trae `life_lost: false` con
    `xp_penalty > 0` (`racha_rota`, 03-10). La penalización también respeta el piso:
    `deshacer`, 03-16, cobra 150 y deja el XP en 0.
  - Ningún escenario cae en una mitad exacta del redondeo (diferencia permitida de
    fase-0, 0.1): los pagos con multiplicador son 22, 110, 120 y 135.
- **Tareas** (2026-10-31): goldens en `api/crates/domain/tests/golden/tasks/`. Al regenerar, los
  de Hábitos salieron idénticos. Lo decidido sobre cada punto está en las filas 11 a 22.
  - **Descompletar devuelve todas las concesiones históricas**
    (`routers/tasks.py:139-143` suma cada `amount > 0`). `descompletar_piso`: en el segundo
    ciclo de una tarea de 15 XP se restan 30 y el XP queda en 35, no en 50. Sin XP de otra
    fuente, el piso lo oculta (`piso`: −15 y queda en 0).
  - **`PATCH status` cambia `completed` sin tocar XP.** `kanban_estado`: `done` por `PATCH` da
    0 XP, y salir por `PATCH` conserva el XP, así que completar otra vez lo concede de nuevo
    (`b`: 30 XP con una sola tarea). La UI de la v1 lo evita llamando antes a
    `complete`/`uncomplete` (`Tasks.tsx:67-76`), en varias requests no atómicas.
  - **`status` y `completed` pueden contradecirse:** `PATCH {completed: true}` deja `todo` y
    `completed_at: null`; crear con `status: done` deja `completed: false`, y esa tarea se puede
    completar después con XP.
  - **Mover una tarjeta reescribe toda la columna:** una request con `position` por tarjeta
    (`Tasks.tsx:76`). La API no ordena por `position`; ordena el tablero, en el cliente.
  - **`project_id` no se valida:** crear con 999 da 201. Borrar un proyecto sí deja sus tareas
    con `project_id: null`.
  - **Repetir un `DELETE` da 404**, en tareas, ítems y proyectos. **`GET` de la checklist de
    una tarea inexistente da 200 con `[]`.**
  - **Checklist:** acepta texto vacío; `position` admite negativos; una posición borrada no se
    reutiliza. Marcarla toda no completa la tarea, ni tenerla pendiente lo impide.
  - **El filtro `tag` es subcadena sin distinguir mayúsculas:** `tag=a` también trae `casa`.
  - **Logros:** solo se informa el primero: en `logros_tareas`, la tarea 50 desbloquea
    `ascension` y `project_master`, y la respuesta trae `ascension`. Descompletar no bloquea
    nada. `project_master` se evalúa sobre todos los proyectos en cada `task_complete`: en
    `logro_por_patch` lo dispara una tarea sin proyecto. Las tareas no dan `first_blood`.
  - **`remind_at` no lo procesa el backend.** Lo atiende `frontend/src/hooks/useReminders.ts`:
    con la app abierta, consulta cada 60 s y notifica una vez por sesión lo vencido hace menos
    de 24 h. Con la app cerrada no avisa.
  - **Sin cubrir:** `pomodoro_hours` del proyecto queda en 0 en todos los escenarios; se
    caracteriza con Pomodoro.
- **Pomodoro** (2026-11-01): goldens en `api/crates/domain/tests/golden/pomodoro/`. Al regenerar, los
  de Hábitos y Tareas salieron idénticos. Lo decidido sobre cada punto está en las filas 25 a 34.
  - **El XP no depende de los minutos:** 1, 25 y 90 minutos pagan 15, sin multiplicador
    (`sesion_xp`).
  - **`work_minutes` no se valida:** 0, −5 y 100 000 dan 200 y pagan 15 XP. Con −5, el total del día
    queda en −5 y `started_at` queda después de `finished_at`. Un `started_at` en 2030 también pasa
    (`validacion_sesion`). Solo se rechaza por tipo (422).
  - **`finished_at` es siempre la hora del servidor al recibir la request**, y el día de la sesión
    sale de ahí. Un bloque que cruza la medianoche cuenta en el día en que terminó (`rango_dias`).
  - **Referencias sin validar y colgantes:** `task_id` o `project_id` en 999 dan 200. Borrar la tarea o
    el proyecto deja el id en la sesión; solo `task_title` pasa a `null` (`tarea_y_proyecto`).
  - **Un proyecto explícito manda sobre el de la tarea**, y las horas se le cuentan a él. Una tarea
    completada sigue aceptando sesiones.
  - **`pomodoro_hours` redondea con `round()` de float:** 87 minutos dan 1.4, no 1.5. Las incompletas
    no suman (`sesion_incompleta`).
  - **Logros:** los de foco saltan en la 100.ª y la 250.ª completada, y las incompletas no cuentan.
    `ascension` también salta aquí, en la 167.ª (2505 XP). Las sesiones no dan `first_blood`.
  - **`/range` incluye las incompletas** y ordena ascendente; `/today` ordena descendente, siempre por
    `started_at`. Un rango invertido da `[]`.
  - **Repetir un `POST` crea otra sesión y paga otra vez:** no hay id del cliente.
  - **El temporizador de la v1 no registra lo que venció con la app cerrada**
    (`usePomodoro.ts`, `restoreSnapshot`): vuelve con la fase agotada y en pausa, y esa sesión se
    pierde. Esto lo dice el código; ningún golden lo cubre, porque es del cliente.
  - **Cortar un bloque de menos de 1 minuto no registra nada** (`partialResult`), y la duración de la
    sesión sale de la configuración vigente al terminar, no de la que había al empezar.
- **Diario** (2026-11-14): goldens en `api/crates/domain/tests/golden/diary/`. Al regenerar, los de
  Hábitos, Tareas y Pomodoro salieron idénticos. Lo decidido sobre cada punto está en las filas 35 a 42.
  - **Una entrada de solo espacios cuenta sin pagar** (`solo_espacios`): 0 XP, pero sale en las
    marcas, en el volumen (longitud 6) y en la búsqueda, y suma para `archivist`: con ella, la 29.ª
    entrada real lo desbloquea.
  - **5 XP una vez por entrada, por id:** vaciarla y reescribirla no paga, y los logros solo se
    evalúan al pagar (`xp_una_vez`, `logros_diario`). Se puede escribir cualquier fecha, pasada o
    futura, y paga igual.
  - **`GET` no crea filas** y devuelve `updated_at` = ahora para un día vacío. Una entrada vaciada
    sigue existiendo, con su id, y no sale en marcas ni búsqueda (`get_no_crea`, `xp_una_vez`).
  - **`GET /diary/dates` no ordena:** devuelve el orden de inserción (`xp_una_vez`: 03-02, 02-27,
    03-10). `/volume` y `/search` sí ordenan, ascendente y descendente.
  - **Búsqueda:** `%` y `_` son literales; las mayúsculas se ignoran solo en ASCII (`camelcase`
    encuentra `CamelCase`, pero `café` no encuentra `CAFÉ`), porque `lower()` de SQLite no pliega
    tildes. Con `q` vacío o sin `q`, lista todas las escritas.
  - **Etiquetas sin normalizar:** se guardan tal cual (`" a ,,b , "`). Un `PUT` sin `tags` las
    conserva y con `""` las borra. Sin `content`, o con `content` que no es texto, da 422.
  - **El XP del día del resumen incluye los 5 XP del check-in**, porque suma todo `xp_log` del día
    (`resumen_dia`: 20 + 30 + 15 + 15 + 5 + 5 = 90). Las sesiones incompletas no salen.
- **Usuario** (2026-11-15): golden en `api/crates/domain/tests/golden/user/`. Al regenerar, los 28
  goldens anteriores salieron idénticos.
  - **El nivel guardado es una caché del XP.** `_enrich` (`routers/user.py:16-25`) lee `user.level`,
    una columna, no `xp_to_level(user.xp)`. Pero `award_xp` (`services.py:113-135`) es la única
    función que escribe `users.xp` (14 llamadas; ningún `UPDATE users` fuera de los tests) y en cada
    llamada recalcula `level` y `title`. En una base nueva el nivel es función del XP, y así lo
    graban todos los goldens. **Para la migración (ADR 0006):** la base real podría tener un `level`
    que no corresponda a su XP si alguna versión vieja escribió el XP de otra forma; la v2 lo calcula
    del XP, así que conviene comprobar `level = xp_to_level(xp)` en la copia antes del cambio.
  - **Progreso de nivel** (`usuario_niveles`): el nivel 1 empieza en 0 XP aunque
    `xp_for_level(1)` = 100 (`cur = 0 if level <= 1`); los demás en nivel² · 100. `xp_span` es el
    ancho del nivel (400, 500, 700, 900, 1 100…) y `xp_into_level` el XP desde su inicio. Al nivel 13
    le toca el título del 12 («Oráculo Perpetuo»): el de umbral más alto que no lo pasa. Igual el 14
    (12), el 19 (15, «Arconte de la Voluntad») y el 21 (20, «Ente del Éter Puro»).
  - **La evaluación responde la penalización nominal:** con 140 XP y 13 días rotos, `xp_penalty` es
    150 (3 vidas y 10 × 15), pero `new_xp` es 0 y `xp_log` registra −140, lo aplicado. Igual que
    `deshacer`.
  - **`GET /user` no evalúa en la v1:** las vidas siguen en 3 el 03-16 hasta `evaluate-streaks`. La
    v2 asienta en `GET /user` (fila 44), así que la 2.5.2 compara los campos de progreso, el nivel,
    el título y el XP, no las vidas de los pasos previos a la evaluación.
  - **Goldens que ya graban los cuatro campos sin que ningún test los compare** (35 pasos en 19
    goldens; los compara la 2.5.2): `diary/` `etiquetas_y_validacion` (1), `logros_diario` (2),
    `resumen_dia` (1), `solo_espacios` (2), `xp_una_vez` (3); `habits/` `deshacer` (3),
    `dia_perfecto` (1), `diario_lv` (1), `diario_simple` (1), `logros` (1), `racha_rota` (2);
    `pomodoro/` `logros_pomodoro` (3), `sesion_incompleta` (1), `sesion_xp` (2),
    `validacion_sesion` (1); `tasks/` `completar_xp` (3), `descompletar_piso` (3),
    `kanban_estado` (2), `logros_tareas` (2). Hoy solo los nombra `worker/src/user.rs`; los tests de
    `domain` comparan `level` y `title`.
  - **Empates de prioridad en la v2:** `GET /tasks` de la v2 ordena por `rank, id`, así que
    `sortTasks` (estable) desempata por el orden del tablero, no por el de creación. Johan lo
    aceptó el 2026-11-15: fila 51.

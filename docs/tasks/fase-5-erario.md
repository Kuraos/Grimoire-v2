# Fase 5.8 — Erario

**Estado: en curso.** Plan aprobado por Johan el 2026-12-22 (decisiones 1 a 10 con la opción propuesta y
filas 79 a 96).

Depende de: XP y `xp_log` con `mark_id`, logros (seis del erario están en `NOT_PORTED` y
`full_ledger` en `NO_METRIC`), misiones (`quests::TEMPLATES`, fila 60), `reviews::validate_rating`, la
cola sin conexión (ADR 0008) y lo que la fase 1 ya portó y nadie usa: `BudgetRail`, `RelicRail`,
`SpendDaily`, `CategoryTrend` y `UndoCountdown`, más `Card`, `Figure`, `SectionBand`, `Modal` y
`HoldButton`. `formatMoney`, `parseMoney`, `entrySign` y `budgetState` ya están en `utils.ts`, con
tests, y los tipos `Account`, `LedgerEntry` y compañía, en `types/index.ts` (con ids enteros, por cambiar).

Objetivo: la página Erario de la v1. Incluye el mes con su rúbrica (disponible, por día, gastado), el
libro de asientos (gasto, ingreso, traspaso), las arcas con su saldo, las partidas, los cercos por
mes, las reliquias (metas de ahorro), el cierre del mes y las dos gráficas. También entran sus
acoples: 5 XP por día de libro, 30 por mes cerrado, 50 por reliquia, siete logros y las misiones
`daily_ledger` y `weekly_ledger_5`. Es el último módulo antes de la fase 4.

Vocabulario de la v1, que se conserva en la interfaz: arca = cuenta, partida = categoría, asiento =
movimiento, cerco o asignación = presupuesto, reliquia = meta de ahorro.

Cada tarea es una sesión de agente. Al terminar: verificación de `AGENTS.md` en verde, un commit por
tarea (`fase-5: <tarea>`) y una línea en «Hallazgos» si apareció algo.

---

## Lo que hace la v1

`backend/routers/ledger.py` (905 líneas), `models.py` (`Account`, `LedgerCategory`, `CategoryBudget`,
`LedgerEntry`, `SavingsGoal`, `LedgerMonthReview`), `constants.py` (`MONEY_DECIMALS`, `MAX_MINOR`,
`LEDGER_CATEGORY_DEFAULTS`), `achievements.py` (eventos `ledger_entry`, `ledger_month_close` y
`relic_achieved`), `routers/quests.py`, `frontend/src/pages/Erario.tsx` (1766) y los tests del
erario en `test_api.py` (573–1390 y 1396–1425).

La tesis de la v1, que se porta tal cual: **el XP premia asentar y revisar, nunca el monto.** No hay
penalizaciones: pasarse de un cerco no resta XP ni vidas. Un saldo alto no lleva oro; solo una
reliquia alcanzada y un mes cerrado.

### Modelos

| Pieza | v1 | En la v2 |
|---|---|---|
| `accounts` | Nombre, tipo (`cash`, `bank`, `savings`, `debt`), moneda, `opening_minor` (con signo), color, `archived`. El saldo **no se guarda**. Se siembra «Efectivo» | Igual, con UUID y sin `currency` (decisiones 1 y 2) |
| `ledger_categories` | Nombre y tipo (`expense`/`income`), únicos juntos; color, ícono que nadie dibuja, `archived`. 8 sembradas en cada arranque | Igual, sin ícono; se siembran una vez, en la migración (filas 88 y 92) |
| `category_budgets` | Una fila por partida y mes; rige la más reciente con mes ≤ al pedido; 0 corta la herencia | Igual, con clave primaria `(category_id, month)` |
| `ledger_entries` | `amount_minor > 0` (el signo lo pone `kind`), `occurred_on` es fecha, `category_id` anulable, `counter_account_id` y `goal_id` solo en traspasos; `note` y `tags` sin UI | Igual, con `local_date`, sin `note` ni `tags` (fila 92) |
| `savings_goals` | Nombre, monto, arca, plazo, `achieved_at` sellado una vez, `archived`. Color e ícono sin UI para elegirlos | Igual, sin color ni ícono: van fijos en `RelicRail` |
| `ledger_month_reviews` | Una por mes: tres textos, nota 1–5 y las cifras del momento del cierre | Igual (decisión 6) |

### Endpoints

| Endpoint | v1 | En la v2 |
|---|---|---|
| `GET /ledger/accounts` | Lista con saldo; tres agregados sobre **todos** los asientos | Dentro de `GET /ledger` (decisión 8) |
| `POST/PATCH /ledger/accounts` | Crea (rechaza una segunda moneda) y edita; también restaura | Igual, fuera de la cola (decisión 7) |
| `DELETE /ledger/accounts/{id}` | Archiva si tiene asientos; si no, borra | Archiva también si tiene reliquias (fila 85); idempotente |
| `GET /ledger/categories` | Lista con `entry_count` (cuenta todo el historial) | La lista, en `GET /ledger`; los conteos, solo al abrir el catálogo |
| `POST/PATCH/DELETE /ledger/categories` | Crea, renombra, recolorea, archiva o borra, restaura. El tipo no se edita | Igual, fuera de la cola |
| `GET /ledger/budgets` | Cercos vigentes del mes, con el mes del que vienen | Dentro de `GET /ledger/months/{month}` |
| `PUT /ledger/budgets` | Fija los cercos de ese mes; no toca otros | `PUT /ledger/budgets/{month}`, fuera de la cola |
| `GET /ledger/entries` | Filtros por mes, arca, partida, tipo, sin partida y texto; 200 filas por defecto | El mes completo en `GET /ledger/months/{month}`; se filtra en el cliente (filas 80 y 81) |
| `POST /ledger/entries` | Valida, escribe, paga el día y sella la reliquia. Un solo evento de XP | Igual, por la cola, idempotente |
| `PATCH /ledger/entries/{id}` | Edita; puede sellar una reliquia, pero **no informa el XP** | `PUT` con el asiento completo, por la cola; informa el XP (fila 87) |
| `DELETE /ledger/entries/{id}` | Borra; no devuelve XP; 404 si no existe | Igual, idempotente: 204 aunque no exista |
| `GET /ledger/summary` | Totales, disponible, días que quedan y reparto por partida | Dentro de `GET /ledger/months/{month}` |
| `GET /ledger/reviews` | Lista de cierres. **Sin UI** | No se porta (fila 92) |
| `GET /ledger/reviews/{month}` | El cierre de un mes | Dentro de `GET /ledger/months/{month}` |
| `POST /ledger/reviews` | Cierra (30 XP una vez) o edita los textos | `PUT /ledger/reviews/{month}`, por la cola (decisión 6) |
| `GET /ledger/goals` | Reliquias con lo ahorrado, derivado | Dentro de `GET /ledger` |
| `POST /ledger/goals` | Crea; no sella | Igual, fuera de la cola |
| `PATCH /ledger/goals/{id}` | Edita nombre, monto y plazo; nunca sella. **Sin UI** | No se porta (fila 92) |
| `DELETE /ledger/goals/{id}` | Archiva si tiene aportes; si no, borra. **Sin UI** | Se porta con «Retirar» en la vista (fila 86) |
| `GET /ledger/stats` | Gasto diario, totales por mes (sin UI) y gasto por partida y mes, 6 meses hacia atrás desde hoy | La serie por partida, en `GET /ledger`; el diario sale de los asientos del mes (fila 89) |

### Reglas, logros y misiones

| Pieza | v1 | En la v2 |
|---|---|---|
| Saldo | Apertura + ingresos − gastos − traspasos que salen + traspasos que entran | Igual, derivado en SQL (decisión 2) |
| Traspaso | Una fila; no cuenta como gasto ni ingreso, no lleva partida ni está «sin partida» | Igual (decisión 3) |
| Disponible | Cercos de partidas de gasto vivas − gasto dentro de ellas; lo demás va aparte («fuera de asignación») | Igual |
| Por día | `floor(disponible / días que quedan)`, hoy incluido | Igual |
| XP del día | 5 XP, una vez por día del **acto**; sin multiplicador; borrar y reponer no repaga | Igual; el día del acto lo manda el cliente (decisión 5) |
| Reliquia | 50 XP planos; se sella al escribir un traspaso marcado si lo ahorrado ≥ meta; no se reabre | Igual, sellada en SQL |
| Cierre del mes | 30 XP una vez; congela asignado, gastado y sin clasificar | Igual, con condiciones (fila 84) |
| `first_entry`, `ledger_30`, `ledger_180` | Asientos ≥ 1 y días distintos de `created_at` ≥ 30 y 180, sobre los asientos **que existen** | Días pagados en `xp_log` ≥ 1, 30 y 180 (fila 90) |
| `closed_books`, `full_ledger` | Cierres ≥ 3; algún cierre con 0 sin clasificar | Igual. `full_ledger` sigue sin barra de progreso |
| `first_relic`, `relic_hoard` | Reliquias selladas ≥ 1 y ≥ 3, archivadas incluidas | Igual |
| `daily_ledger` | ≥ 1 asiento creado hoy; 15 XP | Entra (fila 60): `Metric::LedgerDays` |
| `weekly_ledger_5` | ≥ 5 días distintos con asientos creados en la semana; 50 XP | Entra: la misma métrica, en la semana |

### Vista (`Erario.tsx`)

| Pieza | v1 | En la v2 |
|---|---|---|
| Cabecera | Mes con flechas, número de asientos, «Nuevo asiento» | Igual |
| Rúbrica | Con cercos: disponible y por día. Sin cercos: gastado, ingresado, diferencia y asientos. Vacío: dos acciones | Igual |
| `SpendDonut` | Anillo del gasto por partida, dentro de la página | Igual, movido a `components/charts` |
| Avisos | «N sin partida» filtra el libro; «Cerrar el mes» | Igual |
| Libro | Tabla con búsqueda y cinco filtros; editar y borrar **al pasar el mouse**; borrar tacha y da 5 s para deshacer | Tabla en `lg:`; en teléfono, filas apiladas. Acciones siempre visibles en táctil |
| Arcas | Lista con saldo; las retiradas al pie, con «Restaurar» | Igual |
| Partidas del mes | `BudgetRail` por partida con cerco, filas para el resto, ingresos aparte | Igual |
| Reliquias | `RelicRail` y «Aportar» (traspaso marcado) | Igual, más «Retirar» |
| Gráficas | `SpendDaily` (mes) y `CategoryTrend` (6 meses) | Igual |
| Modales | Asiento, asignaciones, reliquia, aporte, cierre (con `HoldButton`), arca y catálogo de partidas | Igual; en el teléfono, hoja inferior |

### Acoples fuera del módulo

Solo dos, y ninguno necesita vista nueva: **logros** (`GET /achievements` y «El más cercano» del
Inicio) y **misiones** (la tarjeta del Inicio pasa de 3 a 4 anillos diarios). Estadísticas, Revisión
semanal, el Inicio y las etiquetas de la v1 **no leen el erario**: se buscó en `routers/stats.py`,
`reviews.py`, `tags.py` y en las páginas. El XP del erario ya suma allí por `xp_log`.

### Errores y huecos de la v1 (filas nuevas de `caracterizacion-v1.md`)

Comprobados el 2026-12-22 corriendo la v1 sobre una base temporal, salvo donde dice «leído».

| # | Diferencia | v1 | v2 propuesta | Motivo |
|---|---|---|---|---|
| 79 | Ingreso sin partida | Suma en la fila «Sin partida» **como gasto**: con 2 000 de gasto y 50 000 de ingreso sin clasificar, la fila dice 52 000 y el gasto del mes 2 000; el anillo pinta más del 100 % | «Sin partida» lleva solo gastos; los ingresos sin clasificar van en su fila de «Entró» | El reparto no cuadraba con el total |
| 80 | Meses con más de 200 asientos | La lista se corta en 200 sin avisar (205 anotados, 200 en la lista, 205 en el resumen) | El mes completo | Un libro que omite filas sin decirlo |
| 81 | Búsqueda | Las tildes cuentan y las mayúsculas acentuadas no se pliegan: «cafe» y «CAFÉ» no encuentran «Café» | En el cliente, sin tildes ni mayúsculas (el plegado de `fuzzy.ts`), por subcadena | También funciona sin conexión |
| 82 | Fecha futura | Un gasto de 2099 da 201 y ya baja el saldo de hoy | 422 si `local_date` > hoy | Como las filas 55 y 71 |
| 83 | Formato del mes | `2026-8` pasa y se guarda así. Como texto va después de `2026-12`: su cerco no rige de septiembre a diciembre y aparece en enero | `AAAA-MM` exacto; si no, 422 | Comparar meses como texto solo vale con cero a la izquierda |
| 84 | Qué mes se puede cerrar | Cualquiera ya empezado, también vacío: cerrar cuatro meses vacíos de 2019 dio 120 XP, `full_ledger` y `closed_books`. Cerrar el mes en curso el día 1 congela casi cero y no se actualiza | Desde el último día del mes y con al menos un asiento; si no, 422 | Decisión 6 |
| 85 | Borrar y reusar ids | Borrar una partida sin asientos deja su cerco; la siguiente partida reusa el id y **nace con el cerco ajeno** (300 000). Borrar un arca sin asientos pero con una reliquia la deja huérfana, y la próxima arca la hereda | El cerco cae con la partida (`ON DELETE CASCADE`); un arca con reliquias se archiva | UUID y claves foráneas |
| 86 | Reliquia sellada | Crear, aportar, borrar el aporte y borrar la reliquia paga 50 XP cada vez (tres ciclos, 150 XP) y deja 0 selladas. La UI no permite retirar ninguna | Una sellada siempre se archiva. «Retirar» en la vista, con confirmación | Como las metas de fuerza. Una reliquia creada por error no se podía quitar |
| 87 | XP al editar un asiento | Editar puede sellar una reliquia y sumar 50 XP, pero la respuesta no lo dice | La respuesta trae XP y logros, igual que al crear | La cabecera y el total no cuadraban |
| 88 | Partidas sembradas | Se siembran por nombre en cada arranque: renombrar «Ocio» a «Salidas» hace que «Ocio» vuelva al reiniciar | Se siembran una vez | Lo que el usuario quitó no vuelve solo |
| 89 | Gráficas | El gasto diario solo trae 6 meses desde hoy: al ver un mes anterior dice «Ningún gasto anotado». La serie por partida omite el gasto sin clasificar, y la altura de la barra no es el mes | El diario sale de los asientos del mes que se ve; la serie incluye «Sin partida» | Un mes con gasto salía vacío |
| 90 | Días de libro (logros y misiones) | Cuenta días de los asientos que existen: borrar el único asiento de un día quita el día, aunque ya pagó | Cuenta los días pagados (`xp_log`, `source = 'ledger_day'`) | Decisión 5 |
| 91 | Moneda y topes | Código de tres letras, elegible solo en la primera arca; tope de $2^{53}-1$ por monto; la apertura no tiene piso (−10¹⁷ pasa) | Siempre COP; cada monto hasta 10¹², y la apertura entre −10¹² y 10¹² | Decisión 1 |
| 92 | Sin UI | `note` y `tags` del asiento, ícono de partida, color e ícono de reliquia, `PATCH` de reliquia, lista de cierres, `monthly` y los filtros por arca y partida | No se portan | Como la fila 72. La migración comprueba antes que no haya nada escrito |
| 93 | Formulario de edición (leído, salvo el 400) | Cambiar un aporte a otra arca da 400 («tiene que entrar o salir del arca de…») y el formulario no muestra que es un aporte. Si el arca o la partida está retirada, el desplegable muestra otra | El formulario dice «Aporte a X» y permite quitarlo; ofrece también el arca y la partida que ya tenía | No había salida desde la vista |
| 94 | Contrato de la API | 400 para reglas; 404 al repetir un `DELETE`; un solo logro por respuesta | 422, 204 y `achievements_unlocked` (lista) | Como las filas 4, 15 y 16 |
| 95 | Textos | Un concepto o una partida de solo espacios pasa; «ocio» convive con «Ocio» | Se recorta y vacío es 422; el nombre de partida es único por tipo sin distinguir mayúsculas | Duplicados que parten el gasto en dos |
| 96 | Íconos (leído) | `feather`, `receipt`, `scale`, `tags` y `diamond` no están en `TablerIcon`: logros y misiones del erario salen con una estrella | Se agregan los cinco | Mismo registro en la v2 |

---

## Decisiones

1. **Dinero: enteros en pesos.** La v1 ya guarda enteros: `amount_minor` en unidades menores, con
   exponente 0 para COP, así que $18.000 es `18000`.
   - **A (propuesta).** Pesos enteros, sin centavos, y **solo COP**. Se conserva el nombre
     `amount_minor` (los componentes portados ya lo usan). En la fase 4 los valores se copian **1:1**,
     sin multiplicar; antes, el script comprueba que todas las arcas sean COP y se detiene si no.
     Tope por monto de 10¹² pesos: harían falta más de 9 000 asientos en el tope para salir del
     entero seguro de JavaScript.
   - **B.** Centavos. Prepara montos con decimales que en Colombia nadie usa, obliga a multiplicar por
     100 al migrar (un error ahí es de dos órdenes de magnitud) y cambia los tests de `utils.ts`.
   - **C.** Varias monedas. Hace falta para un bróker en USD, pero sumar sin tasas miente y la v1 no
     lo hace. Es una función nueva: a «Después del cambio». Se podrá agregar con una columna
     `currency DEFAULT 'COP'`, sin tocar lo guardado.

2. **Saldos: derivados.**
   - **A (propuesta).** Como la v1: `opening_minor` más la suma de los asientos, en SQL, en cada
     lectura. Un reintento no puede descuadrarlo, porque el saldo es función del **conjunto** de
     asientos y repetir un id no agrega nada; dos dispositivos que vacían su cola en cualquier orden
     llegan al mismo saldo. Costo: lee todo el historial por un índice de cobertura (riesgos, abajo).
   - **B.** Columna `balance` que cada escritura ajusta. Lectura de una fila, pero crear, editar y
     borrar tienen que aplicar cada uno su diferencia exactamente una vez: es la «racha guardada» que
     el ADR 0007 ya descartó.
   - **C.** Un saldo por mes cerrado más los asientos posteriores. Acota la lectura, pero editar un mes
     viejo obliga a recalcular los siguientes. Es la salida si A llega a pesar.

3. **Traspasos: una fila.**
   - **A (propuesta).** Como la v1: `kind = 'transfer'`, `account_id` de origen y `counter_account_id`
     de destino. Un `CHECK` lo exige (destino solo en traspasos, distinto del origen, y sin partida).
     Gastos e ingresos filtran por `kind`, así que un traspaso no puede colarse en ellos.
   - **B.** Dos filas enlazadas. El saldo se suma sin caso especial, pero editar o borrar tiene que
     tocar las dos, y todo conteo de asientos hay que dividirlo.

4. **Cercos y reliquias.**
   - **Mes:** el calendario, `AAAA-MM` sobre `local_date` (Bogotá). «Hoy» solo decide los días que
     quedan. El cerco se hereda del mes anterior más cercano y un 0 lo corta, como la v1. Guardar
     desde el formulario fija todas las partidas en ese mes, y el formulario lo dice.
   - **Sobrante — A (propuesta):** no se acumula. Cada mes empieza con su cerco completo, como la v1;
     lo que sobró sigue en el saldo del arca y se puede aportar a una reliquia.
   - **Sobrante — B:** se suma al mes siguiente (sobres). El disponible pasaría a depender de todos
     los meses anteriores, y corregir uno viejo cambiaría el de hoy. Función nueva, no un port.
   - **Reliquias:** no dependen del mes. Lo ahorrado son los traspasos marcados que entran en su arca
     menos los que salen, así que dos reliquias en la misma arca llevan cuentas separadas. El plazo
     solo se muestra. Aportar de más vale: la reliquia ya sellada no paga otra vez.

5. **XP del día, y qué cuenta como «día de libro».** El pago es el de la 5.7: el cuerpo lleva
   `logged_on`, el dominio lo acota (de hoy − 2 a hoy; más viejo, paga hoy) con la función que ya
   existe, y se guarda una fila de `xp_log` con `source = 'ledger_day'` y `source_id` = el día.
   - **A (propuesta).** Logros y misiones cuentan **esas filas**. Una sola métrica (`LedgerDays`)
     sirve para las dos misiones y los tres logros, va por el índice `xp_log_source`, crece como mucho
     una fila al día y borrar un asiento no quita un día ya pagado. Es la regla que la propia v1
     escribió para el XP («la marca vive en `xp_log`, no en el número de asientos»).
   - **B.** Como la v1, sobre los asientos: hace falta una columna `logged_on` con su índice y recorrer
     todo el historial para contar días distintos.
   - **Fase 4:** en la v1 `source_id` está vacío; la migración lo llena con la fecha local de
     `earned_at`. Si hay días con asientos y sin pago (anteriores a la capa de XP), se cuentan en la
     copia y se decide con ese número.

6. **Cierre del mes y revisión semanal.** Son dos cosas separadas, como en la v1: la semanal no lee
   dinero y el cierre no lee hábitos. Comparten la forma, no la tabla: `PUT /ledger/reviews/{month}`
   con el id del cliente, la última escritura gana, el pago usa `mark_id` = id del cierre y se reusa
   `reviews::validate_rating`.
   - **Cuándo — A (propuesta):** desde el último día del mes, con al menos un asiento (fila 84).
   - **Cuándo — B:** en cualquier momento desde que empieza, como la v1. Deja cerrar el día 1 con un
     café anotado, cobrar 30 XP y ganar «Nada sin partida».
   - **Cifras:** se congelan en el primer cierre (asignado, gastado, sin clasificar), calculadas por el
     servidor. La vista muestra siempre las vivas, también en la v1; las congeladas solo deciden
     `full_ledger`. Si un asiento de otro dispositivo llega tarde, cambia las vivas y no las
     congeladas.
   - **ADR 0005:** nombra el cierre entre las reglas temporales, pero aquí no hay nada que asentar con
     gracia: lo cierra el usuario, no el calendario, y no hay penalización.

7. **Cola sin conexión (ADR 0008) e ids.**
   - **Ids:** UUID v7 del cliente para todo (ADR 0004). El v5 de los ejercicios no sirve para las
     partidas, porque se renombran.
   - **A (propuesta).** **Entran** los asientos (crear, editar, borrar, y los aportes, que son
     traspasos) y el cierre del mes. **Quedan fuera** arcas, partidas, cercos y reliquias: se tocan de
     vez en cuando, con calma, y así ningún asiento en cola depende de algo que el servidor aún no
     tiene. Sin conexión fallan al instante con aviso, como las categorías de hábitos.
   - **B.** Todo en la cola. Más casos optimistas y conflictos (dos dispositivos que crean la misma
     partida) para acciones que casi nunca se hacen en la calle.
   - **Contrato:** repetir un `POST` con el mismo id da 200 sin efecto; `PUT` reemplaza el asiento
     completo y da 404 si ya no existe (no lo resucita); `DELETE` da 204 siempre. Un asiento sobre un
     arca **archivada** se acepta. Si otro dispositivo la borró, da 404 y queda entre los rechazados
     con su concepto, sin perderse.
   - **Vista optimista:** se predicen el libro y el gasto diario, que sale de él. **No se predicen**
     saldos, disponible ni reliquias. Mientras haya asientos en cola, la rúbrica y las arcas dicen «sin
     contar N por sincronizar». Predecirlos exige repetir en TypeScript las reglas del dominio, y una
     cifra de dinero casi correcta es peor que una con aviso.

8. **Lecturas.** La v1 hace 7 peticiones cada vez que cambia el mes, el filtro o la búsqueda.
   Propuesta, tres rutas:
   - `GET /ledger`: lo que no depende del mes. Arcas con saldo, partidas, reliquias con lo ahorrado y
     la serie de 6 meses por partida.
   - `GET /ledger/months/{month}`: asientos, resumen, cercos con su mes de origen y el cierre. Cambiar
     de mes solo repite esta.
   - `GET /ledger/categories/usage`: asientos por partida, solo al abrir el catálogo.

   El resumen lo calcula una función pura del dominio con las filas del mes. Es la excepción
   razonada a «no pasarle filas crudas al worker»: esas filas viajan igual en la respuesta, son unas
   150–200 y no crecen con los años. Saldos, serie y reliquias sí se agregan en SQL.

9. **Privacidad.**
   - **A (propuesta).** Basta con lo que hay: HTTPS, un token por dispositivo que se revoca por
     separado (Keystore en Android) y respaldos cifrados con `age`. D1 cifra en reposo (AES-256) y en
     tránsito, [según Cloudflare](https://developers.cloudflare.com/d1/reference/data-security/). Se
     agregan tres reglas sin infraestructura: (1) ni conceptos ni montos en `console_log!` ni en
     mensajes de error, porque `wrangler tail` los muestra; (2) la búsqueda no sale del dispositivo,
     así que ningún concepto va en una URL; (3) a disco van solo `['ledger']` y el **mes en curso**,
     lo justo para anotar tras reiniciar sin señal.
   - **Lo que eso no cubre:** quien tenga el dispositivo desbloqueado ve el erario, igual que hoy el
     diario; en el PC, la caché queda en claro en el navegador.
   - **B.** Bloqueo con huella para abrir la vista. Un plugin nuevo y una función que serviría
     también para el Diario; si se quiere, es una tarea propia después del cambio.
   - **C.** Cifrar montos en el cliente. SQL ya no podría sumar: saldos y resúmenes pasarían al
     teléfono.

10. **¿ADR nuevo?** Propuesta: **no**. El saldo derivado sigue el razonamiento del ADR 0007, la cola
    cumple el 0008 y las fechas el 0004. Dos párrafos en ADR existentes, sin cambiar su decisión: en el
    0005, que el cierre del mes es un acto del usuario y no se asienta; en el 0006, la migración del
    erario (5.8.4). Si se elige 2-C o 1-C, ahí sí haría falta uno.

---

## 5.8.1 — Dominio I: asientos y reliquias

- `domain/src/ledger.rs`:
  - `EntryKind { Expense, Income, Transfer }`, `Flow { Expense, Income }`, `AccountKind`.
  - `MAX_AMOUNT = 10^12`, `LEDGER_DAY_XP` (5), `MONTH_CLOSE_XP` (30), `RELIC_XP` (50).
  - `validate_entry(entry, today)`: monto de 1 al tope, concepto recortado no vacío, fecha no futura
    (fila 82), forma del traspaso (destino obligatorio y distinto, sin partida), destino y reliquia
    solo en traspasos, partida del mismo tipo y reliquia cuya arca participa.
  - `validate_account`, `validate_category`, `validate_goal`; clave de nombre de partida sin mayúsculas
    (fila 95).
  - `balance(opening, entries)` y `relic_saved(goal_account, transfers)`: la referencia contra la que
    se prueban los `SUM` de SQL.
  - `entry_xp(day_already_paid, relic_sealed)`.
- `training::training_day` pasa a un nombre neutro compartido por los dos módulos; sin copia.
- Tests en `domain/tests/ledger.rs` a partir de los de la v1: los rechazos de
  `test_ledger_rejects_what_would_silently_corrupt_the_book`; saldo 100 000 − 18 000 = 82 000;
  traspaso de 300 000 (200 000 y 300 000, sin gasto); reliquia 740 000 − 140 000 = 600 000 con otra en
  la misma arca en 0; un aporte que pasa a gasto; tope y tope + 1; fecha de mañana.

Terminado: tests en verde y las filas 82, 91 y 95 en `caracterizacion-v1.md`.

## 5.8.2 — Dominio II: mes, cercos, cierre, logros y misiones

- `Month`: `parse` estricto (fila 83), primer y último día, `days_left(today)` (0 si pasó, entero si
  es futuro).
- `effective_budgets(rows, month)`: la fila más reciente con mes ≤ al pedido y su mes de origen; 0
  corta.
- `month_summary(entries, categories, budgets, month, today)`: totales, sin clasificar, días con
  asientos, asignado, disponible, fuera de asignación y reparto, con la fila 79. Una partida con cerco
  y sin gasto también sale; una archivada no suma al asignado.
- `can_close(month, entry_count, today)` (fila 84).
- `achievements.rs`: `earned_on_ledger_day`, `earned_on_month_close` y `earned_on_relic`; las métricas
  `ledger_days`, `months_closed` y `relics` en `PROGRESS`. En `NOT_PORTED` queda solo `introspection`.
- `quests.rs`: `Metric::LedgerDays`, `daily_ledger` (15 XP, meta 1) y `weekly_ledger_5` (50 XP, meta
  5), en el orden de la v1: antes de `weekly_training_3`.
- En la 5.7.2 una métrica nueva rompió los `match` del worker. Aquí no hacen falta ceros provisionales:
  la suma y los contadores de días leen `xp_log`, que ya existe, y entran completos en esta tarea.
  Los de cierres y reliquias van en 0 hasta que sus tablas existan (5.8.3).
- Tests: `test_assignments_drive_available…` (500 000 asignados, 180 000 dentro, 100 000 fuera,
  disponible 320 000); herencia, corte y recorte posterior que no reescribe agosto; 2020-01, el mes de
  hoy y 2099-01 en `days_left`; febrero bisiesto; `2026-8` rechazado; un ingreso sin partida (fila
  79); cerrar el penúltimo día, el último y un mes vacío; 29 y 30 días de libro; las 9 misiones en el
  orden de la v1.

Terminado: tests en verde y las filas 79, 83, 84 y 90 en `caracterizacion-v1.md`; la fila 60 dice que
ya están las nueve.

## 5.8.3 — Migración y escrituras del worker

- `migrations/0014_ledger.sql`:
  - `ledger_accounts (id, name, kind CHECK, opening_minor CHECK de rango, color, archived,
    created_at)`.
  - `ledger_categories (id, name, kind CHECK, color, archived, created_at)` y la clave normalizada del
    nombre, única por tipo. Se calcula en el dominio: `lower()` de SQLite no pliega las tildes.
  - `ledger_budgets (category_id REFERENCES … ON DELETE CASCADE, month, amount_minor CHECK >= 0,
    PRIMARY KEY (category_id, month))`.
  - `ledger_goals (id, name, target_minor CHECK > 0, account_id REFERENCES, deadline, achieved_at,
    archived, created_at)`.
  - `ledger_entries (id, kind, account_id, counter_account_id, category_id, goal_id, amount_minor,
    local_date, concept, created_at)`, con los `CHECK` de la decisión 3.
  - `ledger_month_reviews (id, month UNIQUE, textos, rating CHECK, budget_total_minor, spent_minor,
    unclassified_count, created_at, updated_at)`.
  - Los índices de la sección de riesgos, y la siembra: 8 partidas y el arca «Efectivo», con ids fijos
    (como las categorías de `0004`).
- `worker/src/ledger.rs`:
  - `POST /ledger/entries`, `PUT` y `DELETE /ledger/entries/{id}`. Un `batch` que escribe, paga el día
    (solo al crear) y sella la reliquia si lo ahorrado llega a la meta. El pago y el sello los decide
    el SQL (`NOT EXISTS`, `achieved_at IS NULL`, `RETURNING`), como `GRANT_DAY` en la 5.7. La respuesta
    trae el asiento, el XP que de verdad se sumó y `achievements_unlocked`.
  - `PUT /ledger/reviews/{month}` (decisión 6).
  - `POST`, `PATCH` y `DELETE` de arcas y partidas; `PUT /ledger/budgets/{month}` en una sola sentencia
    con `json_each` (422 para una partida de ingreso); `POST` y `DELETE` de reliquias.
- Tests contra SQLite: el día paga una vez con tres asientos y nunca con multiplicador; 15 gastos
  viejos anotados hoy pagan 5; borrar y reponer no repaga; reintentar un `POST` no mueve el saldo;
  `PUT` repetido y `PUT` de uno borrado; un aporte que sella paga 55 y el siguiente 0; editar que sella
  informa 50 (fila 87); el ciclo de la fila 86 paga 50 una sola vez; cierre dos veces (30 y 0) con
  cifras intactas; los dos borrados de la fila 85; dos dispositivos que se cruzan; los `SUM` de saldo y
  de reliquia coinciden con el dominio en asientos al azar.

Terminado: verificación de `AGENTS.md`, filas 85 a 88, 91, 92 y 94, `curl` local con token desechable
(401, 422, 404, 200, 201, 204) y `EXPLAIN QUERY PLAN` de cada sentencia. La CPU se mide en la 5.8.7:
`wrangler tail` no se conecta a `wrangler dev` (hallazgo de la 5.7.3).

## 5.8.4 — Lecturas del worker y logros

- `GET /ledger`, `GET /ledger/months/{month}` y `GET /ledger/categories/usage` (decisión 8).
- Los contadores de cierres y reliquias en `GET /achievements`: fuera los ceros de la 5.8.2.
- `scripts/bench_seed_ledger.py`: 3 años, unos 5 600 asientos (2 a 8 al día), 4 arcas, las 8 partidas,
  cercos con cambios, 3 reliquias y 36 cierres. **Solo en la D1 local**: con sus índices son unas
  25 000 filas escritas, y el límite de 100 000 al día es de la cuenta. Montos inventados.
- **Filas leídas por sentencia**, no solo por ruta, y otra vez con el historial duplicado: lo que no
  debe crecer (el mes, la serie) tiene que quedar igual.
- Párrafos en los ADR 0005 y 0006 (decisión 10). En el 0006, para la fase 4:
  - montos 1:1, tras comprobar que todas las arcas son COP;
  - `source_id` de `ledger_day` = fecha local de `earned_at`, y conteo de días con asientos sin pago;
  - contar en la copia `note`, `tags`, fechas futuras, meses mal escritos, cercos y reliquias
    huérfanos, y partidas que chocan al ignorar mayúsculas, antes de escribir nada;
  - quitar las partidas y el arca sembradas antes de cargar las de la v1;
  - `mark_id` de los pagos de reliquias y cierres, para que editarlos no repague;
  - logros con la regla del backfill de rachas;
  - verificación: saldo de cada arca, gasto e ingreso de cada mes y ahorro de cada reliquia, iguales a
    los de la v1.
- Tests: el mes completo con 205 asientos (fila 80); un traspaso fuera de la serie y del resumen; la
  serie con «Sin partida» (fila 89); arca archivada con saldo; mes sin asientos con cercos heredados.

Terminado: verificación de `AGENTS.md`, filas 80 y 89, `curl` local y la tabla de filas leídas en
«Hallazgos».

## 5.8.5 — App I: datos, rúbrica, libro y asiento

- `api/ledger.ts`: queries `['ledger']`, `['ledger','month',m]` y `['ledger','usage']`; peticiones de
  la cola y directas (decisión 7), `applyLedgerQueue` y la regla de disco en `persistedQuery` (mes en
  curso). Tipos con ids de texto y sin los campos de la fila 92.
- `pages/Erario.tsx`, primera mitad: cabecera, rúbrica con `SpendDonut`, libro con búsqueda y filtros en
  el cliente, y `EntryModal` (fila 93). Borrar con `UndoCountdown`, que encola el `DELETE` al terminar.
  - Teléfono: filas apiladas (concepto y monto arriba; arca y partida debajo), acciones visibles,
    áreas de 44 px, formulario en hoja inferior con teclado numérico.
  - Tablet: la rejilla de tres columnas de la v1.
- La ruta `/erario` sale de `PENDIENTES`; la navegación ya la tiene. Con eso `PENDIENTES` queda vacía y
  se borra con su componente.
- **Avisos cortados.** `ToastAchievement` pone el cuerpo en una línea con `truncate`. El del catálogo
  se arregló acortando el texto (5.7.7); **el de la importación `.ics` no está arreglado en el código**
  («N eventos del archivo · N creados · N actualizados», `Calendar.tsx:74`). Propuesta: arreglar la
  causa y dejar que el cuerpo ocupe hasta dos líneas. Sirve también para los errores de la cola con un
  concepto largo.
- Los cinco íconos de la fila 96. Faltan también `shield-bolt` y `calendar-heart`, de dos logros de la
  palestra: van en el mismo cambio.
- Tests: asiento sin conexión en el libro y en el gasto diario, con el saldo sin tocar y el aviso «sin
  contar 1»; editar y borrar uno todavía en cola; «cafe» encuentra «Café»; el mes en curso va a disco
  y los demás no; un asiento de un arca retirada conserva su arca al editar.

Terminado: `npm run typecheck && npm test && npm run build`, filas 81, 93 y 96, y capturas (teléfono y
tablet) de la rúbrica con y sin cercos, el libro, el formulario en sus tres tipos y el aviso del `.ics`.

## 5.8.6 — App II: arcas, partidas, cercos, reliquias, cierre y gráficas

- La segunda mitad con los componentes ya portados: arcas y `AccountModal`; partidas del mes
  (`BudgetRail`), `CategoriesModal` y `BudgetModal`; reliquias (`RelicRail`, crear, aportar, retirar);
  `CloseMonthModal` con `HoldButton`; `SpendDaily` y `CategoryTrend`.
- Oro solo en la reliquia alcanzada y el mes cerrado (`DESIGN_SYSTEM.md`). El color de una partida es un
  dato; las sembradas usan los de `--gr-cat-*`.
- Teléfono: una columna, con la rúbrica primero y las gráficas al final.
- Tests: aportar encola un traspaso con la reliquia; una sola arca muestra la explicación; un cerco
  heredado dice de qué mes viene; «Cerrar el mes» no aparece antes del último día; sin conexión, crear
  una partida avisa y no se encola.

Terminado: `npm run typecheck && npm test && npm run build` y capturas (teléfono y tablet) de la
página completa con el seed local, un cerco pasado, una reliquia sellada, el cierre, las dos gráficas y
la tarjeta de misiones del Inicio con cuatro anillos.

## 5.8.7 — Deploy y cierre

- Con el «sí» de Johan: migración 0014 en la D1 de producción, `wrangler deploy` y APK de release en la
  tablet y en el teléfono (abajo, «Por dispositivo»).
- **CPU y filas leídas** con `wrangler tail` contra producción, anotando aparte el arranque en frío:
  `GET /ledger`, `GET /ledger/months/{month}`, crear un asiento, un aporte que sella y el cierre.
  Producción no tendrá historial: la CPU con años de datos se mide en la fase 4, como en la 5.7.
- En el dispositivo, con montos inventados: tres asientos (el +5, una sola vez), un traspaso que no
  cuenta como gasto, un cerco y su disponible, uno en modo avión que sube al volver, borrar y deshacer,
  una reliquia sellada con un aporte, y las dos misiones. El cierre solo se puede probar allí el último
  día de un mes o con un gasto anotado en un mes anterior: se usa lo segundo.
- `ROADMAP.md`: Erario tachado y la fase 5 completa. Lo siguiente es la fase 4.
- Quitar los datos de prueba o anotarlos en «Hallazgos» (la base se vacía antes de la fase 4).

---

## Riesgos de los límites de Cloudflare

Estimado con 2 a 8 asientos al día: unos 1 900 al año, 5 600 en 3 años y 185 en el mes más cargado. Los
planes de consulta se comprobaron en SQLite con ese volumen; **las filas leídas son estimaciones** hasta
medirlas en la 5.8.4.

| Consulta | ¿Crece con el historial? | v1 | En la v2 |
|---|---|---|---|
| Saldos | **Sí** | Dos agregados sobre toda la tabla, en cada carga | Un `SUM … GROUP BY` con el índice de cobertura `(account_id, kind, amount_minor)` y otro para los destinos con `(counter_account_id, amount_minor)` parcial: ~5 800 filas a los 3 años |
| Lo ahorrado | Sí, con los aportes | Todas las filas marcadas, sumadas en Python | `SUM` en SQL con índice parcial `(goal_id)`: decenas o cientos |
| Asientos y resumen del mes | No | Siete consultas sobre el mes | Una lectura del rango con `(local_date, id)`; el resumen, en el dominio |
| Serie de 6 meses | No (~900 asientos) | Rango por fecha, dos agregados | Uno, agrupado en SQL: ~48 filas al worker |
| Cercos vigentes | Apenas | Todas las filas anteriores | Una búsqueda por partida con la clave primaria (`ORDER BY month DESC LIMIT 1`) |
| Asientos por partida | **Sí** | En cada carga | Solo al abrir el catálogo, con índice `(category_id)` |
| Días de libro | Una fila al día como mucho | Todos los asientos | `xp_log_source`; la misión, solo su ventana |
| ¿El arca o la partida tiene uso? | No | `COUNT` | `EXISTS` por índice |

- **Filas:** `GET /ledger` leería entre 7 000 y 8 000 filas a los 3 años y unas 21 000 a los 10. La
  cuota es de 5 M al día: más de 200 aperturas diarias incluso entonces. Es la única lectura del módulo
  que crece sin tope, y se acepta a sabiendas. **Umbral:** si pasa de 20 000 filas, se hace la opción
  2-C.
- **CPU:** al worker llegan filas agregadas (menos de 100) y las del mes (menos de 200). El riesgo está
  en la primera petición tras un arranque en frío, igual que en el resto de rutas (5.7.7). Si una ruta
  pasa de 10 ms en caliente, se parte la respuesta; no se mueven sumas al worker.
- **Planificador:** en la 5.7.4, sin estadísticas, eligió mal el orden de un `JOIN` y recorrió la tabla
  entera. Por eso se mide cada sentencia, no el total de la ruta.
- **Escrituras:** un asiento son 4 o 5 filas con sus índices. Los índices parciales no cuestan nada en
  los gastos, que son casi todos.

## Por dispositivo

- **Tablet:** tiene la 5.7. Su APK trae Erario, el aviso corto del catálogo (se arregló después de
  instalar el suyo) y el del `.ics`.
- **Teléfono:** sigue en la 5.6. Su próximo APK trae de una vez **Entrenamiento**, Erario y los dos
  avisos cortados. Entra en su prueba un smoke de Entrenamiento: abrir la vista, asentar una sesión que
  marca un hábito e importar un `.ics` para ver el aviso completo.
- El orden es tablet primero. Si solo hay un dispositivo conectado, se instala en ese y el otro queda
  anotado en «Hallazgos». **Los dos tienen que quedar al día antes de la fase 4**, que exige vaciar
  sus colas y rotar los tokens.

---

## Hallazgos

- **5.8.1:** `training::training_day` y `LOGGED_ON_GRACE_DAYS` pasaron a `xp::pay_day`, que usa
  `habits::GRACE_DAYS` (la misma gracia de 2 días del ADR 0005, que estaba escrita dos veces).
- **5.8.1:** la v1 acepta cualquier texto como color de un arca o partida; aquí se exige `#rrggbb`, igual
  que en el calendario (fila 67). Quedó en la fila 95.
- **5.8.2:** en la v1, una partida archivada con cerco conserva el cerco en su fila del reparto, pero no
  suma al total asignado. Aquí sale sin cerco y su gasto va fuera de asignación, para que las filas
  cuadren con el total. Quedó en la fila 79.
- **5.8.2:** `daily_ledger` ya sale en la tarjeta de misiones y no se puede cumplir hasta que exista
  `POST /ledger/entries` (5.8.3): no desplegar entre medias.
- **5.8.3:** la consulta de cercos vigentes recorría todos los cercos: sin estadísticas, SQLite ponía
  `ledger_budgets` como tabla externa del `JOIN` (lo mismo que en la 5.7.4). Un `CROSS JOIN` fija el
  orden. `every_statement_goes_by_index` falla si una sentencia vuelve a recorrer asientos, cercos o
  `xp_log`.
- **5.8.3:** el pago de una reliquia exige que la haya sellado la misma escritura (`achieved_at` igual al
  instante), y el de un cierre, que lo haya creado (`created_at`). Así lo de la v1 no se paga otra vez
  en la fase 4 aunque le falte `mark_id`.
- **5.8.3:** escribir un gasto que no paga nada son 6 filas en D1, no 4 o 5: la tabla, su clave, tres
  índices y la fila del usuario.
- **5.8.3:** repetir el nombre de una partida da 409, como en las categorías de hábitos; el plan decía 422
  para todas las reglas (fila 94).
- **5.8.4:** filas leídas por sentencia, con `bench_seed_ledger.py` en una D1 local aparte: 3 años (5 731
  asientos) y 6 (11 446), con los tres últimos iguales.

  | Sentencia | 3 años | 6 años | ¿Crece? |
  |---|---|---|---|
  | Saldos (`ACCOUNTS`) | 5 886 | 11 745 | Sí |
  | Serie de 6 meses (`TREND`) | 1 880 | 1 880 | No |
  | Reliquias (`GOALS`) | 80 | 152 | Con los aportes |
  | Partidas (`CATEGORIES`) | 8 | 8 | No |
  | **`GET /ledger`** | **7 854** | **13 785** | |
  | Asientos de noviembre de 2026 (176) | 177 | 177 | No |
  | Cercos vigentes (`BUDGETS`) | 23 | 23 | No |
  | Cierre (`REVIEW`) | 1 | 1 | No |
  | **`GET /ledger/months/2026-11`** | **209** | **209** | |
  | `GET /ledger/categories/usage` | 5 011 | 10 007 | Sí; solo al abrir el catálogo |
  | Días de libro | 1 095 | 2 190 | Uno al día como mucho |

  `GET /ledger` crece unas 1 980 filas al año: el umbral de 20 000 (opción 2-C) llega hacia el noveno
  año a este ritmo. Un mes de 176 asientos pesa 58 kB sin comprimir y `GET /ledger`, 7 kB. La CPU sigue
  sin medir (5.8.7).
- **5.8.4:** `trend` trae solo el id de la partida; el nombre y el color salen de `categories`. Las
  respuestas incluyen lo archivado y la vista lo separa, así que no hay `include_archived`.
- **5.8.5:** dos líneas no bastaban para el aviso del `.ics`: con tres cifras se cortaba en la segunda. La
  tarjeta pasa de 288 a 320 px y el texto, a «N eventos · N creados · N actualizados».
- **5.8.5:** en la v1 el total pisa el anillo desde el millón de pesos; aquí la letra se ajusta al hueco.
- **5.8.5:** en el teléfono, las acciones van en la segunda línea de la fila: al lado del monto dejaban
  unos 90 px al concepto.
- **5.8.5:** el lote sincronizado tarde cuenta los asientos que pagaron («1 asiento»), no como marcas.
- **5.8.5:** el servidor no guarda color de reliquia (fila 92): el porcentaje del anillo de `RelicRail`
  va en arcano. `CategoryTrend` sigue con la forma de la v1 (`LedgerStats`) hasta la 5.8.6, que
  también trae las peticiones directas, la de cerrar el mes y la query `['ledger','usage']`.
- **5.8.6:** en el teléfono el libro muestra 15 filas y «Ver los N asientos»: con un mes de más de 100,
  arcas y reliquias quedaban a unas diez pantallas. En tablet sale entero, como en la v1.
- **5.8.6:** `CategoryTrend` recibe la serie ya resuelta (`trendRows`) e incluye «Sin partida» (fila 89);
  `LedgerStats` desaparece. `BudgetRail`, `RelicRail` y `SpendDaily` pierden `currency` (fila 91).
- **5.8.6:** un cierre sin señal ya se ve como cerrado, igual que la reseña semanal. El XP y el logro
  llegan al sincronizar.
- **5.8.6:** la reliquia retirada no se puede restaurar (no hay `PATCH`, fila 92): el diálogo lo dice.
- **5.8.6:** el color de una partida se guarda al cerrar el selector y no con cada tono; un nombre vacío
  o repetido vuelve al anterior; un cerco negativo es un error y no un cero, como en la v1.
- **5.8.6:** la card «Partidas del mes» se llama «Partidas»: con sus dos botones, el título se partía.
- **5.8.7** (2026-12-22). Migración `0014` en la D1 de producción, `wrangler deploy` (versión `adda2471`)
  y APK de release en la tablet, instalada encima de la 5.7 con la sesión y los datos intactos.
  **En la tablet, contra producción:** cinco asientos pagaron el +5 una sola vez; el aporte (un traspaso)
  no contó como gasto y selló la reliquia (+50); un cerco de $100.000 con un gasto de $5.000 dejó
  $95.000, $9.500 por día para 10 días; un asiento en modo avión subió solo al volver la red; borrar y
  deshacer; «Asienta el día» se cobró (+15) y «Cinco días de cuentas» quedó en 1/5; un gasto con fecha
  de noviembre permitió cerrar ese mes (+30). `xp_log` suma justo esos 100 XP.
- **5.8.7:** `role="meter"` envolvía la fila entera de una reliquia, y ese rol oculta a sus hijos: los
  botones «Aportar» y «Retirar» no salían en el árbol de accesibilidad de Android. El medidor es ahora
  solo el anillo. `StrengthGoalRail` (Entrenamiento) tenía lo mismo y se corrigió igual.
- **5.8.7, CPU en producción** (148 peticiones, ninguna fallida; mediana / máximo en ms, filas leídas):
  `GET /ledger` 2 / 8, 14–28 filas; `GET /ledger/months/{month}` 3 / 12, 25–35; crear un asiento
  8 / 22 (n = 5), 53–65; el aporte que sella, 4; el cierre, 5 y 70 filas (n = 1). El 22 fue el primer
  asiento tras 27 s sin peticiones; no se comprobó si era un arranque en frío. Al abrir la app,
  `GET /habits` llegó a 66 y `GET /pomodoro/today` a 24. Con años de datos se mide en la fase 4.
- **5.8.7, datos de prueba que quedan en producción** (se van al vaciar la base antes de la fase 4): el
  cierre de noviembre, 100 XP (subieron a nivel 4), los logros que desbloquearon, y archivadas la
  reliquia «Prueba reliquia» y el arca «Prueba ahorro». Los asientos y el cerco se quitaron.
- **5.8.7, pendiente:** el teléfono no estaba conectado y sigue en la 5.6. Le falta este APK y su prueba,
  con el smoke de Entrenamiento, **antes de la fase 4**.

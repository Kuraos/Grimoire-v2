# Roadmap

## Regla de la v1

Desde el 2026-10-29 la v1 (`Kuraos/Grimoire`, v0.10.0) **no recibe funciones nuevas**:
solo arreglos de bugs mientras siga en uso. Cualquier idea nueva se anota aquí, en
«Después del cambio».

## Fases

| Fase | Qué | Sale cuando |
|---|---|---|
| 0 | Prueba de arquitectura: dominio, Worker + D1, despliegue, APK mínima | `docs/tasks/fase-0.md` completo y CPU medido |
| 1 | Port del sistema visual y navegación adaptada | `docs/tasks/fase-1-port-ui.md` + navegación con capturas |
| 2 | **Mínimo para dejar la v1** (abajo), módulo por módulo | Cada módulo pasa sus tests de caracterización y tiene capturas |
| 3 | Respaldo y ensayo de restauración (ADR 0006) | Un dump restaurado y verificado |
| 5 | El resto de módulos, **antes** del cambio (abajo) | Cada módulo con su plan en `docs/tasks/fase-5-*.md` terminado |
| 4 | **Cambio**: migración de los datos reales y v1 a solo lectura | Conteos y totales verificados contra la v1 |

La fase 3 puede ir en paralelo con la 2, pero **la 4 no empieza sin la 3**. Desde el 2026-11-16 la
5 va antes que la 4 (decisión de Johan): cada módulo crea sus tablas, así que la migración tiene
destino para todos los datos de la v1.

**Cambio hecho el 2026-12-27:** producción lee `grimoire-prod`, con los datos reales de la v1. Queda la 4.5:
CPU con datos reales, errores 1102 durante el primer mes y, desde el 2027-01-26 y con el «sí» de Johan,
borrar la base vieja.

Pasos del día de la migración, ya cumplidos (fase 4; el plan completo está en `docs/tasks/fase-4.md`):

- **Colas vacías en el teléfono, la tablet y el PC** antes de tocar la base: una escritura de
  antes de vaciarla no puede llegar a la base nueva.
- **Migrar a una D1 nueva**, no vaciar la actual (2026-12-23, `docs/tasks/fase-4.md`, decisión 6), **y
  rotar los tres tokens** (`GRIMOIRE_TOKEN_PHONE`, `_TABLET` y `_PC`) con
  `wrangler secret put`, y escribir cada uno en su dispositivo.
- **Borrar `GRIMOIRE_TOKEN`** (`wrangler secret delete GRIMOIRE_TOKEN`): el token único de antes de
  la 2.5.2, que el worker acepta mientras exista.

Pendientes de la fase 1 (salieron de la 1.1):

- **Migrar react-router 6 → 7** (`npm audit`, severidad moderada) como tarea propia,
  después de la navegación.
- **Configurar `manualChunks` como en la v1** (react, gráficos, iconos): hoy Vite avisa
  de un bloque de más de 500 kB.

## Mínimo para dejar la v1 (día 1)

Lo que tiene que funcionar en la v2, en el teléfono, la tablet y el PC, antes de migrar:

1. **Hábitos** — con rachas, cadencias, XP, niveles, vidas y penalización (ADR 0005).
2. **Tareas** — con proyectos.
3. **Pomodoro** — con la notificación de fin agendada en Android (ADR 0003).
4. **Diario**.
5. Lo transversal que esos cuatro necesitan: usuario (XP, nivel, título, vidas),
   Dashboard mínimo (lo de hoy), autenticación y modo sin conexión con cola de
   mutaciones.

Orden dentro de la fase 2: Hábitos → Tareas → Pomodoro → Diario. Cada uno de punta a
punta (dominio, API, UI adaptada) antes de abrir el siguiente.

## Fase 5: el resto de módulos

Orden, de los chicos a los grandes: ~~Logros~~ (5.1, 2026-11-16) → ~~Estadísticas~~ (5.2, 2026-11-16) → ~~Ajustes~~ (5.3, 2026-12-15) →
~~Revisión semanal~~ (5.4, 2026-12-15) → ~~Misiones~~ (5.5, 2026-12-15) → ~~Calendario~~ (5.6, 2026-12-16) → ~~Entrenamiento~~ (5.7, 2026-12-22) → ~~Erario~~ (5.8, 2026-12-22).

**Fase 5 completa** en la tablet y en el teléfono.

Sin orden decidido, después: check-ins, etiquetas, widgets en Kotlin, temporizador de Pomodoro a
pantalla completa. Lo que no se porte antes del cambio se migra igual (ADR 0006): se migra todo,
se muestra lo que haya.

Pendientes técnicos que salieron de la fase 0:

- **Ampliar la ventana de historial por duplicación** (90 → 180 → 360 días, ADR 0007)
  si con los datos reales migrados hay rachas de más de 90 días. Hoy un hábito en el
  borde lee su historial completo; en el seed de la 0.3 eso fue ~2 900 de 3 733 filas
  por `GET /habits`.
- **Vigilar errores 1102** (el worker excedió sus límites de recursos, CPU incluido) en
  el dashboard de Workers durante el primer mes de uso real. En la fase 0 la mediana de
  CPU quedó en 4,5–7 ms, pero hubo picos de 13–51 ms que no se explicaron (hipótesis:
  arranque en frío). Si aparecen 1102, se mide de nuevo antes de portar más módulos.

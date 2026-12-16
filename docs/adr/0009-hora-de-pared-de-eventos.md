# ADR 0009 — Hora de pared para los eventos del calendario

Estado: aceptado (2026-12-16)

## Contexto

El ADR 0004 guarda los **instantes** en UTC (RFC 3339) y el día de una marca en `local_date`.
Un instante es algo que pasó y se midió: una marca, el fin de un pomodoro.

Un evento del calendario no es eso. Es una cita en el reloj de pared, como «Ondas, martes y
jueves a las 9:30, hasta el 28 de noviembre». La v1 guarda `start_dt` sin zona, y su importador
de `.ics` deja las horas tal como vienen escritas, a propósito (`backend/ics.py`).

Si se guardara en UTC, la repetición se expandiría sobre fechas UTC. En Bogotá (UTC−5), una
clase semanal a las 20:00 es 01:00Z del día siguiente, y al expandirla caería en otro día de la
semana. Corregirlo obligaría a pasar zonas horarias al dominio, que hoy solo recibe
`NaiveDate` (invariante 1).

## Decisión

1. Los eventos guardan `start_at` y `end_at` como **hora de pared** en la zona del usuario
   (`GRIMOIRE_TZ`), en texto `YYYY-MM-DDTHH:MM`, sin segundos ni zona. `start_date`
   (`YYYY-MM-DD`) se guarda aparte para filtrar por ventana con índice.
2. La repetición (`none`, `daily`, `weekly`, con `recurrence_until` opcional e inclusivo) se
   expande en el dominio sobre `NaiveDateTime`, sin zona (`domain::calendar::occurrences`).
3. Al importar un `.ics`:
   - una hora con `TZID` o sin zona se toma como hora de pared, igual que la v1;
   - una hora en UTC (`…Z`) se convierte a la zona del usuario en el worker, con `Intl`,
     antes de expandir. El dominio recibe esa conversión como función y no lee zonas.
4. `created_at` sigue siendo un instante UTC (ADR 0004).

## Consecuencias

- Un martes sigue siendo martes, sin importar la hora.
- Si el usuario cambia de zona, sus eventos se quedan en la hora escrita, como en una agenda de
  papel. Un solo usuario en Bogotá, sin horario de verano: no es un caso real hoy.
- La migración desde la v1 copia `start_dt` y `end_dt` tal cual, sin pasar a UTC (a diferencia
  de lo que el ADR 0004 pide para los instantes), y recorta los segundos.
- En la rejilla semanal, la hora de un pomodoro (un instante) se convierte a la zona del usuario
  para ponerla junto a los eventos.

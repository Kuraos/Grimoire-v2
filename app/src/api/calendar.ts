import { keepPreviousData, useMutation, useQuery } from '@tanstack/react-query'
import { useMemo } from 'react'
import { v7 as uuidv7 } from 'uuid'
import type { CalendarData, CalendarEvent, EventInput, IcsImportResult, Recurrence } from '../types'
import { get, type ApiRequest } from './client'
import { DIRECT_MUTATION, enqueue, useQueue, type QueueEntry } from './queryClient'
import { remindAtToLocal } from './tasks'

/*
 * Calendario (docs/tasks/fase-5-calendario.md, 5.6.3). Crear, editar y borrar van por la cola; la
 * vista optimista se deriva de ella (ADR 0008). Importar un `.ics` va directo (decisión 3).
 *
 * Las horas son de pared, `YYYY-MM-DDTHH:MM` (ADR 0009). Para sumar días y duraciones se leen como
 * si fueran UTC: es solo aritmética, ninguna zona entra.
 */

const DAY_MS = 86_400_000
const wallMs = (wall: string) => Date.parse(`${wall}:00Z`)
const wallOf = (ms: number) => new Date(ms).toISOString().slice(0, 16)
const dayMs = (day: string) => Date.parse(`${day}T00:00Z`)

/** El maestro de una serie con su id: lo que se crea y lo que se edita. */
export type EventMaster = EventInput & { id: string }

/** Arranques de la serie cuyo día cae en `[from, to]`. Espejo de `domain::calendar::occurrences`. */
export function occurrencesIn(
  start: string,
  recurrence: Recurrence,
  until: string | null,
  from: string,
  to: string,
): string[] {
  const first = start.slice(0, 10)
  const step = recurrence === 'daily' ? 1 : recurrence === 'weekly' ? 7 : 0
  if (!step) return first >= from && first <= to ? [start] : []
  const last = until && until < to ? until : to
  const k = from > first ? Math.ceil((dayMs(from) - dayMs(first)) / DAY_MS / step) : 0
  const out: string[] = []
  for (let t = wallMs(start) + k * step * DAY_MS; wallOf(t).slice(0, 10) <= last; t += step * DAY_MS) {
    out.push(wallOf(t))
  }
  return out
}

/** El maestro de la serie a la que pertenece una repetición: su arranque, con la misma duración. */
export function masterOf(e: CalendarEvent): EventMaster {
  const duration = e.end_at ? wallMs(e.end_at) - wallMs(e.start_at) : null
  return {
    id: e.id,
    title: e.title,
    category: e.category,
    color: e.color,
    start_at: e.series_start,
    end_at: duration === null ? null : wallOf(wallMs(e.series_start) + duration),
    notes: e.notes,
    recurrence: e.recurrence,
    recurrence_until: e.recurrence_until,
  }
}

function expandMaster(m: EventMaster, from: string, to: string): CalendarEvent[] {
  const duration = m.end_at ? wallMs(m.end_at) - wallMs(m.start_at) : null
  return occurrencesIn(m.start_at, m.recurrence, m.recurrence_until, from, to).map((t) => ({
    ...m,
    start_at: t,
    end_at: duration === null ? null : wallOf(wallMs(t) + duration),
    series_start: m.start_at,
    is_occurrence: t !== m.start_at,
  }))
}

const EVENTS = '/calendar/events'

export const calendarRequests = {
  create: (input: EventInput): ApiRequest => ({
    method: 'POST',
    path: EVENTS,
    body: { id: uuidv7(), ...input },
    label: `Crear «${input.title}»`,
  }),
  /** Edita la serie entera: el maestro, con su propia fecha (decisión 2). */
  update: (m: EventMaster, patch: Partial<EventInput>): ApiRequest => ({
    method: 'PATCH',
    path: `${EVENTS}/${m.id}`,
    body: patch,
    label: `Editar «${m.title}»`,
  }),
  remove: (e: Pick<CalendarEvent, 'id' | 'title'>): ApiRequest => ({
    method: 'DELETE',
    path: `${EVENTS}/${e.id}`,
    label: `Borrar «${e.title}»`,
  }),
}

/**
 * Lo del servidor con la cola encima. Una serie tocada por la cola se vuelve a expandir aquí desde
 * su maestro; las demás quedan como las expandió el servidor.
 */
export function applyCalendarQueue(
  data: CalendarData | undefined,
  entries: Pick<QueueEntry, 'request' | 'status'>[],
  from: string,
  to: string,
): CalendarData | undefined {
  if (!data) return data
  const serverIds = new Set(data.events.map((e) => e.id))
  const touched = new Map<string, EventMaster | null>() // null: borrado
  const base = (id: string): EventMaster | null => {
    if (touched.has(id)) return touched.get(id) ?? null
    const occ = data.events.find((e) => e.id === id)
    return occ ? masterOf(occ) : null
  }
  for (const { request: r, status } of entries) {
    if ((status !== 'pending' && status !== 'success') || !r.path.startsWith(EVENTS)) continue
    const id = r.path.slice(EVENTS.length + 1)
    if (r.method === 'POST') {
      const m = r.body as EventMaster
      if (!serverIds.has(m.id) && !touched.has(m.id)) touched.set(m.id, m)
    } else if (r.method === 'PATCH') {
      const b = base(id)
      if (b) touched.set(id, { ...b, ...(r.body as Partial<EventInput>) })
    } else if (r.method === 'DELETE') {
      touched.set(id, null)
    }
  }
  if (touched.size === 0) return data
  const events = data.events.filter((e) => !touched.has(e.id))
  for (const m of touched.values()) if (m) events.push(...expandMaster(m, from, to))
  events.sort((a, b) => a.start_at.localeCompare(b.start_at) || a.id.localeCompare(b.id))
  return { ...data, events }
}

/** Día y hora en Bogotá en que terminó un pomodoro, para la rejilla semanal. */
export function sessionSlot(finishedAt: string): { date: string; hour: number } {
  const local = remindAtToLocal(finishedAt)
  return { date: local.slice(0, 10), hour: Number(local.slice(11, 13)) }
}

export function useCalendar(from: string, to: string) {
  const query = useQuery({
    queryKey: ['calendar', from, to],
    queryFn: () => get<CalendarData>(`/calendar?from=${from}&to=${to}`),
    // al cambiar de mes se ve el anterior mientras carga, en vez de una rejilla vacía
    placeholderData: keepPreviousData,
  })
  const queue = useQueue()
  const data = useMemo(() => applyCalendarQueue(query.data, queue, from, to), [query.data, queue, from, to])
  return { query, data }
}

export const calendarActions = {
  create: (input: EventInput) => enqueue(calendarRequests.create(input)),
  update: (m: EventMaster, patch: Partial<EventInput>) => enqueue(calendarRequests.update(m, patch)),
  remove: (e: Pick<CalendarEvent, 'id' | 'title'>) => enqueue(calendarRequests.remove(e)),
}

/** Fuera de la cola: necesita conexión y devuelve un informe (decisión 3). */
export function useIcsImport() {
  const m = useMutation<unknown, Error, ApiRequest>({ mutationKey: DIRECT_MUTATION })
  return {
    pending: m.isPending,
    run: (content: string) =>
      m.mutateAsync({ method: 'POST', path: '/calendar/import-ics', body: { content } }) as Promise<IcsImportResult>,
  }
}

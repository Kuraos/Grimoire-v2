import { describe, expect, test } from 'vitest'
import { applyCalendarQueue, calendarRequests, masterOf, occurrencesIn, sessionSlot } from './calendar'
import { dayDots, eventPayload, monthWindow, type EventFormValues } from '../pages/Calendar'
import { DOT_COLORS } from '../utils'
import type { ApiRequest } from './client'
import type { CalendarData, CalendarEvent, EventInput } from '../types'

// fase-5-calendario.md, 5.6.3. Las ocurrencias, contra los mismos casos de `domain/tests/calendar.rs`.

const occ = (id: string, start_at: string, series_start: string, extra: Partial<CalendarEvent> = {}): CalendarEvent => ({
  id, title: id, category: null, color: '#6f93e0', start_at, end_at: null, notes: null,
  recurrence: 'weekly', recurrence_until: null, series_start, is_occurrence: start_at !== series_start, ...extra,
})

const entry = (request: ApiRequest, status: 'pending' | 'success' | 'error' = 'pending') => ({ request, status })

describe('occurrencesIn', () => {
  test('serie semanal en un mes, y salta directo a noviembre', () => {
    expect(occurrencesIn('2026-08-05T09:30', 'weekly', '2026-11-28', '2026-08-01', '2026-08-31')).toEqual([
      '2026-08-05T09:30', '2026-08-12T09:30', '2026-08-19T09:30', '2026-08-26T09:30',
    ])
    expect(occurrencesIn('2026-08-05T09:30', 'weekly', '2026-11-28', '2026-11-20', '2026-12-31')).toEqual([
      '2026-11-25T09:30',
    ])
  })

  test('until inclusivo, bordes de la ventana, cambio de año y evento suelto', () => {
    expect(occurrencesIn('2026-10-01T06:00', 'daily', '2026-10-03', '2026-09-01', '2026-10-31')).toEqual([
      '2026-10-01T06:00', '2026-10-02T06:00', '2026-10-03T06:00',
    ])
    expect(occurrencesIn('2026-08-05T23:59', 'weekly', null, '2026-08-12', '2026-08-19')).toEqual([
      '2026-08-12T23:59', '2026-08-19T23:59',
    ])
    expect(occurrencesIn('2026-12-29T20:00', 'weekly', null, '2027-01-01', '2027-01-14')).toEqual([
      '2027-01-05T20:00', '2027-01-12T20:00',
    ])
    expect(occurrencesIn('2026-08-06T12:00', 'none', null, '2026-08-07', '2026-08-31')).toEqual([])
  })
})

describe('editar una repetición', () => {
  test('el maestro sale de series_start, con la misma duración, no de la fecha de la repetición', () => {
    const e = occ('clase', '2026-08-20T09:30', '2026-08-06T09:30', { end_at: '2026-08-20T10:50' })
    const m = masterOf(e)
    expect(m.start_at).toBe('2026-08-06T09:30')
    expect(m.end_at).toBe('2026-08-06T10:50')
    // lo que el formulario manda al editar lleva la fecha de la serie
    const sent = calendarRequests.update(m, { title: 'Ondas', start_at: m.start_at })
    expect(sent).toMatchObject({ method: 'PATCH', path: '/calendar/events/clase', body: { start_at: '2026-08-06T09:30' } })
  })
})

describe('applyCalendarQueue', () => {
  const server: CalendarData = {
    events: [
      occ('clase', '2026-08-06T09:30', '2026-08-06T09:30'),
      occ('clase', '2026-08-13T09:30', '2026-08-06T09:30'),
      occ('suelto', '2026-08-10T15:00', '2026-08-10T15:00', { recurrence: 'none' }),
    ],
    days: [],
    sessions: [],
  }
  const win = ['2026-08-01', '2026-08-16'] as const

  test('crear una serie la muestra expandida antes de sincronizar', () => {
    const input: EventInput = {
      title: 'Taller', category: null, color: '#6f93e0', start_at: '2026-08-03T18:00', end_at: '2026-08-03T19:00',
      notes: null, recurrence: 'weekly', recurrence_until: '2026-08-10',
    }
    const out = applyCalendarQueue(server, [entry(calendarRequests.create(input))], ...win)!
    const taller = out.events.filter((e) => e.title === 'Taller')
    expect(taller.map((e) => [e.start_at, e.end_at, e.is_occurrence])).toEqual([
      ['2026-08-03T18:00', '2026-08-03T19:00', false],
      ['2026-08-10T18:00', '2026-08-10T19:00', true],
    ])
    // en orden con lo del servidor
    expect(out.events.map((e) => e.start_at)).toEqual([...out.events.map((e) => e.start_at)].sort())
  })

  test('editar la serie mueve todas las repeticiones; borrar las quita todas', () => {
    const m = masterOf(server.events[1])
    const moved = applyCalendarQueue(server, [entry(calendarRequests.update(m, { start_at: '2026-08-07T09:30' }))], ...win)!
    expect(moved.events.filter((e) => e.id === 'clase').map((e) => e.start_at)).toEqual([
      '2026-08-07T09:30', '2026-08-14T09:30',
    ])
    const gone = applyCalendarQueue(server, [entry(calendarRequests.remove({ id: 'clase', title: 'clase' }))], ...win)!
    expect(gone.events.map((e) => e.id)).toEqual(['suelto'])
  })

  test('lo rechazado no se superpone y sin cola se devuelve lo mismo', () => {
    const del = calendarRequests.remove({ id: 'suelto', title: 'suelto' })
    expect(applyCalendarQueue(server, [entry(del, 'error')], ...win)).toBe(server)
    expect(applyCalendarQueue(server, [], ...win)).toBe(server)
  })
})

test('borrar encola un DELETE de la serie', () => {
  expect(calendarRequests.remove({ id: 'abc', title: 'Ondas' })).toEqual({
    method: 'DELETE', path: '/calendar/events/abc', label: 'Borrar «Ondas»',
  })
})

test('un pomodoro de las 23:30 en Bogotá cae en su día, no en el UTC', () => {
  expect(sessionSlot('2026-08-06T04:30:00Z')).toEqual({ date: '2026-08-05', hour: 23 })
})

test('los puntos de cada tipo', () => {
  const dots = dayDots({
    events: [occ('a', '2026-08-05T09:30', '2026-08-05T09:30')],
    days: [
      { date: '2026-08-05', habit_marks: 2, tasks_done: 1, tasks_due: 0 },
      { date: '2026-08-09', habit_marks: 0, tasks_done: 0, tasks_due: 3 },
    ],
    sessions: [],
  })
  expect(dots).toEqual({
    '2026-08-05': [DOT_COLORS.event, DOT_COLORS.habit, DOT_COLORS.taskDone],
    '2026-08-09': [DOT_COLORS.taskDue],
  })
})

test('la ventana del mes lleva una semana a cada lado', () => {
  expect(monthWindow(new Date(2026, 7, 15))).toEqual({ from: '2026-07-25', to: '2026-09-07' })
})

describe('eventPayload', () => {
  const base: EventFormValues = {
    title: 'Ondas', date: '2026-08-04', startTime: '09:30', endTime: '10:50', category: '', color: '#6f93e0',
    notes: '', recurrence: 'weekly', until: '2026-11-28',
  }

  test('arma el maestro en hora de pared', () => {
    expect(eventPayload(base)).toEqual({
      input: {
        title: 'Ondas', category: null, color: '#6f93e0', notes: null, start_at: '2026-08-04T09:30',
        end_at: '2026-08-04T10:50', recurrence: 'weekly', recurrence_until: '2026-11-28',
      },
    })
    // sin repetición, «hasta» no viaja
    expect(eventPayload({ ...base, recurrence: 'none' })).toMatchObject({ input: { recurrence_until: null } })
  })

  test('no envía sin título ni con fechas al revés', () => {
    expect(eventPayload({ ...base, title: '  ' })).toEqual({ problem: 'Escribe un título' })
    expect(eventPayload({ ...base, endTime: '09:00' })).toEqual({ problem: 'El fin va antes del inicio' })
    expect(eventPayload({ ...base, until: '2026-08-01' })).toEqual({ problem: '«Hasta» va antes del primer evento' })
  })
})

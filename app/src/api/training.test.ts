import { describe, expect, test, vi } from 'vitest'
import {
  applyMetricQueue, applyTrainingQueue, EMPTY_SET, exerciseId, metricRequest, planGoal, planSession, trainingRequests,
  weekStart, type SessionDraft,
} from './training'
import { persistedQuery } from './sync'
import { dayTitle } from '../pages/Training'
import type { ApiRequest } from './client'
import type { BodyMetricSeries, Exercise, Habit, TrainingData, TrainingSession } from '../types'

vi.mock('@aparajita/capacitor-secure-storage', () => ({ SecureStorage: {} }))

// fase-5-entrenamiento.md, 5.7.5 y 5.7.6.

// 17:00 UTC del martes 22 de diciembre: mediodía en Bogotá
const NOW = new Date('2026-12-22T17:00:00Z')
const TODAY = '2026-12-22'

const habit = (extra: Partial<Habit> = {}): Habit => ({
  id: 'h-palestra', name: 'Palestra', category: 'fisico', frequency: 'daily', days: null, target_per_week: 1,
  xp_reward: 10, color: '#c96b4a', active: true, notes: null, tags: null, created_at: '2026-01-01T00:00:00Z',
  streak: 0, completion_rate: 0, done_today: false, last_mark: null, ...extra,
})

const exercise = (name: string): Exercise => ({
  id: exerciseId(name)!, name, muscle_group: null, archived: 0, progresses_from_id: null, notes: null,
  mastery_reps: null, created_at: '2026-01-01T00:00:00Z',
})

const draft = (extra: Partial<SessionDraft> = {}): SessionDraft => ({
  kind: 'strength', date: TODAY, name: '', habitId: '', duration: '', notes: '', intensity: null,
  techniques: '', cardioKind: 'run', distance: '', sets: [{ ...EMPTY_SET }], ...extra,
})

const plan = (d: SessionDraft, habits: Habit[] = [], exercises: Exercise[] = []) => {
  const p = planSession(d, { now: NOW, exercises, habits })
  if ('error' in p) throw new Error(p.error)
  return p
}

const body = (r: ApiRequest) => r.body as Record<string, unknown>

describe('exerciseId', () => {
  test('el mismo v5 que el dominio y el worker (5.7.1)', () => {
    expect(exerciseId('Press Banca ')).toBe('95f169bb-b41f-5419-b7fe-3552cbaeaaa6')
    expect(exerciseId('  press banca')).toBe('95f169bb-b41f-5419-b7fe-3552cbaeaaa6')
    expect(exerciseId('   ')).toBeNull()
  })
})

describe('planSession', () => {
  test('un ejercicio nuevo se encola antes que la sesión, con el mismo id en las series', () => {
    const p = plan(draft({ sets: [
      { exercise: 'Press Banca ', reps: '5', weight: '80', rpe: '8' },
      { exercise: 'press banca', reps: '5', weight: '82,5', rpe: '' },
      { exercise: 'Sentadilla', reps: '3', weight: '100', rpe: '' },
    ] }), [], [exercise('Sentadilla')])
    expect(p.requests.map((r) => `${r.method} ${r.path}`)).toEqual([
      'POST /training/exercises', 'POST /training/sessions',
    ])
    expect(p.requests[0].body).toEqual({ id: '95f169bb-b41f-5419-b7fe-3552cbaeaaa6', name: 'Press Banca' })
    expect(body(p.requests[1]).sets).toEqual([
      { exercise_id: '95f169bb-b41f-5419-b7fe-3552cbaeaaa6', reps: 5, weight_g: 80_000, rpe: 8 },
      { exercise_id: '95f169bb-b41f-5419-b7fe-3552cbaeaaa6', reps: 5, weight_g: 82_500, rpe: null },
      { exercise_id: exerciseId('Sentadilla'), reps: 3, weight_g: 100_000, rpe: null },
    ])
  })

  test('las filas de serie vacías no se envían; una a medias se dice antes de encolar', () => {
    const p = plan(draft({ sets: [{ ...EMPTY_SET }, { exercise: 'Dominadas', reps: '8', weight: '0', rpe: '' }, { ...EMPTY_SET }] }))
    expect(body(p.requests.at(-1)!).sets).toHaveLength(1)
    expect(planSession(draft({ sets: [{ exercise: 'Dominadas', reps: '8', weight: '', rpe: '' }] }), { now: NOW, exercises: [], habits: [] }))
      .toEqual({ error: 'Serie 1: falta el peso (0 si es con el cuerpo)' })
  })

  test('con un hábito y fecha de hoy: la marca va después de la sesión y la sesión lleva su id', () => {
    const p = plan(draft({ habitId: 'h-palestra' }), [habit()])
    expect(p.requests.map((r) => r.path)).toEqual(['/training/sessions', '/habits/h-palestra/complete'])
    const mark = body(p.requests[1])
    expect(mark.local_date).toBe(TODAY)
    expect(body(p.requests[0])).toMatchObject({ habit_id: 'h-palestra', habit_mark_id: mark.id, logged_on: TODAY })
    expect(p.note).toEqual({ title: 'Hábito marcado', body: 'Palestra' })
  })

  test('sin marca si la fecha no es hoy; el hábito se guarda igual para sugerirlo', () => {
    const p = plan(draft({ habitId: 'h-palestra', date: '2026-12-20' }), [habit()])
    expect(p.requests.map((r) => r.path)).toEqual(['/training/sessions'])
    expect(body(p.requests[0])).toMatchObject({ habit_id: 'h-palestra', habit_mark_id: null, local_date: '2026-12-20', logged_on: TODAY })
    expect(p.note?.body).toBe('Fecha pasada: Palestra no se marca')
  })

  test('sin marca si ya estaba marcado hoy', () => {
    const p = plan(draft({ habitId: 'h-palestra' }), [habit({ done_today: true })])
    expect(p.requests.map((r) => r.path)).toEqual(['/training/sessions'])
    expect(body(p.requests[0]).habit_mark_id).toBeNull()
    expect(p.note?.body).toBe('Palestra ya estaba marcado hoy')
  })

  test('solo viajan los campos de la modalidad (el dominio rechaza los de otra aunque vengan en 0)', () => {
    const cardio = body(plan(draft({ kind: 'cardio', distance: '6,4', duration: '34', intensity: 3, techniques: 'x' })).requests[0])
    expect(cardio).toMatchObject({ kind: 'cardio', cardio_kind: 'run', distance_m: 6400, duration_s: 2040, sets: [] })
    expect(cardio).not.toHaveProperty('intensity')
    expect(cardio).not.toHaveProperty('techniques')
    const hema = body(plan(draft({ kind: 'hema', intensity: 4, techniques: ' Zwerchhau ', distance: '5' })).requests[0])
    expect(hema).toMatchObject({ intensity: 4, techniques: 'Zwerchhau', sets: [] })
    expect(hema).not.toHaveProperty('distance_m')
  })

  test('fecha futura: no se encola', () => {
    expect(planSession(draft({ date: '2026-12-23' }), { now: NOW, exercises: [], habits: [] })).toEqual({ error: 'La fecha no puede ser futura' })
  })
})

const session = (id: string, local_date: string, extra: Partial<TrainingSession> = {}): TrainingSession => ({
  id, kind: 'strength', local_date, name: null, duration_s: null, notes: null, intensity: null, techniques: null,
  cardio_kind: null, distance_m: null, habit_id: null, habit_mark_id: null, habit_marked: false,
  created_at: `${local_date}T12:00:00Z`, sets: [], volume_g: 1000, set_count: 1, pace_s_per_km: null, ...extra,
})

const data = (sessions: TrainingSession[], today: TrainingSession | null = null): TrainingData => ({
  rubric: { today, sessions_this_week: 1, days_this_week: 1, volume_this_week_g: 1000 },
  sessions, next_cursor: null, exercises: [], templates: [],
  suggested_habit: { strength: null, hema: null, cardio: null },
  goals: [], hints: [], volume: [], featured: [],
})

const pending = (request: ApiRequest) => ({ request, status: 'pending' as const })

describe('applyTrainingQueue', () => {
  test('una sesión asentada sin conexión aparece en la bitácora y en la rúbrica', () => {
    const server = data([session('s-lunes', '2026-12-21'), session('s-viejo', '2026-12-10')])
    const p = plan(draft({ name: 'Empuje', habitId: 'h-palestra', sets: [{ exercise: 'Press Banca', reps: '5', weight: '80', rpe: '' }] }), [habit()])
    const out = applyTrainingQueue(server, p.requests.map(pending), TODAY)!
    const id = body(p.requests[1]).id
    expect(out.sessions.map((s) => s.id)).toEqual([id, 's-lunes', 's-viejo'])
    expect(out.rubric.today).toMatchObject({ id, name: 'Empuje', set_count: 1, habit_marked: true, volume_g: null })
    // martes nuevo en la semana del lunes 21: una sesión y un día más; el volumen no se predice
    expect(out.rubric).toMatchObject({ sessions_this_week: 2, days_this_week: 2, volume_this_week_g: 1000 })
    expect(out.exercises.map((e) => e.name)).toEqual(['Press Banca'])
    // reintento: la misma petición dos veces no duplica
    expect(applyTrainingQueue(server, [...p.requests, ...p.requests].map(pending), TODAY)!.sessions).toHaveLength(3)
  })

  test('una sesión de otra semana no toca la rúbrica; una rechazada no aparece', () => {
    const server = data([session('s-lunes', '2026-12-21')])
    const p = plan(draft({ date: '2026-12-14' }))
    const out = applyTrainingQueue(server, p.requests.map(pending), TODAY)!
    expect(out.sessions.map((s) => s.local_date)).toEqual(['2026-12-21', '2026-12-14'])
    expect(out.rubric).toEqual(server.rubric)
    expect(applyTrainingQueue(server, [{ request: p.requests[0], status: 'error' }], TODAY)).toBe(server)
  })

  test('borrar saca la sesión de la bitácora y de la rúbrica', () => {
    const hoy = session('s-hoy', TODAY)
    const server = data([hoy, session('s-lunes', '2026-12-21')], hoy)
    const out = applyTrainingQueue(server, [pending(trainingRequests.remove(hoy))], TODAY)!
    expect(out.sessions.map((s) => s.id)).toEqual(['s-lunes'])
    expect(out.rubric.today).toBeNull()
  })
})

test('semana ISO y título del día, del texto, sin zona', () => {
  expect(weekStart('2026-12-22')).toBe('2026-12-21')
  expect(weekStart('2026-12-21')).toBe('2026-12-21')
  expect(weekStart('2027-01-03')).toBe('2026-12-28')
  expect(dayTitle('2026-12-22')).toBe('Martes, 22 de diciembre')
})

test('va a disco la lectura principal, no la bitácora paginada ni las curvas', () => {
  expect(persistedQuery(['training'], NOW.getTime())).toBe(true)
  expect(persistedQuery(['training', 'sessions', 'x'], NOW.getTime())).toBe(false)
  expect(persistedQuery(['training', 'progress', 'x'], NOW.getTime())).toBe(false)
})

describe('metas', () => {
  const goal = { exercise: 'Press Banca ', weight: '100', reps: '1', deadline: '' }

  test('con un ejercicio nuevo se encola el ejercicio y después la meta, con el mismo id', () => {
    const p = planGoal(goal, [])
    if ('error' in p) throw new Error(p.error)
    expect(p.requests.map((r) => r.path)).toEqual(['/training/exercises', '/training/goals'])
    expect(body(p.requests[0])).toEqual({ id: exerciseId('Press Banca'), name: 'Press Banca' })
    expect(body(p.requests[1])).toMatchObject({
      exercise_id: exerciseId('Press Banca'), target_weight_g: 100_000, target_reps: 1, deadline: null,
    })
    // ya existe: solo la meta
    expect(planGoal(goal, [exercise('Press Banca')])).toMatchObject({ requests: [{ path: '/training/goals' }] })

    const out = applyTrainingQueue(data([]), p.requests.map(pending), TODAY)!
    // el progreso no se predice: null, no 0
    expect(out.goals).toMatchObject([{ exercise_id: exerciseId('Press Banca'), best_weight_g: null, achieved_at: null }])
    const gone = trainingRequests.removeGoal(out.goals[0], 'Press Banca')
    expect(applyTrainingQueue(data([]), [...p.requests, gone].map(pending), TODAY)!.goals).toEqual([])
  })

  test('sin peso es una meta a peso corporal; sin ejercicio o con reps malas no se encola', () => {
    expect(planGoal({ ...goal, weight: '', reps: '10' }, [exercise('Press Banca')]))
      .toMatchObject({ requests: [{ body: { target_weight_g: 0, target_reps: 10 } }] })
    expect(planGoal({ ...goal, exercise: ' ' }, [])).toHaveProperty('error')
    expect(planGoal({ ...goal, reps: '0' }, [])).toHaveProperty('error')
    expect(planGoal({ ...goal, weight: 'abc' }, [])).toHaveProperty('error')
  })
})

describe('medidas', () => {
  const series: BodyMetricSeries = {
    kind: 'weight', unit: 'kg', count: 4,
    points: [
      { measured_on: '2026-12-18', value_milli: 77_000, trend_milli: 77_000 },
      { measured_on: '2026-12-19', value_milli: 76_000, trend_milli: 76_500 },
      { measured_on: '2026-12-21', value_milli: 78_000, trend_milli: 77_000 },
      { measured_on: TODAY, value_milli: 80_000, trend_milli: 77_750 },
    ],
  }

  test('la del mismo día reemplaza, no acumula, y la tendencia se recalcula', () => {
    const out = applyMetricQueue(series, [pending(metricRequest('weight', TODAY, '76,9', TODAY)!)])!
    expect(out.count).toBe(4)
    expect(out.points).toHaveLength(4)
    // (77 000 + 76 000 + 78 000 + 76 900) / 4 = 76 975
    expect(out.points.at(-1)).toEqual({ measured_on: TODAY, value_milli: 76_900, trend_milli: 76_975 })
    expect(out.points.slice(0, 3)).toEqual(series.points.slice(0, 3))
  })

  test('una de un día anterior entra en su sitio; la de otro tipo no toca la serie', () => {
    const out = applyMetricQueue(series, [pending(metricRequest('weight', '2026-12-20', '77', TODAY)!)])!
    expect(out.count).toBe(5)
    expect(out.points.map((p) => p.measured_on)).toEqual(['2026-12-18', '2026-12-19', '2026-12-20', '2026-12-21', TODAY])
    expect(applyMetricQueue(series, [pending(metricRequest('waist', TODAY, '80', TODAY)!)])).toBe(series)
  })

  test('valor o fecha que no sirven: no hay petición', () => {
    for (const v of ['', '0', '-3', 'abc', '0,0001']) expect(metricRequest('weight', TODAY, v, TODAY)).toBeNull()
    expect(metricRequest('weight', '2026-12-23', '77', TODAY)).toBeNull()
  })
})

import { useInfiniteQuery, useMutation, useQuery } from '@tanstack/react-query'
import { useMemo } from 'react'
import { v5 as uuidv5, v7 as uuidv7 } from 'uuid'
import { BODY_METRIC_MILLI, parseWeight } from '../utils'
import type {
  BodyMetricKind, BodyMetricSeries, CardioKind, CatalogInstalled, Exercise, ExerciseProgress, Habit, MuscleGroup,
  StrengthGoal, TrainingData, TrainingKind, TrainingSession, TrainingSessionsPage,
} from '../types'
import { get, type ApiRequest } from './client'
import { habitRequests, localDate } from './habits'
import { DIRECT_MUTATION, enqueue, useQueue, type QueueEntry } from './queryClient'

/*
 * Entrenamiento (docs/tasks/fase-5-entrenamiento.md, 5.7.5 y 5.7.6). Las lecturas son las cuatro de la
 * decisión 7; las escrituras van por la cola (decisión 8) y la vista optimista se deriva de ella
 * (ADR 0008). Las fechas son texto `YYYY-MM-DD`: ninguna pasa por la zona del dispositivo.
 */

const EXERCISES = '/training/exercises'
const SESSIONS = '/training/sessions'
const GOALS = '/training/goals'
const METRICS = '/training/body-metrics'

/** Los de `domain::training::MUSCLE_GROUPS`, en su orden. Los colores son los de la v1, que ya eran
 *  los de las categorías; ninguno es el dorado. */
export const MUSCLE_GROUPS: MuscleGroup[] = [
  { key: 'legs', name: 'Pierna', color: 'var(--gr-cat-personal)' },
  { key: 'back', name: 'Espalda', color: 'var(--gr-cat-idioma)' },
  { key: 'chest', name: 'Pecho', color: 'var(--gr-cat-fisico)' },
  { key: 'shoulders', name: 'Hombro', color: 'var(--gr-cat-proyecto)' },
  { key: 'arms', name: 'Brazo', color: 'var(--gr-cat-otro)' },
  { key: 'core', name: 'Core', color: 'var(--gr-cat-academico)' },
]

/** Id de un ejercicio: UUID v5 de su nombre recortado y en minúsculas. Espejo de
 *  `domain::training::exercise_id` (decisión 3). `null` si el nombre queda vacío. */
export function exerciseId(name: string): string | null {
  const key = name.trim().toLowerCase()
  return key ? uuidv5(`urn:grimoire:exercise:${key}`, uuidv5.URL) : null
}

export const KIND_LABEL: Record<TrainingKind, string> = { strength: 'Fuerza', hema: 'HEMA', cardio: 'Cardio' }

/** Una serie mientras se escribe: texto, no números. El peso pasa a gramos al guardar (v1). */
export type SetDraft = { exercise: string; reps: string; weight: string; rpe: string }
export const EMPTY_SET: SetDraft = { exercise: '', reps: '', weight: '', rpe: '' }

export type SessionDraft = {
  kind: TrainingKind
  date: string
  name: string
  habitId: string
  /** minutos */
  duration: string
  notes: string
  intensity: number | null
  techniques: string
  cardioKind: CardioKind
  /** kilómetros, con coma o punto */
  distance: string
  sets: SetDraft[]
}

/** Topes del dominio (`validate_session`): lo que el servidor rechazaría se dice antes de encolar. */
const MAX_SETS = 100
const MAX_REPS = 1000
const MAX_DURATION_S = 86_400
const MAX_DISTANCE_M = 1_000_000

const intIn = (text: string, lo: number, hi: number): number | null => {
  const n = Number(text.trim())
  return Number.isInteger(n) && n >= lo && n <= hi ? n : null
}

/** Minutos tecleados → segundos; vacío es `null`. */
export const durationSeconds = (minutes: string): number | null => {
  const n = Number(minutes.trim().replace(',', '.'))
  return minutes.trim() && n > 0 ? Math.round(n * 60) : null
}

/** Kilómetros tecleados → metros; vacío o cero es `null`. */
export const distanceMeters = (km: string): number | null => {
  const n = Number(km.trim().replace(',', '.'))
  return n > 0 ? Math.round(n * 1000) : null
}

const newExercise = (id: string, raw: string): ApiRequest => {
  const name = raw.trim()
  return { method: 'POST', path: EXERCISES, body: { id, name }, label: `Crear el ejercicio «${name}»` }
}

const activeIds = (exercises: Exercise[]) => new Set(exercises.filter((e) => !e.archived).map((e) => e.id))

type Note = { title: string; body: string }

export type SessionPlan = { requests: ApiRequest[]; note: Note | null } | { error: string }

/**
 * Lo que se encola al asentar, en orden: los ejercicios nuevos, la sesión y la marca del hábito
 * (decisión 5). La marca solo si la fecha es hoy y el hábito no está ya marcado según la lista en
 * caché; la sesión guarda el hábito igual, para sugerirlo la próxima vez.
 */
export function planSession(d: SessionDraft, ctx: { now: Date; exercises: Exercise[]; habits: Habit[] }): SessionPlan {
  // «hoy» y el día de la marca salen del mismo instante: cerca de medianoche no se separan
  const today = localDate(ctx.now)
  if (d.date > today) return { error: 'La fecha no puede ser futura' }
  const duration_s = durationSeconds(d.duration)
  if (duration_s !== null && duration_s > MAX_DURATION_S) return { error: 'La duración pasa de 24 horas' }

  const requests: ApiRequest[] = []
  const sets: { exercise_id: string; reps: number; weight_g: number; rpe: number | null }[] = []
  if (d.kind === 'strength') {
    const known = activeIds(ctx.exercises)
    for (const [i, s] of d.sets.entries()) {
      // una fila sin tocar no es una serie: la deja la plantilla o «Añadir serie»
      if (!s.exercise.trim() && !s.reps.trim() && !s.weight.trim() && !s.rpe.trim()) continue
      const id = exerciseId(s.exercise)
      const reps = intIn(s.reps, 1, MAX_REPS)
      const weight_g = parseWeight(s.weight)
      const rpe = s.rpe.trim() ? intIn(s.rpe, 1, 10) : null
      if (!id) return { error: `Serie ${i + 1}: falta el ejercicio` }
      if (reps === null) return { error: `Serie ${i + 1}: las repeticiones van de 1 a ${MAX_REPS}` }
      if (weight_g === null) return { error: `Serie ${i + 1}: falta el peso (0 si es con el cuerpo)` }
      if (s.rpe.trim() && rpe === null) return { error: `Serie ${i + 1}: el RPE va de 1 a 10` }
      if (!known.has(id)) {
        known.add(id)
        requests.push(newExercise(id, s.exercise))
      }
      sets.push({ exercise_id: id, reps, weight_g, rpe })
    }
    if (sets.length > MAX_SETS) return { error: `Una sesión admite hasta ${MAX_SETS} series` }
  }
  const distance_m = d.kind === 'cardio' ? distanceMeters(d.distance) : null
  if (distance_m !== null && distance_m > MAX_DISTANCE_M) return { error: 'La distancia pasa de 1000 km' }

  const habit = ctx.habits.find((h) => h.id === d.habitId) ?? null
  const mark = habit && d.date === today && !habit.done_today ? habitRequests.complete(habit, ctx.now) : null
  const id = uuidv7()
  requests.push({
    method: 'POST',
    path: SESSIONS,
    body: {
      id,
      kind: d.kind,
      local_date: d.date,
      logged_on: today,
      name: d.name.trim() || null,
      duration_s,
      notes: d.notes.trim() || null,
      habit_id: habit?.id ?? null,
      habit_mark_id: (mark?.body as { id: string } | undefined)?.id ?? null,
      sets,
      ...(d.kind === 'hema' ? { intensity: d.intensity, techniques: d.techniques.trim() || null } : {}),
      ...(d.kind === 'cardio' ? { cardio_kind: d.cardioKind, distance_m } : {}),
    },
    label: `Asentar la sesión de ${KIND_LABEL[d.kind].toLowerCase()} del ${d.date}`,
  })
  if (mark) requests.push(mark)

  const note: Note | null = !habit
    ? null
    : mark
      ? { title: 'Hábito marcado', body: habit.name }
      : d.date !== today
        ? { title: 'Sesión asentada', body: `Fecha pasada: ${habit.name} no se marca` }
        : { title: 'Sesión asentada', body: `${habit.name} ya estaba marcado hoy` }
  return { requests, note }
}

export type GoalDraft = { exercise: string; weight: string; reps: string; deadline: string }

/** Lo que se encola al declarar una meta: el ejercicio si es nuevo, y la meta. Sin peso es una meta a
 *  peso corporal, de 0 kg (v1). */
export function planGoal(d: GoalDraft, exercises: Exercise[]): { requests: ApiRequest[] } | { error: string } {
  const exercise_id = exerciseId(d.exercise)
  if (!exercise_id) return { error: 'Falta el ejercicio' }
  const target_weight_g = parseWeight(d.weight || '0')
  if (target_weight_g === null) return { error: 'El objetivo no es un peso válido' }
  const target_reps = intIn(d.reps, 1, MAX_REPS)
  if (target_reps === null) return { error: `Las repeticiones van de 1 a ${MAX_REPS}` }
  return {
    requests: [
      ...(activeIds(exercises).has(exercise_id) ? [] : [newExercise(exercise_id, d.exercise)]),
      {
        method: 'POST',
        path: GOALS,
        body: { id: uuidv7(), exercise_id, target_weight_g, target_reps, deadline: d.deadline || null },
        label: `Declarar la meta de «${d.exercise.trim()}»`,
      },
    ],
  }
}

/** Medida tecleada → la petición; `null` si el valor o la fecha no sirven. */
export function metricRequest(kind: BodyMetricKind, day: string, value: string, today: string): ApiRequest | null {
  const value_milli = Math.round(Number(value.trim().replace(',', '.')) * BODY_METRIC_MILLI)
  if (!Number.isSafeInteger(value_milli) || value_milli <= 0 || !day || day > today) return null
  return {
    method: 'POST',
    path: METRICS,
    body: { id: uuidv7(), kind, measured_on: day, value_milli },
    label: `Anotar la medida del ${day}`,
  }
}

export const trainingRequests = {
  removeGoal: (g: Pick<StrengthGoal, 'id'>, exercise: string): ApiRequest => ({
    method: 'DELETE',
    path: `${GOALS}/${g.id}`,
    label: `Retirar la meta de «${exercise}»`,
  }),
  remove: (s: Pick<TrainingSession, 'id' | 'local_date'>): ApiRequest => ({
    method: 'DELETE',
    path: `${SESSIONS}/${s.id}`,
    label: `Borrar la sesión del ${s.local_date}`,
  }),
}

/** El lunes de la semana ISO de `day`. Aritmética de fechas leídas como UTC: ninguna zona entra. */
export function weekStart(day: string): string {
  const ms = Date.parse(`${day}T00:00Z`)
  const back = (new Date(ms).getUTCDay() + 6) % 7
  return new Date(ms - back * 86_400_000).toISOString().slice(0, 10)
}

/** El cuerpo de `POST /training/sessions`: los campos de otra modalidad no vienen. */
type NewSessionBody = Pick<TrainingSession, 'id' | 'kind' | 'local_date'> &
  Partial<Pick<TrainingSession, 'name' | 'duration_s' | 'notes' | 'intensity' | 'techniques' | 'cardio_kind' | 'distance_m' | 'habit_id' | 'habit_mark_id'>> & {
    sets: { exercise_id: string; reps: number; weight_g: number; rpe: number | null }[]
  }

/** Una sesión que todavía está en la cola, como se pinta: volumen y ritmo no se predicen (decisión 8). */
function pendingSession(b: NewSessionBody): TrainingSession {
  return {
    name: null, duration_s: null, notes: null, intensity: null, techniques: null, cardio_kind: null,
    distance_m: null, habit_id: null, habit_mark_id: null,
    ...b,
    habit_marked: b.habit_mark_id != null,
    created_at: '',
    sets: b.sets.map((s, position) => ({ ...s, position, est_1rm_g: 0, low_confidence: false })),
    volume_g: null,
    set_count: b.sets.length,
    pace_s_per_km: null,
  }
}

const newest = (a: TrainingSession, b: TrainingSession) =>
  b.local_date.localeCompare(a.local_date) || b.id.localeCompare(a.id)

const live = (status: QueueEntry['status']) => status === 'pending' || status === 'success'

/** Sesiones (o metas) que la cola borra: las sesiones también salen de las páginas de la bitácora. */
export function queuedDeletes(entries: Pick<QueueEntry, 'request' | 'status'>[], base = SESSIONS): Set<string> {
  const out = new Set<string>()
  for (const { request: r, status } of entries) {
    if (live(status) && r.method === 'DELETE' && r.path.startsWith(`${base}/`)) out.add(r.path.slice(base.length + 1))
  }
  return out
}

/**
 * `GET /training` con la cola encima: los ejercicios nuevos, las sesiones asentadas (en la
 * bitácora y en la rúbrica), las metas declaradas y lo borrado. No se predicen volumen, curva,
 * pistas ni el progreso o el sello de una meta.
 */
export function applyTrainingQueue(
  data: TrainingData | undefined,
  entries: Pick<QueueEntry, 'request' | 'status'>[],
  today: string,
): TrainingData | undefined {
  if (!data) return data
  let { exercises, sessions, rubric, goals } = data
  const monday = weekStart(today)
  for (const { request: r, status } of entries) {
    if (!live(status) || r.method !== 'POST') continue
    if (r.path === EXERCISES) {
      const { id, name } = r.body as { id: string; name: string }
      const had = exercises.find((e) => e.id === id)
      if (had && !had.archived) continue
      exercises = had
        ? exercises.map((e) => (e.id === id ? { ...e, archived: 0 } : e))
        : [...exercises, {
            id, name, muscle_group: null, archived: 0, progresses_from_id: null, notes: null,
            mastery_reps: null, created_at: '',
          }]
    } else if (r.path === GOALS) {
      const b = r.body as Pick<StrengthGoal, 'id' | 'exercise_id' | 'target_weight_g' | 'target_reps' | 'deadline'>
      if (goals.some((g) => g.id === b.id)) continue
      goals = [...goals, { ...b, achieved_at: null, archived: false, created_at: '', best_weight_g: null, qualifying_sets: null }]
    } else if (r.path === SESSIONS) {
      const s = pendingSession(r.body as NewSessionBody)
      if (sessions.some((x) => x.id === s.id)) continue
      // ponytail: el día cuenta como nuevo si ninguna de las 8 últimas cae en él; con más de 8
      // sesiones en la semana podría contarlo dos veces hasta el refresco
      const inWeek = s.local_date >= monday && s.local_date <= today
      const newDay = inWeek && !sessions.some((x) => x.local_date === s.local_date)
      rubric = {
        ...rubric,
        today: s.local_date === today ? s : rubric.today,
        sessions_this_week: rubric.sessions_this_week + (inWeek ? 1 : 0),
        days_this_week: rubric.days_this_week + (newDay ? 1 : 0),
      }
      sessions = [...sessions, s].sort(newest)
    }
  }
  const gone = queuedDeletes(entries)
  if (gone.size > 0) {
    sessions = sessions.filter((s) => !gone.has(s.id))
    if (rubric.today && gone.has(rubric.today.id)) {
      rubric = { ...rubric, today: sessions.find((s) => s.local_date === today) ?? null }
    }
  }
  const retired = queuedDeletes(entries, GOALS)
  if (retired.size > 0) goals = goals.filter((g) => !retired.has(g.id))
  if (exercises === data.exercises && sessions === data.sessions && rubric === data.rubric && goals === data.goals) return data
  return { ...data, exercises, sessions, rubric, goals }
}

/** Puntos que manda el servidor (`METRIC_POINTS`). */
const METRIC_POINTS = 90

/** La serie con las medidas de la cola encima: la del mismo día se reemplaza. La tendencia es la media
 *  de las 4 últimas, como `domain::training::body_trend`. */
export function applyMetricQueue(
  series: BodyMetricSeries | undefined,
  entries: Pick<QueueEntry, 'request' | 'status'>[],
): BodyMetricSeries | undefined {
  if (!series) return series
  const byDay = new Map(series.points.map((p) => [p.measured_on, p.value_milli]))
  let count = series.count
  let touched = false
  for (const { request: r, status } of entries) {
    if (!live(status) || r.method !== 'POST' || r.path !== METRICS) continue
    const b = r.body as { kind: BodyMetricKind; measured_on: string; value_milli: number }
    if (b.kind !== series.kind) continue
    touched = true
    if (!byDay.has(b.measured_on)) count += 1
    byDay.set(b.measured_on, b.value_milli)
  }
  if (!touched) return series
  const days = [...byDay].sort(([a], [b]) => a.localeCompare(b)).slice(-METRIC_POINTS)
  const points = days.map(([measured_on, value_milli], i) => {
    const last = days.slice(Math.max(0, i - 3), i + 1)
    return { measured_on, value_milli, trend_milli: Math.round(last.reduce((a, [, v]) => a + v, 0) / last.length) }
  })
  return { ...series, count, points }
}

export function useTraining() {
  const query = useQuery({ queryKey: ['training'], queryFn: () => get<TrainingData>('/training') })
  const queue = useQueue()
  const today = localDate(new Date())
  const data = useMemo(() => applyTrainingQueue(query.data, queue, today), [query.data, queue, today])
  return { query, data, today }
}

/** La bitácora tras las 8 de `GET /training`, de 50 en 50, desde su `next_cursor`. */
export function useTrainingLog(cursor: string | null, enabled: boolean) {
  const query = useInfiniteQuery({
    queryKey: ['training', 'sessions', cursor],
    queryFn: ({ pageParam }) => get<TrainingSessionsPage>(`${SESSIONS}?cursor=${encodeURIComponent(pageParam)}`),
    initialPageParam: cursor ?? '',
    getNextPageParam: (last) => last.next_cursor ?? undefined,
    enabled: enabled && cursor !== null,
  })
  const queue = useQueue()
  const sessions = useMemo(() => {
    const gone = queuedDeletes(queue)
    return (query.data?.pages ?? []).flatMap((p) => p.sessions).filter((s) => !gone.has(s.id))
  }, [query.data, queue])
  return { query, sessions }
}

export const useExerciseProgress = (id: string | null) =>
  useQuery({
    queryKey: ['training', 'progress', id],
    queryFn: () => get<ExerciseProgress>(`${EXERCISES}/${id}/progress`),
    enabled: id !== null,
  })

export function useBodyMetrics(kind: BodyMetricKind) {
  const query = useQuery({
    queryKey: ['training', 'metrics', kind],
    queryFn: () => get<BodyMetricSeries>(`${METRICS}?kind=${kind}`),
  })
  const queue = useQueue()
  const series = useMemo(() => applyMetricQueue(query.data, queue), [query.data, queue])
  return { query, series }
}

/** Instalar el catálogo de calistenia, fuera de la cola: trae un informe (decisión 2). */
export function useCatalogInstall() {
  const m = useMutation<unknown, Error, ApiRequest>({ mutationKey: DIRECT_MUTATION })
  return {
    pending: m.isPending,
    run: () => m.mutateAsync({ method: 'POST', path: '/training/catalog/calistenia' }) as Promise<CatalogInstalled>,
  }
}

export const trainingActions = {
  /** Encola en orden lo que decidió `planSession`, `planGoal` o `metricRequest`. */
  save: (requests: ApiRequest[]) => requests.forEach(enqueue),
  remove: (s: Pick<TrainingSession, 'id' | 'local_date'>) => enqueue(trainingRequests.remove(s)),
  removeGoal: (g: Pick<StrengthGoal, 'id'>, exercise: string) => enqueue(trainingRequests.removeGoal(g, exercise)),
}

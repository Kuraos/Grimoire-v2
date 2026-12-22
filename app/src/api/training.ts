import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import { useMemo } from 'react'
import { v5 as uuidv5, v7 as uuidv7 } from 'uuid'
import { parseWeight } from '../utils'
import type {
  BodyMetricKind, BodyMetricSeries, CardioKind, Exercise, ExerciseProgress, Habit, TrainingData,
  TrainingKind, TrainingSession, TrainingSessionsPage,
} from '../types'
import { get, type ApiRequest } from './client'
import { habitRequests, localDate } from './habits'
import { enqueue, useQueue, type QueueEntry } from './queryClient'

/*
 * Entrenamiento (docs/tasks/fase-5-entrenamiento.md, 5.7.5). Las lecturas son las cuatro de la
 * decisión 7; las escrituras van por la cola (decisión 8) y la vista optimista se deriva de ella
 * (ADR 0008). Las fechas son texto `YYYY-MM-DD`: ninguna pasa por la zona del dispositivo.
 */

const EXERCISES = '/training/exercises'
const SESSIONS = '/training/sessions'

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
    const known = new Set(ctx.exercises.filter((e) => !e.archived).map((e) => e.id))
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
        const name = s.exercise.trim()
        requests.push({ method: 'POST', path: EXERCISES, body: { id, name }, label: `Crear el ejercicio «${name}»` })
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

export const trainingRequests = {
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

/** Sesiones que la cola borra: también salen de las páginas de la bitácora. */
export function queuedDeletes(entries: Pick<QueueEntry, 'request' | 'status'>[]): Set<string> {
  const out = new Set<string>()
  for (const { request: r, status } of entries) {
    if (live(status) && r.method === 'DELETE' && r.path.startsWith(`${SESSIONS}/`)) out.add(r.path.slice(SESSIONS.length + 1))
  }
  return out
}

/**
 * `GET /training` con la cola encima: los ejercicios nuevos, las sesiones asentadas (en la
 * bitácora y en la rúbrica) y las borradas. No se predicen volumen, curva, pistas ni metas.
 */
export function applyTrainingQueue(
  data: TrainingData | undefined,
  entries: Pick<QueueEntry, 'request' | 'status'>[],
  today: string,
): TrainingData | undefined {
  if (!data) return data
  let { exercises, sessions, rubric } = data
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
  if (exercises === data.exercises && sessions === data.sessions && rubric === data.rubric) return data
  return { ...data, exercises, sessions, rubric }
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

export const useBodyMetrics = (kind: BodyMetricKind) =>
  useQuery({
    queryKey: ['training', 'metrics', kind],
    queryFn: () => get<BodyMetricSeries>(`/training/body-metrics?kind=${kind}`),
  })

export const trainingActions = {
  /** Encola en orden lo que `planSession` decidió. */
  save: (requests: ApiRequest[]) => requests.forEach(enqueue),
  remove: (s: Pick<TrainingSession, 'id' | 'local_date'>) => enqueue(trainingRequests.remove(s)),
}

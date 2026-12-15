import { useQuery } from '@tanstack/react-query'
import { useMemo } from 'react'
import type { WeeklyReview, WeekSummary } from '../types'
import { get, type ApiRequest } from './client'
import { enqueue, useQueue, type QueueEntry } from './queryClient'

/*
 * Revisión semanal (docs/tasks/fase-5-revision.md, 5.4.3). Guardar va por la cola como `PUT` por
 * semana: se puede escribir sin señal y reintentar no paga dos veces (decisión 4).
 */

const REVIEWS = '/reviews'

/** Semana ISO `AAAA-Www` de un día `YYYY-MM-DD`, como `reviews::iso_week_of` del servidor. */
export function isoWeekKey(day: string): string {
  const t = new Date(`${day}T00:00:00Z`)
  // el jueves de la misma semana decide el año ISO
  t.setUTCDate(t.getUTCDate() + 4 - (t.getUTCDay() || 7))
  const year = t.getUTCFullYear()
  const week = Math.ceil(((t.getTime() - Date.UTC(year, 0, 1)) / 86_400_000 + 1) / 7)
  return `${year}-W${String(week).padStart(2, '0')}`
}

/** Semanas (1..53) con reseña del año ISO `year`: las de otro año no encienden radios de este. */
export function reviewedWeeks(reviews: Pick<WeeklyReview, 'week_iso'>[], year: number): Set<number> {
  const weeks = new Set<number>()
  for (const r of reviews) {
    const m = /^(\d{4})-W(\d{2})$/.exec(r.week_iso)
    if (m && Number(m[1]) === year) weeks.add(Number(m[2]))
  }
  return weeks
}

export type ReviewText = {
  what_worked: string
  what_failed: string
  next_change: string
  rating: number
}

type SaveBody = ReviewText & { id: string }

export const reviewRequests = {
  save: (week: string, id: string, text: ReviewText): ApiRequest => ({
    method: 'PUT',
    path: `${REVIEWS}/${week}`,
    body: { id, ...text } satisfies SaveBody,
    label: `Reseña de la semana ${week}`,
  }),
}

const savedWeek = (r: ApiRequest): string | null =>
  r.method === 'PUT' && r.path.startsWith(`${REVIEWS}/`) ? r.path.slice(REVIEWS.length + 1) : null

/**
 * El historial con lo que la cola aún no sube encima: una reseña guardada sin señal ya cuenta como
 * guardada (el botón dice «Actualizar») y sale en la lista y en la rueda. Una rechazada no cuenta.
 */
export function applyReviewQueue(
  server: WeeklyReview[] | undefined,
  entries: Pick<QueueEntry, 'request' | 'status'>[],
) {
  let reviews = server ?? []
  const pending = new Set<string>()
  for (const { request, status } of entries) {
    if (status !== 'pending' && status !== 'success') continue
    const week = savedWeek(request)
    if (!week) continue
    if (status === 'pending') pending.add(week)
    const b = request.body as SaveBody
    const old = reviews.find((r) => r.week_iso === week)
    const now = new Date().toISOString()
    const merged: WeeklyReview = {
      id: old?.id ?? b.id,
      week_iso: week,
      what_worked: b.what_worked,
      what_failed: b.what_failed,
      next_change: b.next_change,
      rating: b.rating,
      created_at: old?.created_at ?? now,
      updated_at: now,
    }
    reviews = old ? reviews.map((r) => (r === old ? merged : r)) : [merged, ...reviews]
  }
  return { reviews, pending }
}

export function useReviews() {
  const query = useQuery({ queryKey: ['reviews'], queryFn: () => get<WeeklyReview[]>(REVIEWS) })
  const queue = useQueue()
  const view = useMemo(() => applyReviewQueue(query.data, queue), [query.data, queue])
  return { query, ...view }
}

export const useWeekSummary = () =>
  useQuery({ queryKey: ['reviews', 'summary'], queryFn: () => get<WeekSummary>(`${REVIEWS}/summary`) })

export const reviewActions = {
  /** El id de la reseña de la semana si ya hay una; si no, uno nuevo (lo da quien llama). */
  save: (week: string, id: string, text: ReviewText) => enqueue(reviewRequests.save(week, id, text)),
}

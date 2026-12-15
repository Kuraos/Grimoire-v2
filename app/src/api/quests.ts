import { useQuery } from '@tanstack/react-query'
import { useMemo } from 'react'
import type { Quest } from '../types'
import { get, type ApiRequest } from './client'
import { enqueue, useQueue, type QueueEntry } from './queryClient'

/*
 * Misiones (docs/tasks/fase-5-misiones.md, 5.5.3). Reclamar va por la cola con el `period_key` que
 * la tarjeta mostraba: si sube pasada la medianoche, el servidor todavía acepta el periodo anterior
 * (decisión 3), y reintentar no paga dos veces. El progreso depende de hábitos, tareas, pomodoros y
 * diario: la cola invalida todas las queries al vaciarse, `['quests']` incluida.
 */

const QUESTS = '/quests'

type ClaimBody = { period_key: string }

export const questRequests = {
  claim: (q: Pick<Quest, 'template_key' | 'period_key' | 'title'>): ApiRequest => ({
    method: 'POST',
    path: `${QUESTS}/${q.template_key}/claim`,
    body: { period_key: q.period_key } satisfies ClaimBody,
    label: `Misión «${q.title}»`,
  }),
}

const claimOf = (r: ApiRequest): string | null => {
  const m = r.method === 'POST' ? /^\/quests\/([^/]+)\/claim$/.exec(r.path) : null
  return m ? `${m[1]}:${(r.body as ClaimBody).period_key}` : null
}

/** Lo del servidor con los reclamos de la cola encima: uno sin subir ya se ve reclamado. */
export function applyQuestQueue(server: Quest[] | undefined, entries: Pick<QueueEntry, 'request' | 'status'>[]) {
  if (!server) return server
  const claimed = new Set(
    entries.filter((e) => e.status === 'pending' || e.status === 'success').map((e) => claimOf(e.request)),
  )
  return server.map((q) =>
    !q.claimed && claimed.has(`${q.template_key}:${q.period_key}`) ? { ...q, claimed: true } : q,
  )
}

export function useQuests() {
  const query = useQuery({ queryKey: ['quests'], queryFn: () => get<Quest[]>(QUESTS) })
  const queue = useQueue()
  const quests = useMemo(() => applyQuestQueue(query.data, queue), [query.data, queue])
  return { query, quests }
}

export const questActions = {
  claim: (q: Quest) => enqueue(questRequests.claim(q)),
}

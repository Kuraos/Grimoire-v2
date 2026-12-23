import { useMutation, useQuery } from '@tanstack/react-query'
import { useMemo } from 'react'
import { v7 as uuidv7 } from 'uuid'
import { fold } from '../fuzzy'
import { MONTHS_ES, parseMoney } from '../utils'
import type {
  Account, EntryKind, LedgerCategory, LedgerEntry, LedgerMonth, LedgerMonthReview, LedgerOverview, SavingsGoal,
} from '../types'
import { get, type ApiRequest } from './client'
import { localDate } from './habits'
import { DIRECT_MUTATION, enqueue, useQueue, type QueueEntry } from './queryClient'

/*
 * Erario (docs/tasks/fase-5-erario.md, 5.8.5 y 5.8.6). Los asientos y el cierre van por la cola; arcas,
 * partidas, cercos y reliquias, no (decisión 7). De ella se
 * derivan el libro y el gasto diario; saldos, disponible y reliquias no se predicen: la vista dice
 * cuántos asientos les faltan.
 */

const ENTRIES = '/ledger/entries'
const REVIEWS = '/ledger/reviews'
/** `ledger::MAX_AMOUNT` del dominio. */
const MAX_AMOUNT = 10 ** 12

/** El formulario mientras se escribe: el monto es texto hasta guardar. */
export type EntryDraft = {
  kind: EntryKind
  amount: string
  concept: string
  date: string
  accountId: string
  counterId: string
  categoryId: string
  /** el aporte que ya era, o el que se está haciendo */
  goalId: string | null
}

type EntryBody = Omit<LedgerEntry, 'id' | 'created_at'>

/** La petición de crear (`id: null`) o editar un asiento, o por qué no vale. Son las reglas de
 *  `ledger::validate_entry`: lo que el servidor rechazaría se dice antes de encolar. */
export function planEntry(
  d: EntryDraft,
  ctx: { id: string | null; now: Date; goals: Pick<SavingsGoal, 'id' | 'name' | 'account_id'>[] },
): { request: ApiRequest } | { error: string } {
  const amount_minor = parseMoney(d.amount)
  const concept = d.concept.trim()
  const today = localDate(ctx.now)
  const transfer = d.kind === 'transfer'
  if (amount_minor === null) return { error: 'No se entiende ese monto' }
  if (amount_minor <= 0) return { error: 'El monto va sin signo y es mayor que cero: el tipo decide si suma o resta' }
  if (amount_minor > MAX_AMOUNT) return { error: 'El monto pasa de un billón de pesos' }
  if (!concept) return { error: 'Falta el concepto' }
  if (!d.date) return { error: 'Falta la fecha' }
  if (d.date > today) return { error: 'La fecha no puede ser futura' }
  if (!d.accountId) return { error: 'Falta el arca' }
  if (transfer && (!d.counterId || d.counterId === d.accountId)) return { error: 'Elige un arca de destino distinta de la de origen' }
  const goal = transfer ? ctx.goals.find((g) => g.id === d.goalId) : undefined
  if (goal && goal.account_id !== d.accountId && goal.account_id !== d.counterId) {
    return { error: `Es un aporte a «${goal.name}»: tiene que entrar o salir de su arca` }
  }
  const body: EntryBody = {
    kind: d.kind,
    account_id: d.accountId,
    counter_account_id: transfer ? d.counterId : null,
    category_id: transfer ? null : d.categoryId || null,
    goal_id: transfer ? d.goalId : null,
    amount_minor,
    local_date: d.date,
    concept,
  }
  return {
    request: ctx.id
      ? { method: 'PUT', path: `${ENTRIES}/${ctx.id}`, body, label: `Editar «${concept}»` }
      // `logged_on` es el día del acto: decide el XP aunque suba después (decisión 5)
      : { method: 'POST', path: ENTRIES, body: { id: uuidv7(), logged_on: today, ...body }, label: `Asentar «${concept}»` },
  }
}

/** Lo que se escribe al cerrar un mes. */
export type CloseText = Pick<LedgerMonthReview, 'what_worked' | 'what_leaked' | 'next_change' | 'rating'>
export type MonthClose = CloseText & { id: string }

type AccountInput = Pick<Account, 'name' | 'kind' | 'opening_minor' | 'color'>
type Named = { id: string; name: string }

const retire = (kind: string) => (x: Named): ApiRequest => ({
  method: 'DELETE', path: `/ledger/${kind}/${x.id}`, label: `Retirar «${x.name}»`,
})

export const ledgerRequests = {
  // por la cola
  remove: (e: Pick<LedgerEntry, 'id' | 'concept'>): ApiRequest => ({
    method: 'DELETE', path: `${ENTRIES}/${e.id}`, label: `Borrar «${e.concept}»`,
  }),
  close: (month: string, id: string, text: CloseText): ApiRequest => ({
    method: 'PUT', path: `${REVIEWS}/${month}`, body: { id, ...text }, label: `Cierre de ${monthLabel(month)}`,
  }),
  // directas
  createAccount: (a: AccountInput & { id: string }): ApiRequest => ({
    method: 'POST', path: '/ledger/accounts', body: a, label: `Abrir «${a.name}»`,
  }),
  updateAccount: (a: Named, patch: Partial<AccountInput> | { archived: false }, verb = 'Editar'): ApiRequest => ({
    method: 'PATCH', path: `/ledger/accounts/${a.id}`, body: patch, label: `${verb} «${a.name}»`,
  }),
  retireAccount: retire('accounts'),
  createCategory: (c: Pick<LedgerCategory, 'id' | 'name' | 'kind' | 'color'>): ApiRequest => ({
    method: 'POST', path: '/ledger/categories', body: c, label: `Crear «${c.name}»`,
  }),
  updateCategory: (c: Named, patch: { name: string } | { color: string } | { archived: false }, verb = 'Editar'): ApiRequest => ({
    method: 'PATCH', path: `/ledger/categories/${c.id}`, body: patch, label: `${verb} «${c.name}»`,
  }),
  retireCategory: retire('categories'),
  setBudgets: (month: string, items: { category_id: string; amount_minor: number }[]): ApiRequest => ({
    method: 'PUT', path: `/ledger/budgets/${month}`, body: { items }, label: `Asignaciones de ${monthLabel(month)}`,
  }),
  createGoal: (g: Pick<SavingsGoal, 'id' | 'name' | 'target_minor' | 'account_id' | 'deadline'>): ApiRequest => ({
    method: 'POST', path: '/ledger/goals', body: g, label: `Crear «${g.name}»`,
  }),
  retireGoal: retire('goals'),
}

/** Un cerco escrito: en blanco es 0, «sin cerco»; `null` si no vale. */
export function parseBudget(text: string): number | null {
  if (text.trim() === '') return 0
  const minor = parseMoney(text)
  return minor === null || minor < 0 || minor > MAX_AMOUNT ? null : minor
}

type Queued = Pick<QueueEntry, 'request' | 'status'>

/** Los cambios de asientos de la cola, en orden. Los rechazados no cuentan. `body: null` es borrar. */
function entryChanges(queue: Queued[]) {
  const out: { id: string; created: boolean; body: EntryBody | null }[] = []
  for (const { request: r, status } of queue) {
    if (status !== 'pending' && status !== 'success') continue
    if (r.method === 'POST' && r.path === ENTRIES) {
      const { id, logged_on: _, ...body } = r.body as EntryBody & { id: string; logged_on: string }
      out.push({ id, created: true, body })
    } else if (r.path.startsWith(`${ENTRIES}/`)) {
      const body = r.method === 'DELETE' ? null : (r.body as EntryBody)
      out.push({ id: r.path.slice(ENTRIES.length + 1), created: false, body })
    }
  }
  return out
}

/** Como `MONTH_ENTRIES` del servidor: por día y, dentro del día, lo último anotado primero. */
const newest = (a: LedgerEntry, b: LedgerEntry) =>
  b.local_date.localeCompare(a.local_date) || b.id.localeCompare(a.id)

/**
 * El libro de `month` con la cola encima, y cuántos asientos de ese mes no cuentan todavía en las
 * cifras del servidor. Sin lectura del mes (sin señal y sin caché) quedan los de la cola.
 */
export function applyLedgerQueue(server: LedgerEntry[] | undefined, month: string, queue: Queued[]) {
  const before = new Map((server ?? []).map((e) => [e.id, e]))
  const book = new Map(before)
  const touched = new Set<string>()
  for (const { id, created, body } of entryChanges(queue)) {
    // el servidor ya lo trajo: la cola todavía no lo ha olvidado
    if (created && before.has(id)) continue
    touched.add(id)
    if (body?.local_date.startsWith(month)) book.set(id, { ...body, id, created_at: book.get(id)?.created_at ?? '' })
    else book.delete(id)
  }
  const unsynced = [...touched].filter((id) => before.has(id) || book.has(id)).length
  return { entries: touched.size > 0 ? [...book.values()].sort(newest) : (server ?? []), unsynced }
}

/** Asientos de cualquier mes que los saldos y las reliquias todavía no cuentan. */
export function unsyncedEntries(queue: Queued[]): number {
  const born = new Set<string>()
  const ids = new Set<string>()
  for (const { id, created, body } of entryChanges(queue)) {
    if (created) born.add(id)
    if (body === null && born.has(id)) ids.delete(id)
    else ids.add(id)
  }
  return ids.size
}

/** El cierre del mes con la cola encima: uno sellado sin señal ya cuenta como cerrado. */
export function applyCloseQueue(server: MonthClose | null, month: string, queue: Queued[]): MonthClose | null {
  let review = server
  for (const { request: r, status } of queue) {
    if (r.path === `${REVIEWS}/${month}` && (status === 'pending' || status === 'success')) {
      // el servidor conserva el id del primero
      review = { ...(r.body as MonthClose), ...(review && { id: review.id }) }
    }
  }
  return review
}

/** Como `ledger::month::can_close`: desde el último día del mes y con algún asiento (fila 84). */
export function canClose(month: string, entries: number, today: string): boolean {
  const [y, m] = month.split('-').map(Number)
  const last = new Date(Date.UTC(y, m, 0)).toISOString().slice(0, 10)
  return entries > 0 && today >= last
}

/** La serie de `GET /ledger` por partida, con un total por mes. */
export function trendRows(trend: LedgerOverview['trend'], categories: Pick<LedgerCategory, 'id' | 'name' | 'color'>[]) {
  const months = [...new Set(trend.map((t) => t.month))].sort()
  const series = [...categories, { id: null, ...NO_CATEGORY }]
    .map((c) => ({
      name: c.name,
      color: c.color,
      totals: months.map((m) => trend.find((t) => t.month === m && t.category_id === c.id)?.total_minor ?? 0),
    }))
    .filter((s) => s.totals.some((t) => t > 0))
  return { months, series }
}

/** El gasto de cada día, del libro que se ve (fila 89). */
export function dailySpend(entries: LedgerEntry[]): { date: string; expense_minor: number }[] {
  const days = new Map<string, number>()
  for (const e of entries) {
    if (e.kind === 'expense') days.set(e.local_date, (days.get(e.local_date) ?? 0) + e.amount_minor)
  }
  return [...days].sort(([a], [b]) => a.localeCompare(b)).map(([date, expense_minor]) => ({ date, expense_minor }))
}

export type EntryFilter = 'all' | EntryKind | 'unclassified'

export const isUnclassified = (e: LedgerEntry) => e.kind !== 'transfer' && e.category_id === null

/** Filtro y búsqueda, en el dispositivo: funcionan sin conexión y el concepto no viaja en una URL. */
export function filterEntries(entries: LedgerEntry[], filter: EntryFilter, search: string): LedgerEntry[] {
  const q = fold(search.trim())
  return entries.filter((e) =>
    (filter === 'all' || (filter === 'unclassified' ? isUnclassified(e) : e.kind === filter)) &&
    fold(e.concept).includes(q))
}

/** Lo que no lleva partida, con el color de «otro». */
export const NO_CATEGORY = { name: 'Sin partida', color: 'var(--gr-cat-otro)' }

/** «Diciembre 2026» */
export function monthLabel(month: string): string {
  const [y, m] = month.split('-').map(Number)
  return `${MONTHS_ES[m - 1]} ${y}`
}

/** `AAAA-MM` más `delta` meses. */
export function shiftMonth(month: string, delta: number): string {
  const [y, m] = month.split('-').map(Number)
  const n = y * 12 + m - 1 + delta
  return `${Math.floor(n / 12)}-${String((n % 12) + 1).padStart(2, '0')}`
}

/** Lo que no depende del mes: arcas, partidas, reliquias y la serie. */
export function useLedger() {
  const query = useQuery({ queryKey: ['ledger'], queryFn: () => get<LedgerOverview>('/ledger') })
  const queue = useQueue()
  return { query, data: query.data, unsynced: useMemo(() => unsyncedEntries(queue), [queue]) }
}

export function useLedgerMonth(month: string) {
  const query = useQuery({
    queryKey: ['ledger', 'month', month],
    queryFn: () => get<LedgerMonth>(`/ledger/months/${month}`),
  })
  const queue = useQueue()
  const view = useMemo(() => applyLedgerQueue(query.data?.entries, month, queue), [query.data, month, queue])
  const review = useMemo(() => applyCloseQueue(query.data?.review ?? null, month, queue), [query.data, month, queue])
  return { query, data: query.data, review, ...view }
}

/** Cuántos asientos usa cada partida. Recorre el libro entero: solo al abrir el catálogo. */
export const useLedgerUsage = () =>
  useQuery({
    queryKey: ['ledger', 'usage'],
    queryFn: () => get<{ category_id: string; entry_count: number }[]>('/ledger/categories/usage'),
  })

/** Lo que va fuera de la cola. `run` dice si salió bien: el error ya sale en un toast. */
export function useLedgerDirect() {
  const m = useMutation<unknown, Error, ApiRequest>({ mutationKey: DIRECT_MUTATION })
  return { pending: m.isPending, run: (r: ApiRequest) => m.mutateAsync(r).then(() => true, () => false) }
}

export const ledgerActions = {
  close: (month: string, id: string, text: CloseText) => enqueue(ledgerRequests.close(month, id, text)),
  save: (request: ApiRequest) => enqueue(request),
  remove: (e: Pick<LedgerEntry, 'id' | 'concept'>) => enqueue(ledgerRequests.remove(e)),
}

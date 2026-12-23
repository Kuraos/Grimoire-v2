import { describe, expect, test, vi } from 'vitest'
import {
  applyLedgerQueue, applyCloseQueue, canClose, dailySpend, parseBudget, trendRows, filterEntries, planEntry, ledgerRequests, shiftMonth, unsyncedEntries, type EntryDraft,
} from './ledger'
import { persistedQuery } from './sync'
import { summarizeResults, syncedSummary } from './user'
import type { ApiRequest } from './client'
import type { LedgerEntry, SavingsGoal } from '../types'

vi.mock('@aparajita/capacitor-secure-storage', () => ({ SecureStorage: {} }))

// fase-5-erario.md, 5.8.5. Montos inventados.

const NOW = new Date('2026-12-22T17:00:00Z')
const TODAY = '2026-12-22'

const entry = (id: string, extra: Partial<LedgerEntry> = {}): LedgerEntry => ({
  id, kind: 'expense', account_id: 'efectivo', counter_account_id: null, category_id: 'comida', goal_id: null,
  amount_minor: 1000, local_date: TODAY, concept: 'Almuerzo', created_at: '2026-12-22T17:00:00Z', ...extra,
})

const draft = (extra: Partial<EntryDraft> = {}): EntryDraft => ({
  kind: 'expense', amount: '18.000', concept: ' Café ', date: TODAY, accountId: 'efectivo', counterId: '',
  categoryId: 'comida', goalId: null, ...extra,
})

const goal = { id: 'sable', name: 'Sable', account_id: 'ahorro' } as SavingsGoal
const plan = (d: EntryDraft, id: string | null = null) => planEntry(d, { id, now: NOW, goals: [goal] })
const request = (d: EntryDraft, id: string | null = null): ApiRequest => {
  const p = plan(d, id)
  if ('error' in p) throw new Error(p.error)
  return p.request
}
const queued = (r: ApiRequest, status: 'pending' | 'success' | 'error' = 'pending') => ({ request: r, status })
const idOf = (r: ApiRequest) => (r.body as { id: string }).id

describe('planEntry', () => {
  test('crear lleva el id y el día del acto; editar, ninguno de los dos', () => {
    // 04:30 UTC del 23: en Bogotá todavía es 22
    const late = planEntry(draft({ date: '2026-12-01' }), { id: null, now: new Date('2026-12-23T04:30:00Z'), goals: [] })
    if ('error' in late) throw new Error(late.error)
    expect(late.request).toMatchObject({
      method: 'POST', path: '/ledger/entries', label: 'Asentar «Café»',
      body: {
        logged_on: TODAY, kind: 'expense', account_id: 'efectivo', counter_account_id: null, category_id: 'comida',
        goal_id: null, amount_minor: 18000, local_date: '2026-12-01', concept: 'Café',
      },
    })
    const put = request(draft(), 'e1')
    expect(put).toMatchObject({ method: 'PUT', path: '/ledger/entries/e1' })
    // el servidor rechaza un PUT que los traiga
    expect(Object.keys(put.body as object)).not.toContain('id')
    expect(Object.keys(put.body as object)).not.toContain('logged_on')
  })

  test('lo que el servidor rechazaría se dice antes de encolar', () => {
    const error = (extra: Partial<EntryDraft>) => (plan(draft(extra)) as { error?: string }).error
    expect(error({ amount: 'abc' })).toMatch(/no se entiende/i)
    expect(error({ amount: '-500' })).toMatch(/sin signo/)
    expect(error({ amount: '0' })).toMatch(/sin signo|mayor que cero/)
    expect(error({ amount: '1.000.000.000.001' })).toMatch(/billón/)
    expect(error({ amount: '1.000.000.000.000' })).toBeUndefined()
    expect(error({ concept: '   ' })).toMatch(/concepto/)
    expect(error({ date: '2026-12-23' })).toMatch(/futura/)
    expect(error({ date: '' })).toMatch(/fecha/i)
    expect(error({ accountId: '' })).toMatch(/arca/)
    expect(error({ kind: 'transfer' })).toMatch(/destino/)
    expect(error({ kind: 'transfer', counterId: 'efectivo' })).toMatch(/destino/)
  })

  test('un traspaso no lleva partida, y solo él lleva destino y reliquia', () => {
    const t = request(draft({ kind: 'transfer', counterId: 'ahorro', goalId: 'sable' })).body
    expect(t).toMatchObject({ counter_account_id: 'ahorro', category_id: null, goal_id: 'sable' })
    const e = request(draft({ counterId: 'ahorro', goalId: 'sable' })).body
    expect(e).toMatchObject({ counter_account_id: null, category_id: 'comida', goal_id: null })
  })

  test('un aporte tiene que tocar el arca de su reliquia (fila 93)', () => {
    const p = plan(draft({ kind: 'transfer', counterId: 'banco', goalId: 'sable' }))
    expect(p).toEqual({ error: expect.stringContaining('Sable') })
    // también al sacar de ella
    expect(plan(draft({ kind: 'transfer', accountId: 'ahorro', counterId: 'banco', goalId: 'sable' }))).toHaveProperty('request')
  })
})

describe('applyLedgerQueue', () => {
  test('un asiento sin conexión sale en el libro y en el gasto diario', () => {
    const r = request(draft())
    const { entries, unsynced } = applyLedgerQueue([entry('a')], '2026-12', [queued(r)])
    expect(entries.map((e) => e.concept).sort()).toEqual(['Almuerzo', 'Café'])
    expect(dailySpend(entries)).toEqual([{ date: TODAY, expense_minor: 19000 }])
    expect(unsynced).toBe(1)
  })

  test('sin lectura del mes, lo de la cola se ve igual', () => {
    expect(applyLedgerQueue(undefined, '2026-12', [queued(request(draft()))]).entries).toHaveLength(1)
  })

  test('el orden es el del servidor: por día y, dentro del día, lo último primero', () => {
    const r = request(draft())
    const { entries } = applyLedgerQueue(
      [entry('00b'), entry('00a'), entry('00z', { local_date: '2026-12-01' })], '2026-12', [queued(r)])
    expect(entries.map((e) => e.id)).toEqual([idOf(r), '00b', '00a', '00z'])
  })

  test('editar y borrar uno que todavía está en cola', () => {
    const r = request(draft())
    const edit = request(draft({ amount: '20.000' }), idOf(r))
    const edited = applyLedgerQueue([], '2026-12', [queued(r), queued(edit)])
    expect(edited.entries).toMatchObject([{ id: idOf(r), amount_minor: 20000 }])
    expect(edited.unsynced).toBe(1)
    const gone = applyLedgerQueue([], '2026-12', [queued(r), queued(ledgerRequests.remove({ id: idOf(r), concept: 'Café' }))])
    expect(gone).toEqual({ entries: [], unsynced: 0 })
  })

  test('cambiar la fecha a otro mes lo saca de este y lo mete en aquel', () => {
    const move = queued(request(draft({ date: '2026-11-30' }), 'a'))
    expect(applyLedgerQueue([entry('a')], '2026-12', [move])).toEqual({ entries: [], unsynced: 1 })
    expect(applyLedgerQueue([], '2026-11', [move])).toMatchObject({ entries: [{ id: 'a' }], unsynced: 1 })
    expect(applyLedgerQueue([], '2026-10', [move])).toEqual({ entries: [], unsynced: 0 })
  })

  test('uno rechazado no se ve, y uno que el servidor ya trajo no se duplica', () => {
    const r = request(draft())
    expect(applyLedgerQueue([], '2026-12', [queued(r, 'error')])).toEqual({ entries: [], unsynced: 0 })
    const server = [entry(idOf(r))]
    expect(applyLedgerQueue(server, '2026-12', [queued(r, 'success')])).toEqual({ entries: server, unsynced: 0 })
  })
})

test('lo que les falta a los saldos: asientos de cualquier mes, sin los que nacen y mueren en la cola', () => {
  const a = request(draft({ date: '2026-01-05' }))
  const b = request(draft())
  const queue = [
    queued(a), queued(request(draft(), idOf(a))), queued(b),
    queued(ledgerRequests.remove({ id: idOf(b), concept: 'x' })),
    queued(ledgerRequests.remove({ id: 'viejo', concept: 'x' })),
    queued({ method: 'POST', path: '/tasks', body: { id: 't' } }),
  ]
  expect(unsyncedEntries(queue)).toBe(2)
})

test('el gasto diario no cuenta ingresos ni traspasos', () => {
  expect(dailySpend([
    entry('a', { kind: 'income' }), entry('b', { kind: 'transfer' }), entry('c', { local_date: '2026-12-01', amount_minor: 7 }),
  ])).toEqual([{ date: '2026-12-01', expense_minor: 7 }])
})

test('buscar no distingue tildes ni mayúsculas, y es por subcadena (fila 81)', () => {
  const book = [
    entry('a', { concept: 'Café con Ana' }), entry('b', { concept: 'Camisa fea' }),
    entry('c', { concept: 'CAFÉ', kind: 'income', category_id: null }), entry('d', { kind: 'transfer', category_id: null }),
  ]
  const ids = (f: Parameters<typeof filterEntries>[1], q = '') => filterEntries(book, f, q).map((e) => e.id)
  expect(ids('all', 'cafe')).toEqual(['a', 'c'])
  expect(ids('all', ' CAFÉ ')).toEqual(['a', 'c'])
  expect(ids('income', 'cafe')).toEqual(['c'])
  // un traspaso no lleva partida por diseño: no está sin clasificar
  expect(ids('unclassified')).toEqual(['c'])
})

test('a disco van el erario y el mes en curso, y nada más', () => {
  // 03:00 UTC del 1 de enero: en Bogotá sigue siendo diciembre
  const now = Date.parse('2027-01-01T03:00:00Z')
  expect(persistedQuery(['ledger'], now)).toBe(true)
  expect(persistedQuery(['ledger', 'month', '2026-12'], now)).toBe(true)
  expect(persistedQuery(['ledger', 'month', '2027-01'], now)).toBe(false)
  expect(persistedQuery(['ledger', 'month', '2026-11'], now)).toBe(false)
  expect(persistedQuery(['ledger', 'usage'], now)).toBe(false)
})

test('los meses cruzan el año', () => {
  expect(shiftMonth('2026-12', 1)).toBe('2027-01')
  expect(shiftMonth('2026-01', -1)).toBe('2025-12')
})

test('un asiento sincronizado tarde se cuenta como asiento, no como marca', () => {
  const result = (path: string, xp_earned: number) => ({
    request: { method: 'POST' as const, path }, ageMs: 60_000,
    data: { xp_earned, leveled_up: false, achievements_unlocked: [] },
  })
  const s = summarizeResults([result('/ledger/entries', 5), result('/ledger/entries', 0), result('/ledger/reviews/2026-11', 30)])
  expect(syncedSummary(s)).toBe('1 asiento · 1 reseña · +35 XP')
})

test('el mes se cierra desde su último día y con algún asiento', () => {
  expect(canClose('2026-12', 1, '2026-12-30')).toBe(false)
  expect(canClose('2026-12', 1, '2026-12-31')).toBe(true)
  expect(canClose('2026-11', 1, TODAY)).toBe(true)
  expect(canClose('2026-11', 0, TODAY)).toBe(false)
  expect(canClose('2028-02', 1, '2028-02-28')).toBe(false)
})

describe('applyCloseQueue', () => {
  const text = { what_worked: 'El cerco', what_leaked: null, next_change: null, rating: 4 }
  const close = ledgerRequests.close('2026-11', 'r1', text)

  test('un cierre en cola ya cuenta como cerrado, y solo en su mes', () => {
    expect(close).toMatchObject({ method: 'PUT', path: '/ledger/reviews/2026-11', body: { id: 'r1', ...text } })
    expect(applyCloseQueue(null, '2026-11', [queued(close)])).toMatchObject({ id: 'r1', ...text })
    expect(applyCloseQueue(null, '2026-10', [queued(close)])).toBeNull()
  })

  test('uno rechazado no cierra nada', () => {
    expect(applyCloseQueue(null, '2026-11', [queued(close, 'error')])).toBeNull()
  })

  test('el cierre no se confunde con un asiento', () => {
    expect(unsyncedEntries([queued(close)])).toBe(0)
  })
})

test('un cerco en blanco es cero; uno negativo o pasado del tope no vale', () => {
  expect(parseBudget('')).toBe(0)
  expect(parseBudget('250.000')).toBe(250_000)
  expect(parseBudget('-5')).toBeNull()
  expect(parseBudget('abc')).toBeNull()
  expect(parseBudget('1.000.000.000.001')).toBeNull()
})

test('la serie apila cada partida por su id y trae el gasto sin partida (fila 89)', () => {
  const cats = [
    { id: 'a', name: 'Hogar', color: '#111111' }, { id: 'b', name: 'Ocio', color: '#222222' }, { id: 'c', name: 'Nada', color: '#333333' },
  ]
  const { months, series } = trendRows([
    { month: '2026-12', category_id: 'b', total_minor: 5 },
    { month: '2026-11', category_id: null, total_minor: 7 },
    { month: '2026-11', category_id: 'a', total_minor: 3 },
  ], cats)
  expect(months).toEqual(['2026-11', '2026-12'])
  expect(series).toEqual([
    { name: 'Hogar', color: '#111111', totals: [3, 0] },
    { name: 'Ocio', color: '#222222', totals: [0, 5] },
    { name: 'Sin partida', color: 'var(--gr-cat-otro)', totals: [7, 0] },
  ])
})

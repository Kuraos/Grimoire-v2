import { expect, test, vi } from 'vitest'
import type { UserEvent } from '../types'
import { eventToast, unseenEvents } from './user'

vi.mock('@aparajita/capacitor-secure-storage', () => ({ SecureStorage: {} }))

const event = (over: Partial<UserEvent>): UserEvent => ({
  day: '2026-10-28', kind: 'life_lost', habits: ['Leer'], xp_penalty: 0, provisional: true, ...over,
})

test('un provisional que se asienta no se repite', () => {
  const first = unseenEvents([event({})], [])
  expect(first.fresh).toHaveLength(1)
  const second = unseenEvents([event({ provisional: false })], first.remember)
  expect(second.fresh).toEqual([])
})

test('el mismo día con otro desenlace sí se muestra', () => {
  // deshacer la marca que había dado el día perfecto
  const { remember } = unseenEvents([event({ kind: 'life_regained' })], [])
  expect(unseenEvents([event({ kind: 'life_lost' })], remember).fresh).toHaveLength(1)
})

test('lo recordado no crece sin límite', () => {
  const old = Array.from({ length: 80 }, (_, i) => `k${i}`)
  const { remember } = unseenEvents([event({})], old)
  expect(remember).toHaveLength(60)
  expect(remember).toContain('2026-10-28:life_lost')
})

test('los toasts dicen si son provisionales y no pintan de oro lo perdido', () => {
  const t = eventToast(event({ habits: ['Leer', 'Correr', 'Alemán'] }))
  expect(t.body).toBe('Provisional · −1 vida · Leer y 2 más')
  expect(t.variant).toBe('error')
  const fixed = eventToast(event({ kind: 'xp_penalty', xp_penalty: 15, provisional: false }))
  expect(fixed.body).toBe('−15 XP · Leer')
  const regained = eventToast(event({ kind: 'life_regained', habits: [] }))
  expect(regained.body).toContain('Provisional')
  expect(regained.variant).toBeUndefined()
})

import { applyUserQueue, userRequests } from './user'
import type { ApiRequest } from './client'

const rename = (name: string, status: 'pending' | 'success' | 'error' | 'idle' = 'pending') =>
  ({ request: userRequests.rename(name) as ApiRequest, status })

test('la renombrada en cola se ve antes de subir; la última manda y la rechazada no', () => {
  const user = { name: 'Grimoirista', xp: 10 }
  expect(applyUserQueue(user, [])).toBe(user)
  expect(applyUserQueue(user, [rename('Escriba'), rename('Errante', 'success')])).toEqual({ name: 'Errante', xp: 10 })
  expect(applyUserQueue(user, [rename('Escriba', 'error')])).toBe(user)
  expect(applyUserQueue(null, [rename('Escriba')])).toBeNull()
  expect(userRequests.rename('Escriba')).toMatchObject({ method: 'PATCH', path: '/user', body: { name: 'Escriba' } })
})

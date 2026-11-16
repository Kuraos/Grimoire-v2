import { useQuery } from '@tanstack/react-query'
import type { Stats, StatsPeriod } from '../types'
import { get } from './client'

/** Cifras del periodo (fase-5-estadisticas.md). Solo lectura. */
export const useStats = (period: StatsPeriod) =>
  useQuery({ queryKey: ['stats', period], queryFn: () => get<Stats>(`/stats?period=${period}`) })

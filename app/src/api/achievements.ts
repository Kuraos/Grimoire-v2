import { useQuery } from '@tanstack/react-query'
import type { Achievement } from '../types'
import { get } from './client'

/** El catálogo con el progreso de cada uno (fase-5-logros.md). Solo lectura. */
export const useAchievements = () =>
  useQuery({ queryKey: ['achievements'], queryFn: () => get<Achievement[]>('/achievements') })

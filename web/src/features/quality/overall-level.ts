import type { Quality } from '@/api/generated/Quality'
import type { QualityLevel } from '@/api/generated/QualityLevel'

/** One word for the whole connection, for the status bar and Home. */
export interface OverallLevel {
  word: 'Good' | 'Poor' | 'Bad' | 'Not enough data' | 'Off'
  /** Whether it needs a look. Poor and bad are amber, never red. */
  tone: 'good' | 'warn' | 'neutral'
}

const RANK: Record<QualityLevel, number> = { good: 0, poor: 1, bad: 2 }

/** The worse of the way to the router and the way to the internet. */
export function overallLevel(quality: Quality | undefined): OverallLevel {
  if (quality === undefined) return { word: 'Not enough data', tone: 'neutral' }
  if (!quality.enabled) return { word: 'Off', tone: 'neutral' }
  const levels = [quality.home?.level, quality.internet?.level].filter(
    (level): level is QualityLevel => level !== null && level !== undefined,
  )
  if (levels.length === 0) return { word: 'Not enough data', tone: 'neutral' }
  const worst = levels.reduce((a, b) => (RANK[b] > RANK[a] ? b : a))
  if (worst === 'good') return { word: 'Good', tone: 'good' }
  return { word: worst === 'poor' ? 'Poor' : 'Bad', tone: 'warn' }
}

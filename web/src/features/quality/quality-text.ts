import type { LinkQuality } from '@/api/generated/LinkQuality'
import type { QualityLevel } from '@/api/generated/QualityLevel'

/** The word for a level, and the reason it is not just a colour. */
export const LEVEL_WORDS: Record<QualityLevel, string> = {
  good: 'Good',
  poor: 'Poor',
  bad: 'Bad',
}

/** The word for how a link is doing now. */
export function linkWord(link: LinkQuality): string {
  if (link.silent) return 'Does not answer pings'
  return link.level === null ? 'Checking…' : LEVEL_WORDS[link.level]
}

/** How long an answer takes, like "3 ms" or "0.4 ms". */
export function formatMilliseconds(ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) return 'unknown'
  if (ms >= 100) return `${Math.round(ms)} ms`
  if (ms >= 1) return `${ms.toFixed(0)} ms`
  return `${ms.toFixed(1)} ms`
}

/** How much was lost, like "0 %", "1.5 %" or "12 %". */
export function formatLoss(percent: number): string {
  if (percent <= 0) return '0 %'
  if (percent < 10) return `${percent.toFixed(1).replace(/\.0$/, '')} %`
  return `${Math.round(percent)} %`
}

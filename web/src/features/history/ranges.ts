import type { HistoryRange } from '@/api/generated/HistoryRange'

interface RangeInfo {
  value: HistoryRange
  /** Short name for the choice buttons. */
  label: string
  /** How many days of history the range needs. An hour and a day both need one. */
  days: number
  /** Finishes "Downloaded 3 GB …". */
  phrase: string
}

/** The ranges, shortest first. */
export const RANGES: readonly RangeInfo[] = [
  { value: 'hour', label: 'Hour', days: 1, phrase: 'in the last hour' },
  { value: 'day', label: 'Day', days: 1, phrase: 'in the last 24 hours' },
  { value: 'week', label: 'Week', days: 7, phrase: 'in the last 7 days' },
  { value: 'month', label: 'Month', days: 30, phrase: 'in the last 30 days' },
  { value: 'year', label: 'Year', days: 365, phrase: 'in the last year' },
]

/** How long history can be kept. The same four numbers the backend accepts. */
export const RETENTION_CHOICES = [
  { days: 7, label: '1 week' },
  { days: 30, label: '1 month' },
  { days: 90, label: '3 months' },
  { days: 365, label: '1 year' },
] as const

/** "1 month" for 30. Other numbers are written as days. */
export function retentionLabel(days: number): string {
  return RETENTION_CHOICES.find((choice) => choice.days === days)?.label ?? `${days} days`
}

export const DEFAULT_RANGE: HistoryRange = 'day'

/** Reads a range from the address bar. Anything that is not a range becomes the default. */
export function parseRange(value: unknown): HistoryRange {
  return RANGES.find((range) => range.value === value)?.value ?? DEFAULT_RANGE
}

/** The ranges that fit in the days of history that are kept. */
export function availableRanges(historyDays: number): readonly RangeInfo[] {
  return RANGES.filter((range) => range.days <= historyDays)
}

/** `range` if it fits in the days kept, else the longest range that does. */
export function fitRange(range: HistoryRange, historyDays: number): HistoryRange {
  const available = availableRanges(historyDays)
  if (available.some((info) => info.value === range)) return range
  return available.at(-1)?.value ?? DEFAULT_RANGE
}

export function rangePhrase(range: HistoryRange): string {
  return RANGES.find((info) => info.value === range)?.phrase ?? ''
}

/** The heading of the usage card: "The last 7 days". */
export function rangeTitle(range: HistoryRange): string {
  const phrase = rangePhrase(range)
  return phrase === '' ? 'The past' : `The ${phrase.replace(/^in the /, '')}`
}

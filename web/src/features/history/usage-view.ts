import type { Bucket } from '@/components/kit/charts'
import type { HistoryRange } from '@/api/generated/HistoryRange'
import type { HistoryResolution } from '@/api/generated/HistoryResolution'
import type { UsageBucket } from '@/api/generated/UsageBucket'
import { formatBucket, formatBytes } from '@/lib/format'

/** Whose traffic the usage card shows. */
export type UsageScope = 'pc' | 'home'

/** What the usage card draws and says for one scope. */
export interface UsageView {
  buckets: Bucket[]
  receivedBytes: number
  sentBytes: number
  /** Seconds in which the scope could be measured. */
  measuredSeconds: number
  /** Seconds the whole range spans. */
  totalSeconds: number
}

const SECONDS_PER_BUCKET: Record<HistoryResolution, number> = {
  minute: 60,
  hour: 3600,
  day: 86_400,
}

function pick(bucket: UsageBucket, scope: UsageScope) {
  return scope === 'pc'
    ? {
        received: bucket.thisPcReceivedBytes,
        sent: bucket.thisPcSentBytes,
        seconds: bucket.thisPcMeasuredSeconds,
      }
    : {
        received: bucket.homeReceivedBytes,
        sent: bucket.homeSentBytes,
        seconds: bucket.homeMeasuredSeconds,
      }
}

/**
 * Turns the buckets of a range into bars. A bucket that was not measured is striped: it is not
 * the same as one that used nothing. Bars show what was downloaded, the number people ask about.
 */
export function usageView(
  items: readonly UsageBucket[],
  resolution: HistoryResolution,
  scope: UsageScope,
): UsageView {
  const used = items.map((bucket) => pick(bucket, scope))
  const peak = Math.max(1, ...used.map((one) => (one.seconds > 0 ? one.received : 0)))
  const buckets = items.map((bucket, index): Bucket => {
    const one = used[index]
    const when = formatBucket(bucket.start, resolution)
    if (one === undefined || one.seconds <= 0) {
      return { ratio: 0, state: 'notMeasured', label: `${when}: not measured` }
    }
    return {
      ratio: one.received / peak,
      state: 'ok',
      label: `${when}: downloaded ${formatBytes(one.received)}, uploaded ${formatBytes(one.sent)}`,
    }
  })
  return {
    buckets,
    receivedBytes: used.reduce((sum, one) => sum + (one.seconds > 0 ? one.received : 0), 0),
    sentBytes: used.reduce((sum, one) => sum + (one.seconds > 0 ? one.sent : 0), 0),
    measuredSeconds: used.reduce((sum, one) => sum + one.seconds, 0),
    totalSeconds: items.length * SECONDS_PER_BUCKET[resolution],
  }
}

/** How many words go under the bars, and how they are written. */
const AXIS: Record<
  HistoryRange,
  { count: number; style: 'time' | 'weekday' | 'date'; last: string }
> = {
  hour: { count: 4, style: 'time', last: 'Now' },
  day: { count: 5, style: 'time', last: 'Now' },
  week: { count: 7, style: 'weekday', last: 'Today' },
  month: { count: 6, style: 'date', last: 'Today' },
  year: { count: 6, style: 'date', last: 'Today' },
}

/**
 * Words under the bars, spread from left to right: times for an hour or a day, weekdays for a
 * week, dates after that. The last one says "Now" or "Today". `timeZone` is for tests.
 */
export function axisLabels(
  starts: readonly string[],
  range: HistoryRange,
  timeZone?: string,
): string[] {
  const { count, style, last } = AXIS[range]
  if (starts.length < 2) return []
  const labels: string[] = []
  for (let step = 0; step < count - 1; step += 1) {
    const at = starts[Math.round((step * (starts.length - 1)) / (count - 1))]
    if (at === undefined) continue
    if (style === 'time') labels.push(formatBucket(at, 'minute', timeZone))
    else if (style === 'weekday') {
      labels.push(new Date(at).toLocaleDateString('en-GB', { weekday: 'short', timeZone }))
    } else labels.push(formatBucket(at, 'day', timeZone))
  }
  labels.push(last)
  return labels
}

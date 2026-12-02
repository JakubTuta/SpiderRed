const MINUTE = 60
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR

/**
 * Plain-language age of a time: "just now", "2 minutes ago", "3 hours ago", "5 days ago".
 * `now` is a parameter so the result is predictable in tests.
 */
export function timeAgo(isoTime: string, now: Date = new Date()): string {
  const seconds = Math.round((now.getTime() - new Date(isoTime).getTime()) / 1000)
  if (Number.isNaN(seconds)) return 'at an unknown time'
  if (seconds < 45) return 'just now'
  if (seconds < HOUR) return plural(Math.max(1, Math.round(seconds / MINUTE)), 'minute') + ' ago'
  if (seconds < DAY) return plural(Math.round(seconds / HOUR), 'hour') + ' ago'
  return plural(Math.round(seconds / DAY), 'day') + ' ago'
}

const RATE_UNITS = ['B/s', 'KB/s', 'MB/s', 'GB/s']

/**
 * Plain-language speed: "850 B/s", "45.2 KB/s", "2.3 MB/s", "120 KB/s". Uses 1000 per step, as
 * internet providers do.
 */
export function formatRate(bytesPerSecond: number): string {
  if (!Number.isFinite(bytesPerSecond) || bytesPerSecond < 0) return 'unknown'
  let value = bytesPerSecond
  let unit = 0
  while (value >= 1000 && unit < RATE_UNITS.length - 1) {
    value /= 1000
    unit++
  }
  const label = RATE_UNITS[unit] ?? 'B/s'
  if (unit === 0) return `${Math.round(value)} ${label}`
  return `${value >= 100 ? Math.round(value) : value.toFixed(1)} ${label}`
}

/** `plural(1, 'device')` gives "1 device", `plural(3, 'device')` gives "3 devices". */
export function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? '' : 's'}`
}

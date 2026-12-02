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

const BYTE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB']

/** Plain-language size: "0 B", "850 B", "45.2 KB", "1.3 MB", "3.2 GB". Uses 1000 per step. */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return 'unknown'
  let value = bytes
  let unit = 0
  while (value >= 1000 && unit < BYTE_UNITS.length - 1) {
    value /= 1000
    unit++
  }
  const label = BYTE_UNITS[unit] ?? 'B'
  if (unit === 0) return `${Math.round(value)} ${label}`
  return `${value >= 100 ? Math.round(value) : value.toFixed(1)} ${label}`
}

/**
 * Plain-language length of time: "under a minute", "45 minutes", "6 hours 20 minutes",
 * "2 days 3 hours". Seconds are never shown, because nothing here is that exact.
 */
export function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return 'unknown'
  if (seconds === 0) return 'no time'
  if (seconds < MINUTE) return 'under a minute'
  const minutes = Math.floor(seconds / MINUTE) % 60
  const hours = Math.floor(seconds / HOUR) % 24
  const days = Math.floor(seconds / DAY)
  if (days > 0) return joinParts(plural(days, 'day'), hours > 0 ? plural(hours, 'hour') : null)
  if (hours > 0)
    return joinParts(plural(hours, 'hour'), minutes > 0 ? plural(minutes, 'minute') : null)
  return plural(minutes, 'minute')
}

function joinParts(first: string, second: string | null): string {
  return second === null ? first : `${first} ${second}`
}

/**
 * Short label for the start of a history bucket: "14:05" for a minute, "Wed 14:00" for an hour,
 * "2 Dec" for a day. `timeZone` is for tests. The app uses the time zone of this PC.
 */
export function formatBucket(
  start: string,
  resolution: 'minute' | 'hour' | 'day',
  timeZone?: string,
): string {
  const date = new Date(start)
  if (Number.isNaN(date.getTime())) return 'unknown time'
  const time = date.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit', timeZone })
  if (resolution === 'minute') return time
  if (resolution === 'hour') {
    return `${date.toLocaleDateString('en-GB', { weekday: 'short', timeZone })} ${time}`
  }
  return date.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', timeZone })
}

/** `plural(1, 'device')` gives "1 device", `plural(3, 'device')` gives "3 devices". */
export function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? '' : 's'}`
}

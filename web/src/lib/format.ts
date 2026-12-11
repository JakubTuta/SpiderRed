import type { RateUnit } from '@/lib/screen-flags'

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

const BYTE_RATE_UNITS = ['B/s', 'KB/s', 'MB/s', 'GB/s']
const BIT_RATE_UNITS = ['bit/s', 'Kbit/s', 'Mbit/s', 'Gbit/s']

/**
 * Plain-language speed: "850 B/s", "45.2 KB/s", "2.3 MB/s" in bytes, or "6.8 Kbit/s",
 * "18.4 Mbit/s" in bits (the way internet providers sell speed). Uses 1000 per step.
 */
export function formatRate(bytesPerSecond: number, unit: RateUnit = 'bytes'): string {
  if (!Number.isFinite(bytesPerSecond) || bytesPerSecond < 0) return 'unknown'
  const units = unit === 'bits' ? BIT_RATE_UNITS : BYTE_RATE_UNITS
  let value = unit === 'bits' ? bytesPerSecond * 8 : bytesPerSecond
  let step = 0
  while (value >= 1000 && step < units.length - 1) {
    value /= 1000
    step++
  }
  const label = units[step] ?? 'B/s'
  if (step === 0) return `${Math.round(value)} ${label}`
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

/** The time of day with seconds: "14:05:09". `timeZone` is for tests. */
export function formatClock(isoTime: string, timeZone?: string): string {
  const date = new Date(isoTime)
  if (Number.isNaN(date.getTime())) return 'unknown time'
  return date.toLocaleTimeString('en-GB', {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    timeZone,
  })
}

/** The day and time of day: "3 Dec, 14:05". `timeZone` is for tests. */
export function formatDateTime(isoTime: string, timeZone?: string): string {
  const date = new Date(isoTime)
  if (Number.isNaN(date.getTime())) return 'unknown time'
  const day = date.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', timeZone })
  const time = date.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit', timeZone })
  return `${day}, ${time}`
}

/**
 * The days of a week as a range: "25 Nov – 1 Dec". `from` is the start of the first day and `to`
 * the start of the day after the last one, as the server sends them. `timeZone` is for tests.
 */
export function formatDayRange(from: string, to: string, timeZone?: string): string {
  const first = new Date(from)
  const last = new Date(new Date(to).getTime() - 1)
  if (Number.isNaN(first.getTime()) || Number.isNaN(last.getTime())) return 'unknown days'
  const day = (date: Date) =>
    date.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', timeZone })
  return `${day(first)} – ${day(last)}`
}

/** A change in percent as a sentence about the week before: "That is about 40% more …". */
export function formatChange(percent: number): string {
  if (percent === 0) return 'That is about the same as the week before.'
  const word = percent > 0 ? 'more' : 'less'
  return `That is about ${Math.abs(percent)}% ${word} than the week before.`
}

/** `plural(1, 'device')` gives "1 device", `plural(3, 'device')` gives "3 devices". */
export function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? '' : 's'}`
}

/** "Friday, 13:10": the day of the week and the time, for the line above a page title. */
export function formatWeekdayTime(now: Date, timeZone?: string): string {
  const day = new Intl.DateTimeFormat(undefined, { weekday: 'long', timeZone }).format(now)
  const time = new Intl.DateTimeFormat(undefined, {
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
    timeZone,
  }).format(now)
  return `${day}, ${time}`
}

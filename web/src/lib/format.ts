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

/** `plural(1, 'device')` gives "1 device", `plural(3, 'device')` gives "3 devices". */
export function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? '' : 's'}`
}

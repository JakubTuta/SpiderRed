import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { Rule } from '@/api/generated/Rule'
import type { RuleTiming } from '@/api/generated/RuleTiming'
import { plural } from '@/lib/format'

const DAY_NAMES = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'] as const

/** The days as the server counts them: Monday is bit 1, Sunday is bit 64. */
export const DAY_BITS = [1, 2, 4, 8, 16, 32, 64] as const

const WEEKDAYS = 1 + 2 + 4 + 8 + 16
const WEEKEND = 32 + 64
const EVERY_DAY = WEEKDAYS + WEEKEND

/** The names of the days a schedule runs: "Every day", "Weekdays", "Mon, Wed". */
export function daysText(days: number): string {
  if (days === EVERY_DAY) return 'Every day'
  if (days === WEEKDAYS) return 'Weekdays'
  if (days === WEEKEND) return 'Weekends'
  return DAY_BITS.flatMap((bit, index) => (days & bit ? [DAY_NAMES[index] ?? ''] : [])).join(', ')
}

/** Minutes after midnight as the clock shows them: 540 is "09:00". The end of the day is "24:00". */
export function minutesToClock(minutes: number): string {
  const hours = Math.floor(minutes / 60)
  const rest = minutes % 60
  return `${String(hours).padStart(2, '0')}:${String(rest).padStart(2, '0')}`
}

/**
 * The minutes after midnight of a "HH:MM" text, or `null` for anything else. "00:00" is read as
 * the start of the day, see {@link endOfDayMinute} for an end time.
 */
export function clockToMinutes(clock: string): number | null {
  const match = /^(\d{1,2}):(\d{2})$/.exec(clock)
  if (!match) return null
  const hours = Number(match[1])
  const minutes = Number(match[2])
  if (hours > 23 || minutes > 59) return null
  return hours * 60 + minutes
}

/** An end time of "00:00" means the end of the day, which the server counts as minute 1440. */
export function endOfDayMinute(minutes: number): number {
  return minutes === 0 ? 1440 : minutes
}

interface Clock {
  locale?: string
  timeZone?: string
}

/** A moment as people write it: "5 Dec, 14:30". */
export function momentText(iso: string, { locale, timeZone }: Clock = {}): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return 'an unknown time'
  return new Intl.DateTimeFormat(locale, {
    day: 'numeric',
    month: 'short',
    hour: '2-digit',
    minute: '2-digit',
    timeZone,
  }).format(date)
}

/** When a rule applies, in words. */
export function timingText(timing: RuleTiming, clock: Clock = {}): string {
  switch (timing.kind) {
    case 'always':
      return 'Until you remove it'
    case 'until':
      return `Until ${momentText(timing.until, clock)}`
    case 'weekly':
      return `${daysText(timing.days)}, ${minutesToClock(timing.startMinute)} to ${minutesToClock(timing.endMinute)}`
  }
}

/** What a rule is doing right now, in words. */
export function ruleStateText(
  rule: Rule,
  status: Pick<BlockingStatus, 'state'> | undefined,
): string {
  if (!rule.enabled) return 'Switched off'
  if (status?.state === 'paused') return 'Paused'
  if (!rule.inEffect) return 'Waiting for its time'
  if (rule.action === 'allow') return 'Letting it through'
  if (rule.mode === 'watchOnly') return 'Only watching'
  return 'Blocking now'
}

/** The websites of a rule, and for whom: "ads.example.com, for every device at home". */
export function websitesText(rule: Rule, deviceName: string | null): string {
  if (rule.subject.kind !== 'websites') return ''
  const who = rule.subject.deviceId === null ? 'every device at home' : (deviceName ?? 'one device')
  return `${rule.subject.names.join(', ')}, for ${who}`
}

/** What a rule about websites or about a device did so far. Empty when there is nothing to say. */
export function hitsText(rule: Rule): string {
  if (rule.subject.kind === 'program' || rule.action === 'allow') return ''
  if (rule.mode === 'watchOnly') {
    return rule.wouldBlockLookups === 0
      ? 'Nothing it would block has been asked for yet.'
      : `It would have blocked ${plural(rule.wouldBlockLookups, 'lookup')} so far.`
  }
  return rule.blockedLookups === 0
    ? 'It has not blocked anything yet.'
    : `It has blocked ${plural(rule.blockedLookups, 'lookup')} so far.`
}

/**
 * The name a rule shows: the program, the internet of a device (`deviceName` is the name the
 * devices list shows for it), or the first website and how many more.
 */
export function ruleTitle(rule: Rule, deviceName: string | null = null): string {
  if (rule.subject.kind === 'program') return rule.subject.program
  if (rule.subject.kind === 'device') return `${deviceName ?? 'A device'}'s internet`
  const [first = 'websites', ...rest] = rule.subject.names
  return rest.length === 0 ? first : `${first} and ${rest.length} more`
}

/** How long a pause lasts, in words. */
export function pauseText(status: BlockingStatus, clock: Clock = {}): string {
  const why =
    status.pauseReason === 'crashes'
      ? 'SpiderRed stopped without warning twice in a short time, so blocking started paused. '
      : ''
  const until =
    status.pausedUntil === null
      ? 'Blocking is paused until you switch it on.'
      : `Blocking is paused until ${momentText(status.pausedUntil, clock)}.`
  return why + until
}

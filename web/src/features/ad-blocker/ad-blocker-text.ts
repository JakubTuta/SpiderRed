import type { BlockList } from '@/api/generated/BlockList'
import type { DnsSensorStatus } from '@/api/generated/DnsSensorStatus'
import type { NameCheck } from '@/api/generated/NameCheck'
import { problemSentence } from '@/features/lookups/sensor-text'
import { plural } from '@/lib/format'

/** The list the ad blocker switch turns on: the broadest one of the catalog (ADR-045). */
export const AD_LIST_ID = 'stevenblack'

/** What the ad blocker is doing, from the switches under it. */
export interface AdBlockerView {
  /** The list blocks for real and the home name server is switched on. */
  on: boolean
  /** One sentence for people. */
  sentence: string
}

/** Reads the state of the two switches the ad blocker flips: the home name server and the list. */
export function adBlockerView(
  sensor: DnsSensorStatus | undefined,
  nameServerOn: boolean,
  list: BlockList | undefined,
): AdBlockerView {
  if (list === undefined) {
    return { on: false, sentence: 'The list of ads and trackers is not available.' }
  }
  if (list.enabled && list.watchOnly) {
    return {
      on: false,
      sentence:
        'The list is only watching. It counts what it would block and blocks nothing. Switch the blocker on to block.',
    }
  }
  if (!list.enabled) {
    return { on: false, sentence: 'Off. Ads and trackers are not blocked.' }
  }
  if (!nameServerOn) {
    return {
      on: false,
      sentence: 'The list is on, but the home name server is off, so nothing is blocked yet.',
    }
  }
  const on = { on: true }
  switch (sensor?.state) {
    case undefined:
    case 'off':
    case 'starting':
      return { ...on, sentence: 'On. The home name server is starting…' }
    case 'needsService':
      return {
        ...on,
        sentence:
          'On, but it waits for the SpiderRed background helper. Blocking only works while the helper runs.',
      }
    case 'stopped':
      return {
        ...on,
        sentence: `On, but the home name server is not working. ${problemSentence(sensor.problem)} Nothing is blocked until it works.`,
      }
    case 'running':
      return {
        ...on,
        sentence:
          list.state === 'waitingForDownload'
            ? 'On. Waiting for the list of ads and trackers to download. This can take a few minutes.'
            : `On. Blocking ${plural(list.nameCount, 'name')} of ads and trackers for devices that ask this PC.`,
      }
  }
}

/** "8 %" for what share of all lookups were blocked, "less than 1 %" for a small share. */
export function shareText(blocked: number, total: number): string {
  if (total === 0 || blocked === 0) return '0 %'
  const percent = (blocked / total) * 100
  return percent < 1 ? 'less than 1 %' : `${Math.round(percent)} %`
}

/** What the check says about a name, in plain words. `source` says who decides. */
export function checkSentence(check: NameCheck, source: string | null): string {
  const by = source === null ? '' : ` by ${source}`
  switch (check.outcome) {
    case 'blocked':
      return `${check.name} is blocked${by}.`
    case 'watched':
      return `${check.name} would be blocked${by}, but that only watches. Nothing is stopped.`
    case 'allowed':
      return `${check.name} is always allowed${by}, so nothing blocks it.`
    case 'spared':
      return `${source ?? 'A rule or a list'} names ${check.name}, but SpiderRed never blocks it, because Windows or SpiderRed needs it to work.`
    case 'open':
      return `Nothing blocks ${check.name}.`
  }
}

/** One day of blocked lookups, for the small chart. */
export interface BlockedDay {
  /** When the first bucket of the day starts. */
  start: string
  blocked: number
}

/**
 * The last `count` days of blocked lookups, oldest first. Buckets are an hour or a day long, so
 * they are added up by day on this PC's clock (`timeZone` is for tests).
 */
export function lastDays(
  buckets: readonly { start: string; blocked: number }[],
  count: number,
  timeZone?: string,
): BlockedDay[] {
  const days = new Map<string, BlockedDay>()
  for (const bucket of buckets) {
    const date = new Date(bucket.start)
    if (Number.isNaN(date.getTime())) continue
    const key = date.toLocaleDateString('en-CA', { timeZone })
    const day = days.get(key)
    if (day === undefined) days.set(key, { start: bucket.start, blocked: bucket.blocked })
    else day.blocked += bucket.blocked
  }
  return [...days.values()].slice(-count)
}

import type { FeedEntry } from '@/api/generated/FeedEntry'
import type { FeedKind } from '@/api/generated/FeedKind'

/** What the Live page shows: every line, or one kind of line. */
export type FeedFilter = 'all' | FeedKind

export const FILTERS: readonly { value: FeedFilter; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: 'connection', label: 'Connections' },
  { value: 'lookup', label: 'Lookups' },
  { value: 'blocked', label: 'Blocked' },
  { value: 'data', label: 'Data' },
  { value: 'device', label: 'Devices' },
]

/** One word per kind of line, so colour is never the only signal. */
export const KIND_WORDS: Record<FeedKind, string> = {
  connection: 'Connection',
  lookup: 'Lookup',
  blocked: 'Blocked',
  data: 'Data',
  device: 'Device',
}

export function isFeedFilter(value: string): value is FeedFilter {
  return FILTERS.some((filter) => filter.value === value)
}

/**
 * The lines to show, newest first. `search` matches the sentence, the program, the website and
 * the address, in any case.
 */
export function filterFeed(
  items: readonly FeedEntry[],
  { show, search }: { show: FeedFilter; search: string },
): FeedEntry[] {
  const needle = search.trim().toLowerCase()
  const matches = (entry: FeedEntry) =>
    (show === 'all' || entry.kind === show) &&
    (needle === '' ||
      [entry.text, entry.program, entry.website, entry.address].some((field) =>
        field?.toLowerCase().includes(needle),
      ))
  return items.filter(matches).reverse()
}

/** How many lines came after the newest one a paused page still shows. */
export function linesSince(pausedAt: number, latestId: number): number {
  // The backend starts counting from 1 again when it restarts, so the number can fall.
  return Math.max(0, latestId - pausedAt)
}

/**
 * The small grey line under a sentence: where it went or who asked. `null` when there is nothing
 * more to say, as for a device that joined.
 */
export function detailLine(entry: FeedEntry): string | null {
  if (entry.address === null) return null
  // A lookup or a block came from a device at home. For the rest it is the other side.
  if (entry.kind === 'lookup' || entry.kind === 'blocked') return `Asked from ${entry.address}`
  const place = entry.port === null ? entry.address : `${entry.address} : ${String(entry.port)}`
  return entry.service === null ? place : `${place} · ${entry.service}`
}

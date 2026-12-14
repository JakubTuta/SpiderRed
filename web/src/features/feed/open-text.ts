import type { OpenConnection } from '@/api/generated/OpenConnection'
import { formatBytes, formatClock, formatDuration } from '@/lib/format'

/** More unnamed rows than this, with none named, make a program "hide" its website names. */
const UNNAMED_BEFORE_WE_SAY = 3

/** The main words for the other side: its name, or its address when no name is known. */
export function placeName(row: OpenConnection): string {
  return row.remoteKind === 'internet' ? row.address : row.remoteName
}

/** The grey line under it: the address and port, and what the port is for. */
export function placeDetail(row: OpenConnection): string {
  const service = row.service === null ? '' : ` · ${row.service}`
  if (row.remoteKind === 'internet') return `Port ${String(row.port)}${service} · name unknown`
  return `${row.address} : ${String(row.port)}${service}`
}

/** When SpiderRed saw the row open. A row that was open at the first look says "Before". */
export function openedText(row: OpenConnection): string {
  const clock = formatClock(row.openedAt)
  return row.openedBeforeStart ? `Before ${clock}` : clock
}

/** How long the row has been open. A row that was open at the first look is "at least". */
export function openForText(row: OpenConnection, now: Date): string {
  const seconds = Math.max(0, (now.getTime() - new Date(row.openedAt).getTime()) / 1000)
  if (!row.openedBeforeStart) return formatDuration(Math.max(seconds, 1))
  return seconds < 60 ? 'Unknown' : `At least ${formatDuration(seconds)}`
}

/** What moved, in words for a screen reader. `null` when data per program is not measured. */
export function dataWords(row: OpenConnection): string | null {
  if (row.receivedBytes === null || row.sentBytes === null) return null
  return `${formatBytes(row.receivedBytes)} down, ${formatBytes(row.sentBytes)} up`
}

/** The rows that match `search` in the program, the place, the address or the port's words. */
export function filterOpen(rows: readonly OpenConnection[], search: string): OpenConnection[] {
  const needle = search.trim().toLowerCase()
  if (needle === '') return [...rows]
  return rows.filter((row) =>
    [row.program, row.remoteName, row.address, row.service].some((field) =>
      field?.toLowerCase().includes(needle),
    ),
  )
}

/**
 * The programs whose connections have no website name, though they opened after SpiderRed
 * started to watch. A name that Windows gave out would have been seen before such a connection
 * opened, so these programs look names up in their own way, as browsers like Chrome, Edge and
 * Vivaldi do. Programs with a name for any new connection are left out.
 */
export function programsWithoutNames(rows: readonly OpenConnection[]): string[] {
  const counts = new Map<string, { named: number; unnamed: number }>()
  for (const row of rows) {
    if (row.openedBeforeStart) continue
    if (row.remoteKind !== 'internet' && row.remoteKind !== 'website') continue
    const count = counts.get(row.program) ?? { named: 0, unnamed: 0 }
    if (row.remoteKind === 'website') count.named += 1
    else count.unnamed += 1
    counts.set(row.program, count)
  }
  return [...counts]
    .filter(([, count]) => count.named === 0 && count.unnamed >= UNNAMED_BEFORE_WE_SAY)
    .map(([program]) => program)
    .sort((a, b) => a.localeCompare(b))
}

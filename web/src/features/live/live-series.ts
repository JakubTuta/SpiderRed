import type { LivePoint } from '@/api/generated/LivePoint'

/** Whose speed the chart shows. */
export type SpeedView = 'home' | 'pc'

/** One point of the chart. A point that was not measured stays empty, it is not zero. */
export interface SpeedRow {
  at: string
  received: number | null
  sent: number | null
}

/** The points as chart rows for one view. */
export function rowsFor(view: SpeedView, points: LivePoint[]): SpeedRow[] {
  return points.map((point) => {
    const speed = view === 'home' ? point.wholeHome : point.thisPc
    return {
      at: point.at,
      received: speed?.downloadBytesPerSec ?? null,
      sent: speed?.uploadBytesPerSec ?? null,
    }
  })
}

/** The fastest download and upload in the rows, or `null` when nothing was measured. */
export function peaks(rows: SpeedRow[]): { received: number; sent: number } | null {
  const measured = rows.filter((row) => row.received !== null && row.sent !== null)
  if (measured.length === 0) return null
  return {
    received: Math.max(...measured.map((row) => row.received ?? 0)),
    sent: Math.max(...measured.map((row) => row.sent ?? 0)),
  }
}

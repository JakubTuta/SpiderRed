import { describe, expect, it } from 'vitest'

import { presenceDays } from './presence-days'

/** Hourly starts for the `hours` before and including `now`'s hour. */
function hourly(now: Date, hours: number): string[] {
  return Array.from({ length: hours }, (_, index) => {
    const at = new Date(now)
    at.setMinutes(0, 0, 0)
    at.setHours(at.getHours() - (hours - 1 - index))
    return at.toISOString()
  })
}

const now = new Date(2026, 11, 10, 14, 30)

describe('presenceDays', () => {
  it('makes seven days of 24 cells and calls the last one Today', () => {
    const starts = hourly(now, 168)
    const days = presenceDays(
      { starts, watchedSeconds: starts.map(() => 3600) },
      starts.map(() => 0),
      now,
    )
    expect(days).toHaveLength(7)
    expect(days.at(-1)?.label).toBe('Today')
    expect(days.every((day) => day.cells.length === 24)).toBe(true)
  })

  it('marks an hour home when the device was online for most of the time watched', () => {
    const starts = hourly(now, 168)
    const online = starts.map((_, index) => (index === 167 ? 3600 : index === 166 ? 600 : 0))
    const days = presenceDays({ starts, watchedSeconds: starts.map(() => 3600) }, online, now)
    const today = days.at(-1)
    expect(today?.cells[14]).toBe('home')
    expect(today?.cells[13]).toBe('away')
    expect(today?.homeHours).toBe(1)
  })

  it('shows hours with no watching as not measured, never as away', () => {
    const starts = hourly(now, 168)
    const watched = starts.map((_, index) => (index === 167 ? 0 : 3600))
    const days = presenceDays(
      { starts, watchedSeconds: watched },
      starts.map(() => 0),
      now,
    )
    expect(days.at(-1)?.cells[14]).toBe('notMeasured')
  })

  it('marks the hours after now as the future', () => {
    const starts = hourly(now, 168)
    const days = presenceDays(
      { starts, watchedSeconds: starts.map(() => 3600) },
      starts.map(() => 3600),
      now,
    )
    const today = days.at(-1)
    expect(today?.cells[15]).toBe('future')
    expect(today?.cells[23]).toBe('future')
    expect(today?.cells[14]).toBe('home')
  })

  it('treats days with no data at all as not measured', () => {
    const days = presenceDays({ starts: [], watchedSeconds: [] }, [], now)
    expect(days[0]?.cells.every((cell) => cell === 'notMeasured')).toBe(true)
  })
})

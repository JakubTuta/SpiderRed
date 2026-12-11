import type { PresenceCell } from '@/components/kit/charts'

/** One day of the week for the "When was it home?" tracks. */
export interface PresenceDay {
  /** "Today", or the weekday. */
  label: string
  /** 24 cells, one per hour, from midnight. */
  cells: PresenceCell[]
  /** Hours that were measured and where the device was home. */
  homeHours: number
}

const DAYS = 7
const HOURS = 24

/** Online for at least this share of the time SpiderRed watched counts as home for that hour. */
const HOME_SHARE = 0.5

function dayKey(date: Date): string {
  return `${String(date.getFullYear())}-${String(date.getMonth())}-${String(date.getDate())}`
}

/**
 * Cuts hourly presence into the last seven days of 24 cells. An hour where SpiderRed was not
 * running is `notMeasured`, never "away". Hours after `now` are `future`. Days and hours use the
 * computer's own time zone, because "home at night" means the person's night.
 */
export function presenceDays(
  list: { starts: readonly string[]; watchedSeconds: readonly number[] },
  onlineSeconds: readonly number[],
  now: Date,
): PresenceDay[] {
  const cellsByDay = new Map<string, PresenceCell[]>()
  const cellsFor = (date: Date) => {
    const key = dayKey(date)
    let cells = cellsByDay.get(key)
    if (cells === undefined) {
      cells = Array.from({ length: HOURS }, () => 'notMeasured' as const)
      cellsByDay.set(key, cells)
    }
    return cells
  }

  list.starts.forEach((start, index) => {
    const at = new Date(start)
    if (Number.isNaN(at.getTime())) return
    const watched = list.watchedSeconds[index] ?? 0
    const online = onlineSeconds[index] ?? 0
    const cells = cellsFor(at)
    cells[at.getHours()] =
      watched <= 0 ? 'notMeasured' : online / watched >= HOME_SHARE ? 'home' : 'away'
  })

  const days: PresenceDay[] = []
  for (let back = DAYS - 1; back >= 0; back -= 1) {
    const day = new Date(now.getFullYear(), now.getMonth(), now.getDate() - back)
    const cells = [...cellsFor(day)]
    for (let hour = 0; hour < HOURS; hour += 1) {
      const startOfHour = new Date(day.getFullYear(), day.getMonth(), day.getDate(), hour)
      if (startOfHour.getTime() > now.getTime()) cells[hour] = 'future'
    }
    days.push({
      label: back === 0 ? 'Today' : day.toLocaleDateString('en-US', { weekday: 'long' }),
      cells,
      homeHours: cells.filter((cell) => cell === 'home').length,
    })
  }
  return days
}

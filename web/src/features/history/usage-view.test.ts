import { describe, expect, it } from 'vitest'

import type { UsageBucket } from '@/api/generated/UsageBucket'

import { axisLabels, usageView } from './usage-view'

function bucket(hour: number, overrides: Partial<UsageBucket> = {}): UsageBucket {
  return {
    start: new Date(Date.UTC(2026, 11, 2, hour)).toISOString(),
    watchedSeconds: 3600,
    thisPcReceivedBytes: 0,
    thisPcSentBytes: 0,
    thisPcMeasuredSeconds: 0,
    homeReceivedBytes: 0,
    homeSentBytes: 0,
    homeMeasuredSeconds: 0,
    ...overrides,
  }
}

describe('usageView', () => {
  it('stripes a bucket that was not measured instead of drawing it as zero', () => {
    const view = usageView(
      [
        bucket(0, { thisPcReceivedBytes: 4000, thisPcMeasuredSeconds: 3600 }),
        bucket(1),
        bucket(2, { thisPcReceivedBytes: 1000, thisPcMeasuredSeconds: 1800 }),
      ],
      'hour',
      'pc',
    )

    expect(view.buckets.map((one) => one.state)).toEqual(['ok', 'notMeasured', 'ok'])
    expect(view.buckets[0]?.ratio).toBe(1)
    expect(view.buckets[2]?.ratio).toBe(0.25)
    expect(view.receivedBytes).toBe(5000)
    expect(view.measuredSeconds).toBe(5400)
    expect(view.totalSeconds).toBe(3 * 3600)
  })

  it('reads the router counters for the whole home', () => {
    const view = usageView(
      [bucket(0, { homeReceivedBytes: 900, homeSentBytes: 100, homeMeasuredSeconds: 3600 })],
      'hour',
      'home',
    )

    expect(view.receivedBytes).toBe(900)
    expect(view.sentBytes).toBe(100)
    expect(view.buckets[0]?.label).toContain('downloaded 900 B')
  })

  it('ignores bytes of a bucket that has no measured time', () => {
    const view = usageView([bucket(0, { thisPcReceivedBytes: 500 })], 'hour', 'pc')

    expect(view.receivedBytes).toBe(0)
    expect(view.buckets[0]?.state).toBe('notMeasured')
  })
})

describe('axisLabels', () => {
  const days = Array.from({ length: 168 }, (_, hour) =>
    new Date(Date.UTC(2026, 11, 1, 0) + hour * 3_600_000).toISOString(),
  )

  it('names a weekday under each day of a week and ends with Today', () => {
    const labels = axisLabels(days, 'week', 'UTC')

    expect(labels).toHaveLength(7)
    expect(labels[0]).toBe('Tue')
    expect(labels.at(-1)).toBe('Today')
  })

  it('writes times for a day and ends with Now', () => {
    const hours = days.slice(0, 24)
    const labels = axisLabels(hours, 'day', 'UTC')

    expect(labels[0]).toBe('00:00')
    expect(labels.at(-1)).toBe('Now')
  })

  it('gives nothing when there is nothing to label', () => {
    expect(axisLabels([], 'week')).toEqual([])
  })
})

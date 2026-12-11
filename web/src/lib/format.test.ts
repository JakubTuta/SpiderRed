import { describe, expect, it } from 'vitest'

import {
  formatBucket,
  formatClock,
  formatBytes,
  formatChange,
  formatDateTime,
  formatDayRange,
  formatDuration,
  formatRate,
  plural,
  timeAgo,
} from './format'

const now = new Date('2026-12-01T12:00:00Z')

describe('timeAgo', () => {
  it('says "just now" for under a minute', () => {
    expect(timeAgo('2026-12-01T11:59:30Z', now)).toBe('just now')
  })

  it('uses minutes, hours and days', () => {
    expect(timeAgo('2026-12-01T11:58:00Z', now)).toBe('2 minutes ago')
    expect(timeAgo('2026-12-01T11:00:00Z', now)).toBe('1 hour ago')
    expect(timeAgo('2026-11-28T12:00:00Z', now)).toBe('3 days ago')
  })

  it('is honest about unreadable times', () => {
    expect(timeAgo('not a date', now)).toBe('at an unknown time')
  })
})

describe('plural', () => {
  it('adds an s except for one', () => {
    expect(plural(1, 'device')).toBe('1 device')
    expect(plural(0, 'device')).toBe('0 devices')
    expect(plural(2, 'device')).toBe('2 devices')
  })
})

describe('formatBytes', () => {
  it('writes sizes in plain units', () => {
    expect(formatBytes(0)).toBe('0 B')
    expect(formatBytes(850)).toBe('850 B')
    expect(formatBytes(45_200)).toBe('45.2 KB')
    expect(formatBytes(1_300_000)).toBe('1.3 MB')
    expect(formatBytes(3_200_000_000)).toBe('3.2 GB')
    expect(formatBytes(2_500_000_000_000)).toBe('2.5 TB')
  })

  it('does not invent a size for numbers that make no sense', () => {
    expect(formatBytes(-1)).toBe('unknown')
    expect(formatBytes(Number.NaN)).toBe('unknown')
  })
})

describe('formatDuration', () => {
  it('uses the two biggest parts and never seconds', () => {
    expect(formatDuration(0)).toBe('no time')
    expect(formatDuration(20)).toBe('under a minute')
    expect(formatDuration(60)).toBe('1 minute')
    expect(formatDuration(45 * 60)).toBe('45 minutes')
    expect(formatDuration(3600)).toBe('1 hour')
    expect(formatDuration(6 * 3600 + 20 * 60 + 40)).toBe('6 hours 20 minutes')
    expect(formatDuration(2 * 86_400)).toBe('2 days')
    expect(formatDuration(2 * 86_400 + 3 * 3600 + 59 * 60)).toBe('2 days 3 hours')
  })

  it('does not invent a time for numbers that make no sense', () => {
    expect(formatDuration(-5)).toBe('unknown')
    expect(formatDuration(Number.NaN)).toBe('unknown')
  })
})

describe('formatBucket', () => {
  it('labels a minute with the time, an hour with the weekday and a day with the date', () => {
    expect(formatBucket('2026-12-02T14:05:00Z', 'minute', 'UTC')).toBe('14:05')
    expect(formatBucket('2026-12-02T14:00:00Z', 'hour', 'UTC')).toBe('Wed 14:00')
    expect(formatBucket('2026-12-02T00:00:00Z', 'day', 'UTC')).toBe('2 Dec')
  })

  it('uses the time zone it is given', () => {
    expect(formatBucket('2026-12-02T14:00:00Z', 'hour', 'Europe/Warsaw')).toBe('Wed 15:00')
  })

  it('is honest about unreadable times', () => {
    expect(formatBucket('not a date', 'hour')).toBe('unknown time')
  })
})

describe('formatClock', () => {
  it('shows the time of day with seconds', () => {
    expect(formatClock('2026-12-02T14:05:09Z', 'UTC')).toBe('14:05:09')
    expect(formatClock('2026-12-02T14:05:09Z', 'Europe/Warsaw')).toBe('15:05:09')
  })

  it('is honest about unreadable times', () => {
    expect(formatClock('not a date')).toBe('unknown time')
  })
})

describe('formatDayRange', () => {
  it('names the first and the last day of a week', () => {
    expect(formatDayRange('2026-11-25T00:00:00Z', '2026-12-02T00:00:00Z', 'UTC')).toBe(
      '25 Nov – 1 Dec',
    )
  })

  it('uses the time zone it is given', () => {
    // Midnight in Warsaw is 23:00 the evening before.
    expect(formatDayRange('2026-11-24T23:00:00Z', '2026-12-01T23:00:00Z', 'Europe/Warsaw')).toBe(
      '25 Nov – 1 Dec',
    )
  })

  it('is honest about unreadable times', () => {
    expect(formatDayRange('nope', '2026-12-02T00:00:00Z')).toBe('unknown days')
  })
})

describe('formatChange', () => {
  it('says more, less or the same, in whole percent', () => {
    expect(formatChange(40)).toBe('That is about 40% more than the week before.')
    expect(formatChange(-25)).toBe('That is about 25% less than the week before.')
    expect(formatChange(0)).toBe('That is about the same as the week before.')
  })
})

describe('formatRate', () => {
  it('writes speeds in plain units', () => {
    expect(formatRate(0)).toBe('0 B/s')
    expect(formatRate(850)).toBe('850 B/s')
    expect(formatRate(45_200)).toBe('45.2 KB/s')
    expect(formatRate(120_000)).toBe('120 KB/s')
    expect(formatRate(2_300_000)).toBe('2.3 MB/s')
    expect(formatRate(1_500_000_000)).toBe('1.5 GB/s')
    expect(formatRate(5_000_000_000_000)).toBe('5000 GB/s')
  })

  it('writes the same speeds in bits when asked, the way internet plans are sold', () => {
    expect(formatRate(0, 'bits')).toBe('0 bit/s')
    expect(formatRate(100, 'bits')).toBe('800 bit/s')
    expect(formatRate(850, 'bits')).toBe('6.8 Kbit/s')
    expect(formatRate(2_300_000, 'bits')).toBe('18.4 Mbit/s')
    expect(formatRate(12_500_000, 'bits')).toBe('100 Mbit/s')
    expect(formatRate(125_000_000, 'bits')).toBe('1.0 Gbit/s')
  })

  it('does not invent a speed for numbers that make no sense', () => {
    expect(formatRate(Number.NaN, 'bits')).toBe('unknown')
    expect(formatRate(-1)).toBe('unknown')
    expect(formatRate(Number.NaN)).toBe('unknown')
    expect(formatRate(Number.POSITIVE_INFINITY)).toBe('unknown')
  })
})

describe('formatDateTime', () => {
  it('gives the day and the time of day', () => {
    expect(formatDateTime('2026-12-03T14:05:09Z', 'UTC')).toBe('3 Dec, 14:05')
  })

  it('is honest about unreadable times', () => {
    expect(formatDateTime('not a date')).toBe('unknown time')
  })
})

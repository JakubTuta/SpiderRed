import { describe, expect, it } from 'vitest'

import {
  availableRanges,
  DEFAULT_RANGE,
  fitRange,
  parseRange,
  rangePhrase,
  RETENTION_CHOICES,
  retentionLabel,
} from './ranges'

describe('parseRange', () => {
  it('keeps a range it knows', () => {
    expect(parseRange('week')).toBe('week')
  })

  it('falls back to the default for anything else', () => {
    for (const value of ['', 'decade', 'Week', 7, null, undefined, {}]) {
      expect(parseRange(value)).toBe(DEFAULT_RANGE)
    }
  })
})

describe('availableRanges', () => {
  it('offers only the ranges that fit in the days kept', () => {
    expect(availableRanges(7).map((range) => range.value)).toEqual(['hour', 'day', 'week'])
    expect(availableRanges(30).map((range) => range.value)).toEqual([
      'hour',
      'day',
      'week',
      'month',
    ])
    expect(availableRanges(365)).toHaveLength(5)
  })

  it('still offers the hour and the day when almost nothing is kept', () => {
    expect(availableRanges(1).map((range) => range.value)).toEqual(['hour', 'day'])
  })

  it('offers one range for each retention choice that is longer than the one before', () => {
    const counts = RETENTION_CHOICES.map((choice) => availableRanges(choice.days).length)
    expect(counts).toEqual([3, 4, 4, 5])
  })
})

describe('fitRange', () => {
  it('keeps a range that fits', () => {
    expect(fitRange('month', 90)).toBe('month')
    expect(fitRange('week', 7)).toBe('week')
  })

  it('takes the longest range that fits when the chosen one is too long', () => {
    expect(fitRange('year', 30)).toBe('month')
    expect(fitRange('month', 7)).toBe('week')
  })

  it('takes the day when history is shorter than a day', () => {
    expect(fitRange('year', 0)).toBe(DEFAULT_RANGE)
  })
})

describe('retentionLabel', () => {
  it('uses the words of the four choices', () => {
    expect(retentionLabel(7)).toBe('1 week')
    expect(retentionLabel(365)).toBe('1 year')
  })

  it('writes any other number as days', () => {
    expect(retentionLabel(45)).toBe('45 days')
  })
})

describe('rangePhrase', () => {
  it('finishes the sentence for every range', () => {
    expect(rangePhrase('hour')).toBe('in the last hour')
    expect(rangePhrase('year')).toBe('in the last year')
  })
})

import { describe, expect, it } from 'vitest'

import type { LinkQuality } from '@/api/generated/LinkQuality'

import { formatLoss, formatMilliseconds, linkWord } from './quality-text'

const link: LinkQuality = {
  address: '192.168.1.1',
  level: 'good',
  silent: false,
  samples: 20,
  lossPercent: 0,
  averageMs: 2,
  slowestMs: 3,
  jitterMs: 0.5,
  recentMs: [],
}

describe('linkWord', () => {
  it('names the level in words', () => {
    expect(linkWord(link)).toBe('Good')
    expect(linkWord({ ...link, level: 'poor' })).toBe('Poor')
    expect(linkWord({ ...link, level: 'bad' })).toBe('Bad')
  })

  it('says it is checking while there is no level yet', () => {
    expect(linkWord({ ...link, level: null })).toBe('Checking…')
  })

  it('says so when the address ignores pings, rather than calling the link bad', () => {
    expect(linkWord({ ...link, level: null, silent: true })).toBe('Does not answer pings')
  })
})

describe('formatMilliseconds', () => {
  it('rounds to a number a person can read', () => {
    expect(formatMilliseconds(0.43)).toBe('0.4 ms')
    expect(formatMilliseconds(2.6)).toBe('3 ms')
    expect(formatMilliseconds(142.4)).toBe('142 ms')
  })

  it('is honest about numbers it cannot read', () => {
    expect(formatMilliseconds(Number.NaN)).toBe('unknown')
    expect(formatMilliseconds(-1)).toBe('unknown')
  })
})

describe('formatLoss', () => {
  it('shows the share that was lost', () => {
    expect(formatLoss(0)).toBe('0 %')
    expect(formatLoss(1.5)).toBe('1.5 %')
    expect(formatLoss(2)).toBe('2 %')
    expect(formatLoss(12.4)).toBe('12 %')
    expect(formatLoss(100)).toBe('100 %')
  })
})

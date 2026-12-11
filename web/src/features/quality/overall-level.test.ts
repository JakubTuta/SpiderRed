import { describe, expect, it } from 'vitest'

import type { LinkQuality } from '@/api/generated/LinkQuality'
import type { Quality } from '@/api/generated/Quality'

import { overallLevel } from './overall-level'

function link(level: LinkQuality['level']): LinkQuality {
  return {
    address: '192.168.18.1',
    level,
    silent: false,
    samples: 20,
    lossPercent: 0,
    averageMs: 2,
    slowestMs: 4,
    jitterMs: 1,
    recentMs: [],
  }
}

function quality(home: LinkQuality | null, internet: LinkQuality | null, enabled = true): Quality {
  return { enabled, home, internet, summary: '', everySeconds: 5 }
}

describe('overallLevel', () => {
  it('is the worse of the two links', () => {
    expect(overallLevel(quality(link('good'), link('poor'))).word).toBe('Poor')
    expect(overallLevel(quality(link('bad'), link('good'))).word).toBe('Bad')
    expect(overallLevel(quality(link('good'), link('good')))).toEqual({
      word: 'Good',
      tone: 'good',
    })
  })

  it('uses the one link that has an answer', () => {
    expect(overallLevel(quality(link('good'), null)).word).toBe('Good')
    expect(overallLevel(quality(link(null), link('poor'))).word).toBe('Poor')
  })

  it('never makes a warning red or a bad level look neutral', () => {
    expect(overallLevel(quality(link('bad'), null)).tone).toBe('warn')
  })

  it('says so when it is off or has too little to say', () => {
    expect(overallLevel(quality(link('good'), null, false)).word).toBe('Off')
    expect(overallLevel(quality(link(null), null)).word).toBe('Not enough data')
    expect(overallLevel(undefined).word).toBe('Not enough data')
  })
})

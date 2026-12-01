import { describe, expect, it } from 'vitest'

import { plural, timeAgo } from './format'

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

import { describe, expect, it } from 'vitest'

import { DEFAULT_DRAFT, draftToTiming, type TimingDraft } from './timing-draft'

const NOW = new Date(2026, 11, 3, 10, 0, 0) // 3 December 2026, 10:00 on this PC's clock

function timing(change: Partial<TimingDraft>) {
  return draftToTiming({ ...DEFAULT_DRAFT, ...change }, NOW)
}

describe('draftToTiming', () => {
  it('means no end for "until I remove it"', () => {
    expect(timing({ kind: 'always' })).toEqual({ ok: true, timing: { kind: 'always' } })
  })

  it('ends in an hour', () => {
    const answer = timing({ kind: 'hour' })
    expect(answer).toEqual({
      ok: true,
      timing: { kind: 'until', until: new Date(2026, 11, 3, 11, 0, 0).toISOString() },
    })
  })

  it('ends at the next midnight of the local clock', () => {
    const answer = timing({ kind: 'tomorrow' })
    expect(answer).toEqual({
      ok: true,
      timing: { kind: 'until', until: new Date(2026, 11, 4, 0, 0, 0).toISOString() },
    })
  })

  it('ends half a minute later when it is half a minute before midnight', () => {
    const answer = draftToTiming(
      { ...DEFAULT_DRAFT, kind: 'tomorrow' },
      new Date(2026, 11, 3, 23, 59, 30),
    )
    expect(answer).toEqual({
      ok: true,
      timing: { kind: 'until', until: new Date(2026, 11, 4, 0, 0, 0).toISOString() },
    })
  })

  it('ends a whole day later when it is exactly midnight', () => {
    const answer = draftToTiming(
      { ...DEFAULT_DRAFT, kind: 'tomorrow' },
      new Date(2026, 11, 4, 0, 0, 0),
    )
    expect(answer).toEqual({
      ok: true,
      timing: { kind: 'until', until: new Date(2026, 11, 5, 0, 0, 0).toISOString() },
    })
  })

  it('ends at the next midnight when the month or year turns', () => {
    const answer = draftToTiming(
      { ...DEFAULT_DRAFT, kind: 'tomorrow' },
      new Date(2026, 11, 31, 18, 0, 0),
    )
    expect(answer).toEqual({
      ok: true,
      timing: { kind: 'until', until: new Date(2027, 0, 1, 0, 0, 0).toISOString() },
    })
  })

  it('turns a schedule into minutes, also over midnight', () => {
    expect(timing({ kind: 'schedule', days: 31 })).toEqual({
      ok: true,
      timing: { kind: 'weekly', days: 31, startMinute: 1320, endMinute: 360 },
    })
  })

  it('reads an end of 00:00 as the end of the day', () => {
    expect(timing({ kind: 'schedule', start: '18:00', end: '00:00' })).toEqual({
      ok: true,
      timing: { kind: 'weekly', days: 127, startMinute: 1080, endMinute: 1440 },
    })
  })

  it('says what is wrong with a schedule', () => {
    expect(timing({ kind: 'schedule', days: 0 })).toEqual({
      ok: false,
      message: 'Pick at least one day.',
    })
    expect(timing({ kind: 'schedule', start: '', end: '06:00' })).toEqual({
      ok: false,
      message: 'Type both times, like 22:00.',
    })
    expect(timing({ kind: 'schedule', start: '08:00', end: '08:00' })).toEqual({
      ok: false,
      message: 'Pick two different times.',
    })
  })
})

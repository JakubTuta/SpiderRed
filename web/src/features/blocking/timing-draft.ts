import type { RuleTiming } from '@/api/generated/RuleTiming'

import { clockToMinutes, endOfDayMinute } from './rule-text'

/** The ways a person can say when a rule applies. */
export type TimingKind = 'always' | 'hour' | 'tomorrow' | 'schedule'

/** What the form holds about timing, before it becomes a `RuleTiming`. */
export interface TimingDraft {
  kind: TimingKind
  /** The days of a schedule, as bits (Monday is 1). */
  days: number
  /** "HH:MM" */
  start: string
  /** "HH:MM". A time before the start runs over midnight. */
  end: string
}

/** Every day, from ten at night to six in the morning: what most people want a schedule for. */
export const DEFAULT_DRAFT: TimingDraft = {
  kind: 'always',
  days: 127,
  start: '22:00',
  end: '06:00',
}

/** The timing a draft means, or the sentence that says what is wrong with it. */
export function draftToTiming(
  draft: TimingDraft,
  now: Date,
): { ok: true; timing: RuleTiming } | { ok: false; message: string } {
  switch (draft.kind) {
    case 'always':
      return { ok: true, timing: { kind: 'always' } }
    case 'hour':
      return {
        ok: true,
        timing: { kind: 'until', until: new Date(now.getTime() + 60 * 60_000).toISOString() },
      }
    case 'tomorrow': {
      // The next midnight on this PC's clock. The browser runs on the same PC as the app.
      const midnight = new Date(now)
      midnight.setHours(24, 0, 0, 0)
      return { ok: true, timing: { kind: 'until', until: midnight.toISOString() } }
    }
    case 'schedule': {
      if (draft.days === 0) return { ok: false, message: 'Pick at least one day.' }
      const start = clockToMinutes(draft.start)
      const end = clockToMinutes(draft.end)
      if (start === null || end === null) {
        return { ok: false, message: 'Type both times, like 22:00.' }
      }
      const endMinute = endOfDayMinute(end)
      if (start === endMinute) return { ok: false, message: 'Pick two different times.' }
      return {
        ok: true,
        timing: { kind: 'weekly', days: draft.days, startMinute: start, endMinute },
      }
    }
  }
}

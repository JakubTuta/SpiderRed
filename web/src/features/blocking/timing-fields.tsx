import { useId } from 'react'

import { Segmented, TextField } from '@/components/kit/controls'
import { cn } from '@/lib/utils'

import { DAY_BITS } from './rule-text'
import type { TimingDraft, TimingKind } from './timing-draft'

const CHOICES = [
  { value: 'always', label: 'Always' },
  { value: 'hour', label: 'For the next hour' },
  { value: 'tomorrow', label: 'Until midnight' },
  { value: 'schedule', label: 'On set days and times' },
] as const satisfies readonly { value: TimingKind; label: string }[]

const DAYS = [
  { bit: DAY_BITS[0], short: 'Mon', long: 'Monday' },
  { bit: DAY_BITS[1], short: 'Tue', long: 'Tuesday' },
  { bit: DAY_BITS[2], short: 'Wed', long: 'Wednesday' },
  { bit: DAY_BITS[3], short: 'Thu', long: 'Thursday' },
  { bit: DAY_BITS[4], short: 'Fri', long: 'Friday' },
  { bit: DAY_BITS[5], short: 'Sat', long: 'Saturday' },
  { bit: DAY_BITS[6], short: 'Sun', long: 'Sunday' },
] as const

/** How long a rule lasts: always, for a while, or on certain days between two times. */
export function TimingFields({
  value,
  onChange,
  disabled = false,
}: {
  value: TimingDraft
  onChange: (next: TimingDraft) => void
  disabled?: boolean
}) {
  const id = useId()
  return (
    <fieldset className="flex flex-col gap-4" disabled={disabled}>
      <legend className="sr-only">When should it apply?</legend>
      <Segmented
        label="When it applies"
        value={value.kind}
        options={CHOICES}
        onChange={(kind) => {
          onChange({ ...value, kind })
        }}
      />

      {value.kind === 'schedule' ? (
        <>
          <div role="group" aria-label="Days of the week" className="flex flex-wrap gap-1.5">
            {DAYS.map((day) => {
              const on = (value.days & day.bit) !== 0
              return (
                <button
                  key={day.bit}
                  type="button"
                  aria-pressed={on}
                  aria-label={day.long}
                  onClick={() => {
                    onChange({ ...value, days: value.days ^ day.bit })
                  }}
                  className={cn(
                    'h-10 min-w-[52px] rounded-xl border-[1.5px] border-border2 bg-surface px-3 text-sm font-semibold text-text2 hover:bg-hover',
                    on && 'border-brand-text bg-brand-tint text-brand-text',
                  )}
                >
                  {day.short}
                </button>
              )
            })}
          </div>
          <div className="flex flex-wrap items-end gap-4">
            <label className="flex flex-col gap-1.5" htmlFor={`${id}-from`}>
              <span className="text-sm font-semibold">From</span>
              <TextField
                id={`${id}-from`}
                type="time"
                value={value.start}
                onChange={(event) => {
                  onChange({ ...value, start: event.target.value })
                }}
              />
            </label>
            <label className="flex flex-col gap-1.5" htmlFor={`${id}-to`}>
              <span className="text-sm font-semibold">Until</span>
              <TextField
                id={`${id}-to`}
                type="time"
                value={value.end}
                onChange={(event) => {
                  onChange({ ...value, end: event.target.value })
                }}
              />
            </label>
            <p className="pb-2.5 text-sm text-muted-foreground">
              Times use this PC&apos;s clock and may run past midnight.
            </p>
          </div>
        </>
      ) : null}
    </fieldset>
  )
}

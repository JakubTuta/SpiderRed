import { useId } from 'react'

import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'

import { DAY_BITS } from './rule-text'
import type { TimingDraft, TimingKind } from './timing-draft'

const CHOICES: { value: TimingKind; label: string }[] = [
  { value: 'always', label: 'Until I remove the rule' },
  { value: 'hour', label: 'For the next hour' },
  { value: 'tomorrow', label: 'Until tomorrow' },
  { value: 'schedule', label: 'On a schedule' },
]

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
    <fieldset className="space-y-3" disabled={disabled}>
      <legend className="text-sm font-medium">When should it apply?</legend>
      <RadioGroup
        value={value.kind}
        onValueChange={(kind) => {
          onChange({ ...value, kind: kind as TimingKind }) // The items below are the only values.
        }}
        aria-label="When it applies"
      >
        {CHOICES.map((choice) => (
          <div key={choice.value} className="flex items-center gap-3">
            <RadioGroupItem value={choice.value} id={`${id}-${choice.value}`} />
            <Label htmlFor={`${id}-${choice.value}`} className="font-normal">
              {choice.label}
            </Label>
          </div>
        ))}
      </RadioGroup>

      {value.kind === 'schedule' ? (
        <div className="space-y-3 rounded-md border p-3">
          <ToggleGroup
            type="multiple"
            variant="outline"
            aria-label="Days of the week"
            value={DAYS.filter((day) => (value.days & day.bit) !== 0).map((day) => String(day.bit))}
            onValueChange={(picked) => {
              onChange({ ...value, days: picked.reduce((bits, bit) => bits | Number(bit), 0) })
            }}
          >
            {DAYS.map((day) => (
              <ToggleGroupItem key={day.bit} value={String(day.bit)} aria-label={day.long}>
                {day.short}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
          <div className="flex flex-wrap items-end gap-4">
            <div className="space-y-1">
              <Label htmlFor={`${id}-from`}>From</Label>
              <Input
                id={`${id}-from`}
                type="time"
                value={value.start}
                onChange={(event) => {
                  onChange({ ...value, start: event.target.value })
                }}
              />
            </div>
            <div className="space-y-1">
              <Label htmlFor={`${id}-to`}>Until</Label>
              <Input
                id={`${id}-to`}
                type="time"
                value={value.end}
                onChange={(event) => {
                  onChange({ ...value, end: event.target.value })
                }}
              />
            </div>
          </div>
          <p className="text-sm text-muted-foreground">
            A time earlier than the start runs over midnight. The clock of this PC is used.
          </p>
        </div>
      ) : null}
    </fieldset>
  )
}

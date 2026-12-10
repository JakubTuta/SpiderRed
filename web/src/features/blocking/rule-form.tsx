import { useState, type ReactNode } from 'react'

import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogFooter, DialogTrigger } from '@/components/ui/dialog'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'

import { ReadOnlyNote } from './read-only-note'

/**
 * A button that opens a dialog. `children` gets a function that closes it. The form inside is
 * mounted again each time the dialog opens, so it starts fresh.
 */
export function RuleDialog({
  label,
  ariaLabel,
  children,
}: {
  label: string
  ariaLabel: string
  children: (close: () => void) => ReactNode
}) {
  const [open, setOpen] = useState(false)
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button variant="outline" size="sm" aria-label={ariaLabel}>
          {label}
        </Button>
      </DialogTrigger>
      <DialogContent>
        {children(() => {
          setOpen(false)
        })}
      </DialogContent>
    </Dialog>
  )
}

/** The "Watch first" switch with its explanation. */
export function WatchFirstSwitch({
  id,
  checked,
  onChange,
  disabled,
  children,
}: {
  id: string
  checked: boolean
  onChange: (checked: boolean) => void
  disabled: boolean
  children: ReactNode
}) {
  return (
    <div className="flex items-start gap-3">
      <Switch id={id} checked={checked} onCheckedChange={onChange} disabled={disabled} />
      <div className="space-y-1">
        <Label htmlFor={id}>Watch first</Label>
        <p className="text-sm text-muted-foreground">{children}</p>
      </div>
    </div>
  )
}

/** Why the form is read-only, a mistake in the input, and a failed save. */
export function RuleFormMessages({
  status,
  canChange,
  mistake,
  saveError,
}: {
  status: BlockingStatus | undefined
  canChange: boolean
  mistake: string | null
  saveError: string | null
}) {
  return (
    <>
      {status !== undefined && !canChange ? <ReadOnlyNote status={status} /> : null}
      {mistake ? (
        <p role="alert" className="text-sm text-destructive">
          {mistake}
        </p>
      ) : null}
      {saveError ? (
        <p role="alert" className="text-sm text-destructive">
          {saveError}
        </p>
      ) : null}
    </>
  )
}

/** Cancel and the button that makes the rule. */
export function RuleFormFooter({
  disabled,
  submitLabel,
  onClose,
}: {
  disabled: boolean
  submitLabel: string
  onClose: () => void
}) {
  return (
    <DialogFooter>
      <Button type="button" variant="ghost" onClick={onClose}>
        Cancel
      </Button>
      <Button type="submit" disabled={disabled}>
        {submitLabel}
      </Button>
    </DialogFooter>
  )
}

import { useState } from 'react'

import type { Settings } from '@/api/generated/Settings'
import { HelpTip } from '@/components/layout/help-tip'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/components/ui/dialog'
import { Label } from '@/components/ui/label'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { RETENTION_CHOICES, retentionLabel } from '@/features/history/ranges'
import { useDeleteHistory } from '@/features/history/use-history'

import { useUpdateSettings } from './use-settings'

/** How long SpiderRed remembers how much data was used and when devices were online. */
export function KeepHistorySetting({ settings }: { settings: Settings }) {
  const update = useUpdateSettings()
  // A shorter time deletes history, so it waits here until the person agrees.
  const [asking, setAsking] = useState<number | null>(null)
  // While a change is being saved, show the new choice right away.
  const days = update.isPending
    ? (update.variables.historyDays ?? settings.historyDays)
    : settings.historyDays

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-1">
          Keep history for
          <HelpTip label="What does SpiderRed save?">
            SpiderRed saves how much data each program and website used, how much your home used,
            and how long each device was online. It never saves what was sent or received, and never
            the addresses of websites. It all stays on this PC.
          </HelpTip>
        </CardTitle>
        <p className="text-sm text-muted-foreground">
          The History page shows what happened in the past. Older history is deleted for good. A
          shorter time deletes the older history right away.
        </p>
      </CardHeader>
      <CardContent className="space-y-3">
        <RadioGroup
          value={String(days)}
          onValueChange={(value) => {
            const chosen = Number(value)
            if (chosen < settings.historyDays) setAsking(chosen)
            else update.mutate({ historyDays: chosen })
          }}
          disabled={update.isPending}
          aria-label="Keep history for"
        >
          {RETENTION_CHOICES.map((choice) => (
            <div key={choice.days} className="flex items-center gap-3">
              <RadioGroupItem value={String(choice.days)} id={`keep-history-${choice.days}`} />
              <Label htmlFor={`keep-history-${choice.days}`} className="font-normal">
                {choice.label}
              </Label>
            </div>
          ))}
        </RadioGroup>
        {update.isError ? (
          <Alert variant="destructive">
            <AlertTitle>We could not save this</AlertTitle>
            <AlertDescription>{update.error.message}</AlertDescription>
          </Alert>
        ) : null}
      </CardContent>
      <Dialog
        open={asking !== null}
        onOpenChange={(next) => {
          if (!next) setAsking(null)
        }}
      >
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Keep only {retentionLabel(asking ?? settings.historyDays)}?</DialogTitle>
            <DialogDescription>
              History older than that is deleted now, for good. You cannot undo it.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <DialogClose asChild>
              <Button variant="outline">Cancel</Button>
            </DialogClose>
            <Button
              variant="destructive"
              onClick={() => {
                if (asking !== null) update.mutate({ historyDays: asking })
                setAsking(null)
              }}
            >
              Delete older history
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </Card>
  )
}

/** A button that, after asking again, deletes all history. */
export function DeleteHistorySetting() {
  const [open, setOpen] = useState(false)
  const remove = useDeleteHistory()

  return (
    <Card>
      <CardHeader>
        <CardTitle>Delete history</CardTitle>
        <p className="text-sm text-muted-foreground">
          Removes everything SpiderRed saved about the past: data used, program and website names,
          and when devices were online. Your devices and settings stay.
        </p>
      </CardHeader>
      <CardContent className="space-y-3">
        <Dialog
          open={open}
          onOpenChange={(next) => {
            if (next) remove.reset()
            setOpen(next)
          }}
        >
          <DialogTrigger asChild>
            <Button variant="outline">Delete history…</Button>
          </DialogTrigger>
          <DialogContent>
            <DialogHeader>
              <DialogTitle>Delete all history?</DialogTitle>
              <DialogDescription>
                This removes all saved history from this PC. You cannot undo it. SpiderRed starts
                saving history again right away.
              </DialogDescription>
            </DialogHeader>
            {remove.isError ? (
              <p role="alert" className="text-sm text-destructive">
                {remove.error.message}
              </p>
            ) : null}
            <DialogFooter>
              <DialogClose asChild>
                <Button variant="outline">Keep history</Button>
              </DialogClose>
              <Button
                variant="destructive"
                disabled={remove.isPending}
                onClick={() => {
                  remove.mutate(undefined, {
                    onSuccess: () => {
                      setOpen(false)
                    },
                  })
                }}
              >
                Delete all history
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
        {remove.isSuccess ? (
          <p role="status" className="text-sm">
            History deleted.
          </p>
        ) : null}
      </CardContent>
    </Card>
  )
}

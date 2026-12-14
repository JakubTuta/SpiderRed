import { useState } from 'react'

import { Button } from '@/components/kit/button'
import { Segmented } from '@/components/kit/controls'
import { HelpTip } from '@/components/kit/help-tip'
import { Notice } from '@/components/kit/messages'
import { ConfirmDialog } from '@/components/kit/modal'
import { useUpdateSettings } from '@/features/settings/use-settings'
import { formatBytes } from '@/lib/format'

import { RETENTION_CHOICES, retentionLabel } from './ranges'
import { useDeleteHistory, useHistorySize } from './use-history'

/** How long SpiderRed remembers how much data was used and when devices were online. */
export function KeepHistorySetting({ historyDays }: { historyDays: number }) {
  const update = useUpdateSettings()
  // A shorter time deletes history, so it waits here until the person agrees.
  const [asking, setAsking] = useState<number | null>(null)
  // While a change is being saved, show the new choice right away.
  const days = update.isPending ? (update.variables.historyDays ?? historyDays) : historyDays

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="flex flex-col gap-0.5">
          <span className="font-semibold">
            Keep history for{' '}
            <HelpTip label="What does SpiderRed save?">
              SpiderRed saves how much data each program and website used, how much your home used,
              and how long each device was online. It never saves what was sent or received, and
              never the addresses of websites. It all stays on this PC.
            </HelpTip>
          </span>
          <span className="text-sm text-muted-foreground">
            A shorter time deletes older history straight away.
          </span>
        </div>
        <Segmented
          label="Keep history for"
          value={String(days)}
          onChange={(value) => {
            const chosen = Number(value)
            if (chosen < historyDays) setAsking(chosen)
            else update.mutate({ historyDays: chosen })
          }}
          options={RETENTION_CHOICES.map((choice) => ({
            value: String(choice.days),
            label: choice.label,
            disabled: update.isPending,
          }))}
        />
      </div>
      {update.isError ? (
        <Notice tone="warn" role="alert" title="We could not save this">
          {update.error.message}
        </Notice>
      ) : null}
      <ConfirmDialog
        open={asking !== null}
        onOpenChange={(next) => {
          if (!next) setAsking(null)
        }}
        title={`Keep only ${retentionLabel(asking ?? historyDays)}?`}
        confirmLabel="Delete older history"
        onConfirm={() => {
          if (asking !== null) update.mutate({ historyDays: asking })
          setAsking(null)
        }}
      >
        History older than that is deleted now, for good. You cannot undo it.
      </ConfirmDialog>
    </div>
  )
}

/** A button that, after asking again, deletes all history. */
export function DeleteHistorySetting() {
  const [open, setOpen] = useState(false)
  const remove = useDeleteHistory()
  const size = useHistorySize()

  return (
    <div className="flex flex-col gap-3 border-t border-line pt-4">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="flex flex-col gap-0.5">
          <span className="font-semibold">Delete all history</span>
          <span className="text-sm text-muted-foreground">
            Removes what SpiderRed saved about the past. Devices and their names stay.
          </span>
          <span className="text-sm text-muted-foreground">
            {size.data
              ? `The history file is about ${formatBytes(size.data.usedBytes)}.`
              : size.isError
                ? 'We can’t tell how big the history file is.'
                : 'Checking how big the history file is…'}
          </span>
        </div>
        <Button
          icon="trash"
          onClick={() => {
            remove.reset()
            setOpen(true)
          }}
        >
          Delete all history…
        </Button>
      </div>
      {remove.isError ? (
        <Notice tone="warn" role="alert" title="We could not delete the history">
          {remove.error.message}
        </Notice>
      ) : null}
      {remove.isSuccess ? (
        <p role="status" className="text-sm font-medium">
          History deleted.
        </p>
      ) : null}
      <ConfirmDialog
        open={open}
        onOpenChange={setOpen}
        title="Delete all history?"
        confirmLabel="Delete all history"
        cancelLabel="Keep history"
        onConfirm={() => {
          remove.mutate()
        }}
      >
        This removes all saved history from this PC. You cannot undo it. SpiderRed starts saving
        history again right away.
      </ConfirmDialog>
    </div>
  )
}

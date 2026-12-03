import { useState, type SyntheticEvent } from 'react'

import { ApiError, PROBLEM } from '@/api/client'
import type { RulePreview } from '@/api/generated/RulePreview'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/components/ui/dialog'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { formatBytes, plural } from '@/lib/format'

import { ReadOnlyNote } from './read-only-note'
import { DEFAULT_DRAFT, draftToTiming, type TimingDraft } from './timing-draft'
import { TimingFields } from './timing-fields'
import { useBlocking, useCreateRule, useProgramPreview, useUndoChange } from './use-blocking'

/** What a program did last week, in a sentence. */
export function previewSentence(preview: RulePreview): string {
  if (preview.bytesLastWeek === null || preview.daysSeen === 0) {
    return 'SpiderRed saw nothing from this program in the last week.'
  }
  return `In the last week it used ${formatBytes(preview.bytesLastWeek)} on ${plural(preview.daysSeen, 'day')}.`
}

/**
 * A button that opens a form for blocking one program on this PC. `program` is the name the
 * rule uses, `title` the name people see.
 */
export function BlockProgramDialog({ program, title }: { program: string; title: string }) {
  const [open, setOpen] = useState(false)
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button variant="outline" size="sm" aria-label={`Block ${title}`}>
          Block…
        </Button>
      </DialogTrigger>
      <DialogContent>
        {/* Mounted again each time the dialog opens, so the form starts fresh. */}
        <BlockForm
          program={program}
          title={title}
          onClose={() => {
            setOpen(false)
          }}
        />
      </DialogContent>
    </Dialog>
  )
}

function BlockForm({
  program,
  title,
  onClose,
}: {
  program: string
  title: string
  onClose: () => void
}) {
  const status = useBlocking()
  const preview = useProgramPreview(program, true)
  const create = useCreateRule()
  const undo = useUndoChange()
  const [watchFirst, setWatchFirst] = useState(false)
  const [draft, setDraft] = useState<TimingDraft>(DEFAULT_DRAFT)
  const [mistake, setMistake] = useState<string | null>(null)
  const [done, setDone] = useState<'blocked' | 'watching' | null>(null)

  const refused = preview.error instanceof ApiError && preview.error.type === PROBLEM.protected
  const canChange = status.data?.canChange === true && status.data.state !== 'needsService'

  const handleSubmit = (event: SyntheticEvent) => {
    event.preventDefault()
    const timing = draftToTiming(draft, new Date())
    if (!timing.ok) {
      setMistake(timing.message)
      return
    }
    setMistake(null)
    create.mutate(
      {
        subject: { kind: 'program', program },
        action: 'block',
        mode: watchFirst ? 'watchOnly' : 'enforce',
        timing: timing.timing,
      },
      {
        onSuccess: () => {
          setDone(watchFirst ? 'watching' : 'blocked')
        },
      },
    )
  }

  if (done !== null) {
    const undone = undo.isSuccess
    return (
      <>
        <DialogHeader>
          <DialogTitle>{undone ? 'Undone' : 'Done'}</DialogTitle>
          <DialogDescription>
            {undone
              ? `The rule for ${title} is gone again.`
              : done === 'blocked'
                ? `${title} is blocked on this PC. You can change or remove the rule on the Blocking page.`
                : `SpiderRed now watches ${title}. Nothing is blocked yet. Switch the rule to blocking on the Blocking page when you are sure.`}
          </DialogDescription>
        </DialogHeader>
        {undo.isError ? (
          <p role="alert" className="text-sm text-destructive">
            {undo.error.message}
          </p>
        ) : null}
        <DialogFooter>
          {undone ? null : (
            <Button
              type="button"
              variant="ghost"
              disabled={undo.isPending || status.data?.lastChangeId == null}
              onClick={() => {
                if (status.data?.lastChangeId != null) undo.mutate(status.data.lastChangeId)
              }}
            >
              Undo
            </Button>
          )}
          <Button type="button" onClick={onClose}>
            Close
          </Button>
        </DialogFooter>
      </>
    )
  }

  return (
    <form onSubmit={handleSubmit} className="space-y-4">
      <DialogHeader>
        <DialogTitle>Block {title}?</DialogTitle>
        <DialogDescription>
          While it is blocked, this program cannot use the network on this PC. Other devices are not
          affected. You can undo this at any time.
        </DialogDescription>
      </DialogHeader>

      {refused && preview.error instanceof ApiError ? (
        <Alert variant="destructive">
          <AlertTitle>SpiderRed will not block this</AlertTitle>
          <AlertDescription>{preview.error.message}</AlertDescription>
        </Alert>
      ) : (
        <>
          <p role="status" className="text-sm text-muted-foreground">
            {preview.isSuccess
              ? previewSentence(preview.data)
              : preview.isError
                ? 'We could not look at last week.'
                : 'Looking at the last week…'}
          </p>

          <div className="flex items-start gap-3">
            <Switch
              id="block-watch-first"
              checked={watchFirst}
              onCheckedChange={setWatchFirst}
              disabled={!canChange}
            />
            <div className="space-y-1">
              <Label htmlFor="block-watch-first">Watch first</Label>
              <p className="text-sm text-muted-foreground">
                Add the rule without blocking anything. Switch it to blocking later, when you are
                sure.
              </p>
            </div>
          </div>

          <TimingFields value={draft} onChange={setDraft} disabled={!canChange} />
        </>
      )}

      {status.isSuccess && !canChange ? <ReadOnlyNote status={status.data} /> : null}
      {mistake ? (
        <p role="alert" className="text-sm text-destructive">
          {mistake}
        </p>
      ) : null}
      {create.isError ? (
        <p role="alert" className="text-sm text-destructive">
          {create.error.message}
        </p>
      ) : null}

      <DialogFooter>
        <Button type="button" variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" disabled={!canChange || refused || create.isPending}>
          {watchFirst ? 'Add the rule' : 'Block it'}
        </Button>
      </DialogFooter>
    </form>
  )
}

import { useId } from 'react'

import { ApiError, PROBLEM } from '@/api/client'
import type { RulePreview } from '@/api/generated/RulePreview'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { formatBytes, plural } from '@/lib/format'

import { RuleDialog, RuleFormFooter, RuleFormMessages, WatchFirstSwitch } from './rule-form'
import { RuleDone } from './rule-done'
import { TimingFields } from './timing-fields'
import { useProgramPreview } from './use-blocking'
import { useRuleForm } from './use-rule-form'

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
  return (
    <RuleDialog label="Block…" ariaLabel={`Block ${title}`}>
      {(close) => <BlockForm program={program} title={title} onClose={close} />}
    </RuleDialog>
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
  const id = useId()
  const form = useRuleForm()
  const preview = useProgramPreview(program, true)
  const refused = preview.error instanceof ApiError && preview.error.type === PROBLEM.protected

  if (form.done !== null) {
    return (
      <RuleDone
        message={
          form.done.kind === 'blocked'
            ? `${title} is blocked on this PC. You can change or remove the rule on the Blocking page.`
            : `SpiderRed now watches ${title}. Nothing is blocked yet. Switch the rule to blocking on the Blocking page when you are sure.`
        }
        undoneMessage={`The rule for ${title} is gone again.`}
        changeId={form.done.changeId}
        onClose={onClose}
      />
    )
  }

  return (
    <form
      onSubmit={(event) => {
        form.submit(event, { subject: { kind: 'program', program }, action: 'block' })
      }}
      className="space-y-4"
    >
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

          <WatchFirstSwitch
            id={`${id}-watch`}
            checked={form.watchFirst}
            onChange={form.setWatchFirst}
            disabled={!form.canChange}
          >
            Add the rule without blocking anything. Switch it to blocking later, when you are sure.
          </WatchFirstSwitch>

          <TimingFields value={form.draft} onChange={form.setDraft} disabled={!form.canChange} />
        </>
      )}

      <RuleFormMessages
        status={form.status.data}
        canChange={form.canChange}
        mistake={form.mistake}
        saveError={form.create.isError ? form.create.error.message : null}
      />
      <RuleFormFooter
        disabled={!form.canChange || refused || form.create.isPending}
        submitLabel={form.watchFirst ? 'Add the rule' : 'Block it'}
        onClose={onClose}
      />
    </form>
  )
}

import { Button } from '@/components/ui/button'
import { DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'

import { useUndoChange } from './use-blocking'

/**
 * What a rule dialog shows after the rule was made: what it does, and Undo for the change that
 * made it. `changeId` is the id of that change, read when the rule was made, so a change that
 * somebody else makes later is never undone by mistake.
 */
export function RuleDone({
  message,
  undoneMessage,
  changeId,
  onClose,
}: {
  message: string
  undoneMessage: string
  changeId: number | null
  onClose: () => void
}) {
  const undo = useUndoChange()
  const undone = undo.isSuccess

  return (
    <>
      <DialogHeader>
        <DialogTitle>{undone ? 'Undone' : 'Done'}</DialogTitle>
        <DialogDescription>{undone ? undoneMessage : message}</DialogDescription>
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
            disabled={undo.isPending || changeId === null}
            onClick={() => {
              if (changeId !== null) undo.mutate(changeId)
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

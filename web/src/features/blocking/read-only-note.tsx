import type { BlockingStatus } from '@/api/generated/BlockingStatus'

/** Says why changes are not possible: the helper is not running, or the account is not an administrator. */
export function ReadOnlyNote({ status }: { status: BlockingStatus }) {
  return (
    <p role="note" className="text-sm text-muted-foreground">
      {status.state === 'needsService'
        ? "Blocking needs SpiderRed's background helper, and it is not running right now. You can look at everything, but not change it."
        : 'Only a Windows administrator can change what is blocked. You can look at everything.'}
    </p>
  )
}

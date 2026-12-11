import type { UseQueryResult } from '@tanstack/react-query'
import type { ReactNode } from 'react'

import { Button } from './button'
import { Icon } from './icon'
import { Notice } from './messages'

/** Placeholder rows shown while data loads. */
export function LoadingRows({ count = 3 }: { count?: number }) {
  return (
    <div role="status" aria-label="Loading" className="space-y-3">
      {Array.from({ length: count }, (_, index) => (
        <div key={index} className="h-16 w-full animate-pulse rounded-2xl bg-surface2" />
      ))}
    </div>
  )
}

/** Friendly error box with a retry button. */
export function ErrorState({ message, onRetry }: { message: string; onRetry?: () => void }) {
  return (
    <Notice tone="warn" role="alert" title="We could not load this">
      <p>{message}</p>
      {onRetry ? (
        <Button size="sm" className="mt-2.5" onClick={onRetry}>
          Try again
        </Button>
      ) : null}
    </Notice>
  )
}

/** Shows loading and error states for one query, and the content when it has an answer. */
export function Query<T>({
  result,
  children,
}: {
  result: UseQueryResult<T>
  children: (data: T) => ReactNode
}) {
  if (result.isPending) return <LoadingRows count={1} />
  if (result.isError) {
    return <ErrorState message={result.error.message} onRetry={() => void result.refetch()} />
  }
  return <>{children(result.data)}</>
}

/** Shown when a list has nothing to show. */
export function EmptyState({
  title,
  children,
  action,
}: {
  title: string
  children?: ReactNode
  action?: ReactNode
}) {
  return (
    <div className="flex flex-col items-center gap-1 rounded-2xl border border-dashed border-border2 px-6 py-9 text-center">
      <Icon name="sparkle" size={22} className="mb-1 text-muted-foreground" />
      <p className="font-semibold">{title}</p>
      {children ? <p className="max-w-md text-sm text-muted-foreground">{children}</p> : null}
      {action ? <div className="mt-2">{action}</div> : null}
    </div>
  )
}

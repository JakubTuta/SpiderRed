import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import { Button } from '@/components/kit/button'
import { EmptyState, Query } from '@/components/kit/states'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { formatDateTime } from '@/lib/format'

import { useChanges, useUndoChange } from './use-blocking'

/** The latest changes to rules and lists. Only the newest one can be undone. */
export function ChangesCard({ status }: { status: BlockingStatus }) {
  const changes = useChanges()
  const undo = useUndoChange()
  const canChange = status.canChange && status.state !== 'needsService'

  return (
    <Section aria-label="Recent changes" className="gap-3 px-0">
      <div className="px-7">
        <SectionHeader title="Recent changes" hint="Only the newest change can be undone.">
          <Query result={changes}>
            {(items) => {
              const newest = items[0]
              if (!newest?.canUndo) return null
              return (
                <Button
                  size="sm"
                  icon="undo"
                  disabled={!canChange || undo.isPending}
                  onClick={() => {
                    undo.mutate(newest.id)
                  }}
                >
                  Undo the newest
                </Button>
              )
            }}
          </Query>
        </SectionHeader>
        {undo.isError ? (
          <p role="alert" className="mt-2 text-sm font-medium text-warn">
            {undo.error.message}
          </p>
        ) : null}
      </div>
      <Query result={changes}>
        {(items) =>
          items.length === 0 ? (
            <div className="px-7">
              <EmptyState title="Nothing has changed yet">
                Every change to a rule shows up here, and the newest one can be undone.
              </EmptyState>
            </div>
          ) : (
            <ul aria-label="Changes" className="divide-y divide-line">
              {items.map((change) => (
                <li
                  key={change.id}
                  className="flex flex-wrap items-baseline justify-between gap-x-4 px-7 py-3 text-[15px]"
                >
                  <span>{change.text}</span>
                  <span className="text-sm text-muted-foreground">{formatDateTime(change.at)}</span>
                </li>
              ))}
            </ul>
          )
        }
      </Query>
    </Section>
  )
}

import { EmptyState, ErrorState, LoadingRows } from '@/components/layout/state-views'
import { Card, CardContent } from '@/components/ui/card'
import { plural } from '@/lib/format'

import { groupByProgram, type ProgramActivity } from './group-connections'
import { useConnections } from './use-connections'

/** Programs on this PC that are using the network right now. */
export function ActivityList() {
  const connections = useConnections()

  return (
    <section aria-labelledby="activity-heading" className="space-y-4">
      <div>
        <h2 id="activity-heading" className="text-2xl font-semibold tracking-tight">
          Programs using the network now
        </h2>
        <p className="text-sm text-muted-foreground">
          Only programs on this PC are shown. Some Windows programs are protected, so we cannot
          always tell their name.
        </p>
      </div>

      {connections.isPending ? <LoadingRows /> : null}
      {connections.isError ? (
        <ErrorState
          message={connections.error.message}
          onRetry={() => void connections.refetch()}
        />
      ) : null}
      {connections.isSuccess && connections.data.length === 0 ? (
        <EmptyState title="Nothing is using the network right now">
          Open a web page and it will show up here.
        </EmptyState>
      ) : null}
      {connections.isSuccess && connections.data.length > 0 ? (
        <ul className="space-y-3">
          {groupByProgram(connections.data).map((activity) => (
            <li key={activity.program}>
              <ProgramCard activity={activity} />
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  )
}

function ProgramCard({ activity }: { activity: ProgramActivity }) {
  return (
    <Card>
      <CardContent className="space-y-1">
        <div className="flex items-baseline justify-between gap-3">
          <h3 className="font-medium">{activity.program}</h3>
          <span className="text-sm text-muted-foreground">
            {plural(activity.connectionCount, 'connection')}
          </span>
        </div>
        <p className="text-sm text-muted-foreground">
          Talking to: {activity.peers.map((peer) => `${peer.name} (${peer.count})`).join(', ')}
        </p>
      </CardContent>
    </Card>
  )
}

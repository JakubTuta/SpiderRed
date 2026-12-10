import { useId, useState } from 'react'

import type { ProgramTraffic } from '@/api/generated/ProgramTraffic'
import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { Rule } from '@/api/generated/Rule'
import { EmptyState, ErrorState, LoadingRows } from '@/components/layout/state-views'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { AboutPopover } from '@/features/directory/about-popover'
import { BlockProgramDialog } from '@/features/blocking/block-program-dialog'
import { isBlockable } from '@/features/blocking/blockable'
import { ruleIsBlocking, ruleStateText } from '@/features/blocking/rule-text'
import { useBlocking, useRules } from '@/features/blocking/use-blocking'
import { displayTitle, showsOriginalName } from '@/features/directory/about-text'
import { formatRate, plural } from '@/lib/format'

import {
  groupByProgram,
  matchesSearch,
  type ProgramActivity,
  sortBusiestFirst,
} from './group-connections'
import { useConnections } from './use-connections'
import { useTraffic } from './use-traffic'

/** Programs on this PC that are using the network right now. */
export function ActivityList() {
  const connections = useConnections()
  const traffic = useTraffic()
  const rules = useRules()
  const blocking = useBlocking()
  const speedsKnown = traffic.isSuccess && traffic.data.available
  const speeds = new Map(traffic.data?.items.map((item) => [item.program, item]))
  const [search, setSearch] = useState('')
  const programs = sortBusiestFirst(
    groupByProgram(connections.data?.items ?? [], connections.data?.about),
    speeds,
  )
  const shown = programs.filter((activity) => matchesSearch(activity, search))
  // The rules of programs, by the name this list shows.
  const ruleOf = new Map<string, Rule>()
  for (const rule of rules.data ?? []) {
    if (rule.subject.kind === 'program') ruleOf.set(rule.subject.program, rule)
  }

  return (
    <section aria-labelledby="activity-heading" className="space-y-4">
      <div>
        <h3 id="activity-heading" className="text-lg font-semibold">
          Programs using the network now
        </h3>
        <p className="text-sm text-muted-foreground">
          Only programs on this PC are shown. Some Windows programs are protected, so we cannot
          always tell their name.
        </p>
        {connections.data?.items.some((connection) => connection.remoteKind === 'website') ? (
          <p className="mt-1 text-sm text-muted-foreground">
            Website names are a guess. SpiderRed learns them from the lookups your programs make, so
            a name can be wrong or missing.
          </p>
        ) : null}
        {traffic.isSuccess && !traffic.data.available ? (
          <p className="mt-1 text-sm text-muted-foreground">
            To see how fast each program goes, SpiderRed&apos;s background helper has to be running.
            It is not running right now, so only the connections are shown.
          </p>
        ) : null}
      </div>

      {connections.isPending ? <LoadingRows /> : null}
      {connections.isError ? (
        <ErrorState
          message={connections.error.message}
          onRetry={() => void connections.refetch()}
        />
      ) : null}
      {connections.isSuccess && connections.data.items.length === 0 ? (
        <EmptyState title="Nothing is using the network right now">
          Open a web page and it will show up here.
        </EmptyState>
      ) : null}
      {connections.isSuccess && connections.data.items.length > 0 ? (
        <>
          <div className="flex flex-wrap items-center justify-between gap-3">
            <Input
              type="search"
              aria-label="Search programs"
              placeholder="Search programs and websites"
              className="max-w-xs"
              value={search}
              onChange={(event) => {
                setSearch(event.target.value)
              }}
            />
            {speedsKnown ? <TotalSpeed speeds={traffic.data.items} /> : null}
          </div>
          {shown.length === 0 ? (
            <EmptyState title={`No program matches “${search.trim()}”`}>
              Try a shorter word, or clear the search.
            </EmptyState>
          ) : (
            <ul className="space-y-3">
              {shown.map((activity) => (
                <li key={activity.program}>
                  <ProgramCard
                    activity={activity}
                    speed={speeds.get(activity.program)}
                    speedsKnown={speedsKnown}
                    rule={ruleOf.get(activity.program.toLowerCase())}
                    blocking={blocking.data}
                  />
                </li>
              ))}
            </ul>
          )}
        </>
      ) : null}
    </section>
  )
}

function ProgramCard({
  activity,
  speed,
  speedsKnown,
  rule,
  blocking,
}: {
  activity: ProgramActivity
  speed: ProgramTraffic | undefined
  speedsKnown: boolean
  rule: Rule | undefined
  blocking: BlockingStatus | undefined
}) {
  const peersId = useId()
  const title = displayTitle(activity.program, activity.about)
  return (
    <Card>
      <CardContent className="space-y-1">
        <div className="flex items-baseline justify-between gap-3">
          <div className="flex min-w-0 flex-wrap items-baseline gap-x-2">
            <h3 className="font-medium">{title}</h3>
            {showsOriginalName(activity.program, activity.about) ? (
              <span className="text-sm text-muted-foreground">{activity.program}</span>
            ) : null}
            {activity.about ? (
              <AboutPopover name={activity.program} about={activity.about} kind="program" />
            ) : null}
          </div>
          <div className="flex shrink-0 items-center gap-2">
            <span className="text-sm text-muted-foreground">
              {plural(activity.connectionCount, 'connection')}
            </span>
            {rule ? (
              <Badge variant={ruleIsBlocking(rule, blocking) ? 'default' : 'secondary'}>
                {ruleStateText(rule, blocking)}
              </Badge>
            ) : isBlockable(activity.program) ? (
              <BlockProgramDialog program={activity.program} title={title} />
            ) : null}
          </div>
        </div>
        <p id={peersId} className="text-sm text-muted-foreground">
          Talking to:
        </p>
        <ul aria-labelledby={peersId} className="flex flex-wrap gap-x-4 gap-y-1 text-sm">
          {activity.peers.map((peer) => (
            <li key={`${peer.kind}:${peer.name}`} className="flex items-center gap-1">
              <span className="break-all">{peer.name}</span>{' '}
              <span className="text-muted-foreground">({peer.count})</span>
              {peer.about ? (
                <AboutPopover name={peer.name} about={peer.about} kind="website" />
              ) : null}
            </li>
          ))}
        </ul>
        {speedsKnown ? <Speed speed={speed} /> : null}
      </CardContent>
    </Card>
  )
}

/** Everything this PC moves right now, with the busiest programs listed first below it. */
function TotalSpeed({ speeds }: { speeds: ProgramTraffic[] }) {
  const download = speeds.reduce((total, item) => total + item.downloadBytesPerSec, 0)
  const upload = speeds.reduce((total, item) => total + item.uploadBytesPerSec, 0)
  return (
    <p className="text-sm">
      This PC now: downloading {formatRate(download)}, uploading {formatRate(upload)}.
    </p>
  )
}

function Speed({ speed }: { speed: ProgramTraffic | undefined }) {
  if (speed === undefined) {
    return <p className="text-sm text-muted-foreground">No data is moving right now.</p>
  }
  return (
    <p className="text-sm">
      <span className="font-medium">Downloading {formatRate(speed.downloadBytesPerSec)}</span>
      <span className="text-muted-foreground"> · </span>
      <span className="font-medium">Uploading {formatRate(speed.uploadBytesPerSec)}</span>
    </p>
  )
}

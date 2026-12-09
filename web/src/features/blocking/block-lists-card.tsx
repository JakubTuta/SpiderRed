import { canDownloadLists } from '@/api/block-lists'
import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { BlockList } from '@/api/generated/BlockList'
import type { BlockListProblem } from '@/api/generated/BlockListProblem'
import { HelpTip } from '@/components/layout/help-tip'
import { Query } from '@/components/layout/state-views'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Switch } from '@/components/ui/switch'
import { useLookupSensor } from '@/features/lookups/use-lookups'
import { timeAgo } from '@/lib/format'

import { licenseText, listBadge, listCopyText, listHitsText } from './list-text'
import {
  useBlockListRefresh,
  useBlockLists,
  useUpdateBlockList,
  useUpdateListsNow,
} from './use-block-lists'

/** Lists of websites that show ads or follow people around, to switch on one by one (ADR-033). */
export function BlockListsCard({ status }: { status: BlockingStatus }) {
  const lists = useBlockLists()
  const sensor = useLookupSensor()
  const refresh = useBlockListRefresh()
  const updateNow = useUpdateListsNow()
  const canChange = status.canChange && status.state !== 'needsService'
  const downloads = canDownloadLists()
  const nameServerOff = sensor.isSuccess && sensor.data.state === 'off'
  const working = (refresh.data?.working ?? false) || updateNow.isPending
  const problems = refresh.data?.problems ?? []
  const generalProblems = problems.filter((problem) => problem.id === null)
  const lastLooked = refresh.data?.lastLookedAt ?? null

  return (
    <Card>
      <CardHeader className="flex flex-row items-start justify-between gap-2">
        <div className="space-y-1">
          <CardTitle className="flex items-center gap-1">
            Block lists
            <HelpTip label="What is a block list?">
              A block list is a long list of website names that show ads or follow people around.
              When a device asks this PC for one of them, SpiderRed says the website does not exist.
              A list belongs to the people who make it. SpiderRed does not include any list. It
              downloads the lists you switch on, to this PC only.
            </HelpTip>
          </CardTitle>
          <p className="text-sm text-muted-foreground">
            Switch a list on to stop many websites at once. You can watch a list first. It then
            counts what it would block and blocks nothing.
          </p>
        </div>
        {downloads ? (
          <Button
            variant="outline"
            size="sm"
            disabled={!canChange || working || !(lists.data?.some((list) => list.enabled) ?? false)}
            onClick={() => {
              updateNow.mutate()
            }}
          >
            {working ? 'Updating…' : 'Update now'}
          </Button>
        ) : null}
      </CardHeader>
      <CardContent className="space-y-3">
        {!downloads ? (
          <p role="note" className="text-sm text-muted-foreground">
            Lists are downloaded by the SpiderRed app. Open the app on this PC to get them.
          </p>
        ) : null}
        {nameServerOff ? (
          <p role="note" className="text-sm text-muted-foreground">
            The home name server is off, so a list does nothing yet. Switch it on in Settings.
          </p>
        ) : null}
        {generalProblems.map((problem) => (
          <p
            key={`${problem.id ?? 'all'}:${problem.message}`}
            role="alert"
            className="text-sm text-destructive"
          >
            {problem.message}
          </p>
        ))}
        <Query result={lists}>
          {(items) => (
            <ul aria-label="Block lists" className="divide-y">
              {items.map((list) => (
                <li key={list.id}>
                  <ListRow
                    list={list}
                    canChange={canChange}
                    problem={problems.find((problem) => problem.id === list.id) ?? null}
                  />
                </li>
              ))}
            </ul>
          )}
        </Query>
        {downloads && lastLooked !== null ? (
          <p className="text-xs text-muted-foreground">
            The app last looked for new copies {timeAgo(lastLooked)}. It looks again every few
            hours, and downloads a list when its copy is a week old.
          </p>
        ) : null}
      </CardContent>
    </Card>
  )
}

function ListRow({
  list,
  canChange,
  problem,
}: {
  list: BlockList
  canChange: boolean
  problem: BlockListProblem | null
}) {
  const update = useUpdateBlockList()
  const hits = listHitsText(list)

  return (
    <div className="space-y-2 py-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0">
          <h3 className="font-medium">{list.title}</h3>
          <p className="text-sm text-muted-foreground">{list.description}</p>
          <p className="text-sm text-muted-foreground">{listCopyText(list)}</p>
          {hits === '' ? null : <p className="text-sm text-muted-foreground">{hits}</p>}
          <p className="text-xs text-muted-foreground">{licenseText(list)}</p>
          <p className="text-xs break-all text-muted-foreground">
            More about the list: {list.homepage}
          </p>
        </div>
        <Badge variant={list.enabled && !list.watchOnly ? 'default' : 'secondary'}>
          {listBadge(list)}
        </Badge>
      </div>
      <div className="flex flex-wrap items-center gap-3">
        <div className="flex items-center gap-2">
          <Switch
            checked={list.enabled}
            disabled={!canChange || update.isPending}
            aria-label={`${list.title} is on`}
            onCheckedChange={(enabled) => {
              update.mutate({ id: list.id, change: { enabled } })
            }}
          />
          <span className="text-sm">{list.enabled ? 'On' : 'Off'}</span>
        </div>
        {list.enabled ? (
          <Button
            variant="outline"
            size="sm"
            disabled={!canChange || update.isPending}
            onClick={() => {
              update.mutate({ id: list.id, change: { watchOnly: !list.watchOnly } })
            }}
          >
            {list.watchOnly ? `Start blocking with ${list.title}` : `Only watch ${list.title}`}
          </Button>
        ) : null}
      </div>
      {problem ? (
        <p role="alert" className="text-sm text-destructive">
          {problem.message}
        </p>
      ) : null}
      {update.isError ? (
        <p role="alert" className="text-sm text-destructive">
          {update.error.message}
        </p>
      ) : null}
    </div>
  )
}

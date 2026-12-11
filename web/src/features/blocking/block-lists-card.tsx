import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { BlockList } from '@/api/generated/BlockList'
import type { BlockListProblem } from '@/api/generated/BlockListProblem'
import { Button } from '@/components/kit/button'
import { OnOffSwitch, Segmented } from '@/components/kit/controls'
import { HelpTip } from '@/components/kit/help-tip'
import { Notice } from '@/components/kit/messages'
import { Query } from '@/components/kit/states'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { useLookupSensor } from '@/features/lookups/use-lookups'
import { formatDateTime } from '@/lib/format'

import { licenseText, listCopyText, listHitsText } from './list-text'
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
  const nameServerOff = sensor.isSuccess && sensor.data.state === 'off'
  const working = (refresh.data?.working ?? false) || updateNow.isPending
  const problems = refresh.data?.problems ?? []
  const generalProblems = problems.filter((problem) => problem.id === null)
  const lastLooked = refresh.data?.lastLookedAt ?? null

  return (
    <Section aria-label="Block lists" className="gap-3 px-0">
      <div className="px-7">
        <SectionHeader
          title={
            <span className="inline-flex items-center gap-2">
              Block lists
              <HelpTip label="What is a block list?">
                A block list is a long list of website names that show ads or follow people around.
                When a device asks this PC for one of them, SpiderRed says the website does not
                exist. A list belongs to the people who make it. SpiderRed does not include any
                list. It downloads the lists you switch on, to this PC only.
              </HelpTip>
            </span>
          }
          hint={
            lastLooked === null
              ? 'Switch a list on to stop many websites at once. You can watch a list first.'
              : `Last looked for new copies ${formatDateTime(lastLooked)}. It looks again every few hours.`
          }
        >
          <Button
            icon="refresh"
            disabled={!canChange || working || !(lists.data?.some((list) => list.enabled) ?? false)}
            onClick={() => {
              updateNow.mutate()
            }}
          >
            {working ? 'Updating…' : 'Update now'}
          </Button>
        </SectionHeader>
      </div>
      <div className="flex flex-col gap-3">
        {nameServerOff ? (
          <div className="px-7">
            <Notice tone="warn">
              The home name server is off, so a list does nothing yet. Switch it on under Home name
              server.
            </Notice>
          </div>
        ) : null}
        {generalProblems.map((problem) => (
          <p
            key={`${problem.id ?? 'all'}:${problem.message}`}
            role="alert"
            className="px-7 text-sm font-medium text-warn"
          >
            {problem.message}
          </p>
        ))}
        <Query result={lists}>
          {(items) => (
            <ul aria-label="Block lists" className="divide-y divide-line">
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
      </div>
    </Section>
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
    <div className="flex flex-wrap items-start gap-x-6 gap-y-3 px-7 py-[18px]">
      <div className="min-w-[280px] flex-1">
        <h3 className="font-semibold">{list.title}</h3>
        <p className="mt-0.5 text-sm text-text2">{list.description}</p>
        <p className="mt-0.5 text-sm text-muted-foreground">
          {listCopyText(list)}
          {hits === '' ? '' : ` ${hits}`}
        </p>
        <p className="mt-0.5 text-sm text-muted-foreground">{licenseText(list)}</p>
        <p className="text-xs break-all text-muted-foreground">
          More about the list: {list.homepage}
        </p>
        {problem ? (
          <p role="alert" className="mt-1 text-sm font-medium text-warn">
            {problem.message}
          </p>
        ) : null}
        {update.isError ? (
          <p role="alert" className="mt-1 text-sm font-medium text-warn">
            {update.error.message}
          </p>
        ) : null}
      </div>
      <div className="flex items-center gap-4">
        <Segmented
          label={`How ${list.title} works`}
          value={list.watchOnly ? 'watch' : 'act'}
          options={[
            { value: 'act', label: 'Acting', ariaLabel: `Block with ${list.title}` },
            { value: 'watch', label: 'Only watching', ariaLabel: `Only watch ${list.title}` },
          ]}
          onChange={(next) => {
            if (!canChange || update.isPending) return
            update.mutate({ id: list.id, change: { watchOnly: next === 'watch' } })
          }}
        />
        <OnOffSwitch
          checked={list.enabled}
          label={`${list.title} is on`}
          disabled={!canChange || update.isPending}
          onCheckedChange={(enabled) => {
            update.mutate({ id: list.id, change: { enabled } })
          }}
        />
      </div>
    </div>
  )
}

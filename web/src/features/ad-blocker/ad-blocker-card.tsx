import { useId, useState } from 'react'

import type { BlockedStats } from '@/api/generated/BlockedStats'
import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { HistoryRange } from '@/api/generated/HistoryRange'
import { HelpTip } from '@/components/layout/help-tip'
import { Query } from '@/components/layout/state-views'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { useBlockLists } from '@/features/blocking/use-block-lists'
import { AboutPopover } from '@/features/directory/about-popover'
import { AlsoCounts } from '@/features/directory/also-counts'
import { displayTitle, showsOriginalName } from '@/features/directory/about-text'
import { availableRanges, fitRange, parseRange, rangePhrase } from '@/features/history/ranges'
import { useLookupSensor } from '@/features/lookups/use-lookups'
import { useSettings } from '@/features/settings/use-settings'
import { plural } from '@/lib/format'

import { AD_LIST_ID, adBlockerView, shareText } from './ad-blocker-text'
import { useAdBlockerSwitch, useBlockedStats } from './use-ad-blocker'
import { WhyBlocked } from './why-blocked'

/**
 * One switch that blocks ads and trackers for every device that asks this PC for names (ADR-045):
 * it turns on the home name server and the list of ads and trackers. Under it: how much was
 * blocked, what was blocked most, and a way to see why a website is blocked.
 */
export function AdBlockerCard({ status }: { status: BlockingStatus }) {
  const settings = useSettings()
  const lists = useBlockLists()

  return (
    <Card>
      <Query result={settings}>
        {(saved) => (
          <Query result={lists}>
            {(all) => (
              <Panel
                status={status}
                nameServerOn={saved.dnsSensor}
                historyDays={saved.historyDays}
                list={all.find((list) => list.id === AD_LIST_ID)}
              />
            )}
          </Query>
        )}
      </Query>
    </Card>
  )
}

function Panel({
  status,
  nameServerOn,
  historyDays,
  list,
}: {
  status: BlockingStatus
  nameServerOn: boolean
  historyDays: number
  list: Parameters<typeof adBlockerView>[2]
}) {
  const switchId = useId()
  const sensor = useLookupSensor()
  const toggle = useAdBlockerSwitch()
  const canChange = status.canChange && status.state !== 'needsService'
  const view = adBlockerView(sensor.data, nameServerOn, list)
  // While a change is being saved, show the new choice right away.
  const checked = toggle.isPending ? toggle.variables.on : view.on
  const coverage = sensor.data?.coverage
  const notAsking =
    view.on && sensor.data?.state === 'running' && coverage && coverage.devicesOnline > 0
      ? coverage.devicesOnline - coverage.using.length
      : 0

  return (
    <>
      <CardHeader>
        <div className="flex items-center justify-between gap-4">
          <CardTitle className="flex items-center gap-2">
            <Label htmlFor={switchId} className="text-base">
              Block ads for the whole home
            </Label>
            <HelpTip label="How does the ad blocker work?">
              Devices at home ask this PC for website names. SpiderRed says "no such website" for
              the names of ads and trackers, so they never load. It works for every device that asks
              this PC, with nothing installed on them.
            </HelpTip>
          </CardTitle>
          <Switch
            id={switchId}
            checked={checked}
            disabled={!canChange || toggle.isPending || list === undefined}
            onCheckedChange={(on) => {
              toggle.mutate({ on, nameServerOn })
            }}
          />
        </div>
        <p className="text-sm text-muted-foreground">
          Uses a list of websites that show ads or follow people around. You can undo it at any
          time.
        </p>
      </CardHeader>
      <CardContent className="space-y-4">
        <p role="status" className="text-sm font-medium">
          {view.sentence}
        </p>
        {toggle.isError ? (
          <Alert variant="destructive">
            <AlertTitle>We could not change this</AlertTitle>
            <AlertDescription>{toggle.error.message}</AlertDescription>
          </Alert>
        ) : null}
        {!canChange ? (
          <p role="note" className="text-sm text-muted-foreground">
            {status.state === 'needsService'
              ? "Blocking needs SpiderRed's background helper, and it is not running right now."
              : 'Only a Windows administrator can switch this. You can look at everything.'}
          </p>
        ) : null}
        {notAsking > 0 ? (
          <p className="text-sm">
            {coverage?.using.length ?? 0} of {coverage?.devicesOnline ?? 0} online devices ask this
            PC. The other {notAsking === 1 ? 'one still shows' : `${notAsking} still show`} ads. Set
            up the home name server below to include them.
          </p>
        ) : null}
        {view.on ? <Stats historyDays={historyDays} /> : null}
        <WhyBlocked status={status} />
        <Limits />
      </CardContent>
    </>
  )
}

function Stats({ historyDays }: { historyDays: number }) {
  const [wanted, setWanted] = useState<HistoryRange>('day')
  const range = fitRange(wanted, historyDays)
  const stats = useBlockedStats(range, true)
  // Names are kept by the hour and the day, so there is no range of minutes. A year of them is
  // more than this card needs.
  const choices = availableRanges(historyDays).filter(
    (choice) => choice.value !== 'hour' && choice.value !== 'year',
  )

  return (
    <div className="space-y-3 border-t pt-4">
      <ToggleGroup
        type="single"
        variant="outline"
        value={range}
        aria-label="How far back to count blocked lookups"
        onValueChange={(value) => {
          // Clicking the choice that is already picked sends an empty value. Keep the choice.
          if (value !== '') setWanted(parseRange(value))
        }}
      >
        {choices.map((choice) => (
          <ToggleGroupItem key={choice.value} value={choice.value}>
            {choice.label}
          </ToggleGroupItem>
        ))}
      </ToggleGroup>
      <Query result={stats}>{(found) => <StatsText stats={found} range={range} />}</Query>
    </div>
  )
}

function StatsText({ stats, range }: { stats: BlockedStats; range: HistoryRange }) {
  if (stats.totalLookups === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        No lookups were counted {rangePhrase(range)} yet. They show up here a minute after a device
        asks.
      </p>
    )
  }
  return (
    <div className="space-y-3">
      <p className="text-sm">
        <span className="text-lg font-semibold tabular-nums">
          {plural(stats.blockedLookups, 'lookup')}
        </span>{' '}
        blocked {rangePhrase(range)}. That is {shareText(stats.blockedLookups, stats.totalLookups)}{' '}
        of all {stats.totalLookups} lookups.
      </p>
      {stats.items.length > 0 ? (
        <div className="space-y-1">
          <p className="text-sm font-medium">Blocked most</p>
          <ol aria-label="Websites blocked most" className="space-y-1">
            {stats.items.map((item) => (
              <li key={item.name} className="text-sm">
                <div className="flex items-baseline justify-between gap-3">
                  <span className="flex min-w-0 flex-wrap items-baseline gap-x-2">
                    <span className="font-medium break-all">
                      {displayTitle(item.name, item.about)}
                    </span>
                    {showsOriginalName(item.name, item.about) ? (
                      <span className="break-all text-muted-foreground">{item.name}</span>
                    ) : null}
                    {item.about ? (
                      <AboutPopover name={item.name} about={item.about} kind="website" />
                    ) : null}
                  </span>
                  <span className="shrink-0 tabular-nums">
                    blocked {plural(item.blocked, 'time')}
                  </span>
                </div>
                <AlsoCounts names={item.includes} />
              </li>
            ))}
          </ol>
        </div>
      ) : null}
      <p className="text-xs text-muted-foreground">
        SpiderRed keeps how often a name was blocked, not which device asked or when. Delete
        history, under Usage and Past, removes it.
      </p>
    </div>
  )
}

/** What the ad blocker cannot do, and the one thing it asks of a browser. Said plainly, always. */
function Limits() {
  return (
    <div className="space-y-1 border-t pt-4">
      <p className="text-sm font-medium">Good to know</p>
      <ul className="list-disc space-y-1 pl-5 text-sm text-muted-foreground">
        <li>
          It blocks website names, not single ads. An ad that comes from the same website as the
          page stays.
        </li>
        <li>
          A device that uses its own name server, or encrypted lookups, skips it. This PC must stay
          on while devices use it.
        </li>
        <li>
          While it is on, Firefox and iCloud Private Relay are told to keep their private lookups
          off on this network, so the blocker can see them. Other networks are not affected.
        </li>
        <li>
          An app can stop working when one of its ad servers is blocked. Check the website above and
          allow it.
        </li>
      </ul>
    </div>
  )
}

import type { BlockedStats } from '@/api/generated/BlockedStats'
import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import { MiniBars } from '@/components/kit/charts'
import { OnOffSwitch } from '@/components/kit/controls'
import { Disclosure } from '@/components/kit/disclosure'
import { HelpTip } from '@/components/kit/help-tip'
import { AdminLock, Notice, Unavailable } from '@/components/kit/messages'
import { Query } from '@/components/kit/states'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { useBlockLists } from '@/features/blocking/use-block-lists'
import { AboutPopover } from '@/features/directory/about-popover'
import { AlsoCounts } from '@/features/directory/also-counts'
import { displayTitle, showsOriginalName } from '@/features/directory/about-text'
import { fitRange } from '@/features/history/ranges'
import { useLookupSensor } from '@/features/lookups/use-lookups'
import { useSettings } from '@/features/settings/use-settings'
import { plural } from '@/lib/format'

import { AD_LIST_ID, adBlockerView, lastDays, shareText } from './ad-blocker-text'
import { useAdBlockerSwitch, useBlockedStats } from './use-ad-blocker'

/**
 * One switch that blocks ads and trackers for every device that asks this PC for names (ADR-045):
 * it turns on the home name server and the list of ads and trackers. Under it: how much was
 * blocked, a week of it, and how many devices are covered.
 */
export function AdBlockerCard({ status }: { status: BlockingStatus }) {
  const settings = useSettings()
  const lists = useBlockLists()

  return (
    <Section aria-label="Block ads and trackers">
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
    </Section>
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
  const sensor = useLookupSensor()
  const toggle = useAdBlockerSwitch()
  const canChange = status.canChange && status.state !== 'needsService'
  const view = adBlockerView(sensor.data, nameServerOn, list)
  // While a change is being saved, show the new choice right away.
  const checked = toggle.isPending ? toggle.variables.on : view.on
  const coverage = sensor.data?.coverage
  const covered =
    view.on && sensor.data?.state === 'running' && coverage && coverage.devicesOnline > 0
      ? coverage
      : null

  return (
    <>
      <SectionHeader
        title={
          <span className="inline-flex items-center gap-2">
            Block ads and trackers for the whole home
            <HelpTip label="How does the ad blocker work?">
              Devices at home ask this PC for website names. SpiderRed says &quot;no such
              website&quot; for the names of ads and trackers, so they never load. It works for
              every device that asks this PC, with nothing installed on them.
            </HelpTip>
          </span>
        }
        hint="Uses the StevenBlack list. Only devices that ask this PC for website names are covered."
      >
        <OnOffSwitch
          checked={checked}
          showWord
          label="Block ads for the whole home"
          disabled={!canChange || toggle.isPending || list === undefined}
          onCheckedChange={(on) => {
            toggle.mutate({ on, nameServerOn })
          }}
        />
      </SectionHeader>

      <p role="status" className="text-sm font-medium text-text2">
        {view.sentence}
      </p>
      {toggle.isError ? (
        <Notice tone="warn" role="alert" title="We could not change this">
          {toggle.error.message}
        </Notice>
      ) : null}
      {status.state === 'needsService' ? (
        <Unavailable title="Blocking needs the background helper">
          It is not running right now. You can look at everything, but not change it.
        </Unavailable>
      ) : !status.canChange ? (
        <AdminLock />
      ) : null}
      {status.nameRulesWaiting ? (
        <Notice tone="warn" title="Rules are waiting for the home name server">
          It is off, so device, website and list rules stop nothing yet. Switch it on under Home
          name server.
        </Notice>
      ) : null}

      {view.on ? <Stats historyDays={historyDays} covered={covered} /> : null}

      <Disclosure title="Good to know">
        <ul className="list-disc space-y-1.5 pl-5 text-sm text-muted-foreground">
          <li>
            It blocks website names, not single ads. An ad that comes from the same website as the
            page stays.
          </li>
          <li>
            A device that uses its own name server, or encrypted lookups, skips it. This PC must
            stay on while devices use it.
          </li>
          <li>
            While it is on, Firefox and iCloud Private Relay are told to keep their private lookups
            off on this network, so the blocker can see them. Other networks are not affected.
          </li>
          <li>
            An app can stop working when one of its ad servers is blocked. Check the website below
            and allow it.
          </li>
        </ul>
      </Disclosure>
    </>
  )
}

function Stats({
  historyDays,
  covered,
}: {
  historyDays: number
  covered: { devicesOnline: number; using: readonly unknown[] } | null
}) {
  // A month of days, or a week of hours when less is kept. Either is cut into days below.
  const range = fitRange('month', historyDays)
  const stats = useBlockedStats(range, true)
  return <Query result={stats}>{(found) => <StatsBody stats={found} covered={covered} />}</Query>
}

function StatsBody({
  stats,
  covered,
}: {
  stats: BlockedStats
  covered: { devicesOnline: number; using: readonly unknown[] } | null
}) {
  const days = lastDays(stats.buckets, 7)
  const today = days.at(-1)?.blocked ?? 0
  const first = days[0]

  return (
    <div className="flex flex-col gap-4">
      <div className="grid items-end gap-x-8 gap-y-5 md:grid-cols-[auto_minmax(0,1fr)_minmax(0,1fr)]">
        <div>
          <p className="text-[34px] leading-none font-semibold tracking-tight tabular-nums">
            {today.toLocaleString('en-US')}
          </p>
          <p className="mt-1.5 text-sm text-muted-foreground">lookups stopped today</p>
        </div>
        <div>
          <MiniBars
            values={days.map((day) => day.blocked)}
            ariaLabel={`Lookups stopped each day: ${days.map((day) => String(day.blocked)).join(', ')}`}
            height={64}
          />
          <div
            aria-hidden="true"
            className="mt-1.5 flex justify-between text-[13px] text-muted-foreground"
          >
            <span>
              {first === undefined
                ? ''
                : new Date(first.start).toLocaleDateString('en-GB', { weekday: 'short' })}
            </span>
            <span>Today</span>
          </div>
        </div>
        {covered ? (
          <div>
            <p className="text-[34px] leading-none font-semibold tracking-tight tabular-nums">
              {covered.using.length} of {covered.devicesOnline}
            </p>
            <p className="mt-1.5 text-sm text-muted-foreground">
              online devices ask this PC.
              {covered.devicesOnline > covered.using.length
                ? ` The other ${String(covered.devicesOnline - covered.using.length)} ${covered.devicesOnline - covered.using.length === 1 ? 'is' : 'are'} not covered yet.`
                : ''}
            </p>
          </div>
        ) : null}
      </div>
      {stats.totalLookups > 0 ? (
        <p className="text-sm text-text2">
          {plural(stats.blockedLookups, 'lookup')} blocked in the last{' '}
          {stats.range === 'week' ? '7 days' : '30 days'}. That is{' '}
          {shareText(stats.blockedLookups, stats.totalLookups)} of all{' '}
          {stats.totalLookups.toLocaleString('en-US')} lookups.
        </p>
      ) : (
        <p className="text-sm text-muted-foreground">
          No lookups were counted yet. They show up here a minute after a device asks.
        </p>
      )}
      {stats.items.length > 0 ? (
        <Disclosure title="Blocked most">
          <ol aria-label="Websites blocked most" className="flex flex-col gap-2.5">
            {stats.items.map((item) => (
              <li key={item.name} className="text-sm">
                <div className="flex items-baseline justify-between gap-3">
                  <span className="flex min-w-0 flex-wrap items-baseline gap-x-2">
                    <span className="font-semibold break-all">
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
          <p className="mt-3 text-xs text-muted-foreground">
            SpiderRed keeps how often a name was blocked, not which device asked or when.
          </p>
        </Disclosure>
      ) : null}
    </div>
  )
}

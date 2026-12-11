import { TextLink } from '@/components/kit/button'
import { Notice } from '@/components/kit/messages'
import { Query } from '@/components/kit/states'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import {
  DEFAULT_PROGRAM_SORT,
  groupByProgram,
  sortPrograms,
} from '@/features/connections/group-connections'
import { useConnections } from '@/features/connections/use-connections'
import { useTraffic } from '@/features/connections/use-traffic'
import { displayTitle } from '@/features/directory/about-text'
import { TopUsageCard } from '@/features/history/top-usage-card'
import { UsageCard } from '@/features/history/usage-card'
import { useProgramHistory, useUsageHistory } from '@/features/history/use-history'
import { ThisPcSpeedCard } from '@/features/live/live-speed-card'
import { plural } from '@/lib/format'
import { useRateUnit } from '@/lib/use-rate-unit'

/** How many programs the "right now" card lists before it points to the Programs page. */
const PROGRAMS_SHOWN = 5

/** What this PC does on the network: how fast, which programs, and how much data this week. */
export function ThisPcCards() {
  const usage = useUsageHistory('week')
  const programs = useProgramHistory('week')
  return (
    <>
      <ThisPcSpeedCard />
      <ProgramsNow />
      <Query result={usage}>{(history) => <UsageCard history={history} only="pc" />}</Query>
      <Query result={programs}>
        {(list) => (
          <TopUsageCard
            title="Programs that used the most data this week"
            listLabel="Programs that used the most data this week"
            kind="program"
            emptyText="No program use was measured. To count it, SpiderRed's background helper has to be running."
            list={list}
          />
        )}
      </Query>
    </>
  )
}

/** The busiest programs on this PC at this moment. */
function ProgramsNow() {
  const connections = useConnections()
  const traffic = useTraffic()
  const { rate } = useRateUnit()
  const speedsKnown = traffic.isSuccess && traffic.data.available
  const speeds = new Map(traffic.data?.items.map((item) => [item.program, item]))

  return (
    <Section aria-label="Programs using the network now">
      <SectionHeader
        title="Programs using the network now"
        hint="The busiest programs on this PC, right now."
      />
      <Query result={connections}>
        {(list) => {
          const all = sortPrograms(
            groupByProgram(list.items, list.about),
            speeds,
            DEFAULT_PROGRAM_SORT,
          )
          if (all.length === 0) {
            return (
              <p className="text-sm text-muted-foreground">
                Nothing is using the network right now.
              </p>
            )
          }
          return (
            <>
              {traffic.isSuccess && !traffic.data.available ? (
                <Notice tone="neutral">
                  Speeds need SpiderRed&apos;s background helper. It is not running, so only the
                  number of open lines is shown.
                </Notice>
              ) : null}
              <ul aria-label="Busiest programs" className="flex flex-col divide-y divide-line">
                {all.slice(0, PROGRAMS_SHOWN).map((activity) => {
                  const speed = speeds.get(activity.program)
                  return (
                    <li
                      key={activity.program}
                      className="flex items-baseline justify-between gap-4 py-2.5"
                    >
                      <span className="min-w-0">
                        <span className="block truncate font-semibold">
                          {displayTitle(activity.program, activity.about)}
                        </span>
                        <span className="block text-[13px] text-muted-foreground">
                          {plural(activity.connectionCount, 'line')}
                        </span>
                      </span>
                      {speedsKnown ? (
                        <span className="shrink-0 text-sm text-text2 tabular-nums">
                          Down {rate(speed?.downloadBytesPerSec ?? 0)} · Up{' '}
                          {rate(speed?.uploadBytesPerSec ?? 0)}
                        </span>
                      ) : null}
                    </li>
                  )
                })}
              </ul>
              <TextLink to="/programs" arrow className="self-start">
                {all.length > PROGRAMS_SHOWN
                  ? `See all ${String(all.length)} programs`
                  : 'Open the Programs page'}
              </TextLink>
            </>
          )
        }}
      </Query>
    </Section>
  )
}

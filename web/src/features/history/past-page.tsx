import type { HistoryRange } from '@/api/generated/HistoryRange'
import { Segmented } from '@/components/kit/controls'
import { EmptyState, ErrorState, LoadingRows, Query } from '@/components/kit/states'
import { PageColumn, PageHeader } from '@/components/kit/surfaces'
import { PresenceCard } from '@/features/history/presence-card'
import { YourWeek } from '@/features/insights/your-week'
import { QualityHistoryCard } from '@/features/quality/quality-history-card'
import { useQualityHistory } from '@/features/quality/use-quality'
import { DeviceLookupsCard } from '@/features/lookups/device-lookups'
import { useLookupSensor } from '@/features/lookups/use-lookups'
import { useSettings } from '@/features/settings/use-settings'

import { KindCard } from './kind-card'
import { DeleteHistorySetting, KeepHistorySetting } from './keep-history'
import { fitRange, parseRange, RANGES, retentionLabel } from './ranges'
import { TopUsageCard } from './top-usage-card'
import { UsageCard } from './usage-card'
import {
  useDeviceHistory,
  useProgramHistory,
  useUsageHistory,
  useWebsiteHistory,
} from './use-history'

interface PastPageProps {
  range: HistoryRange
  onRangeChange: (range: HistoryRange) => void
}

/** How much data moved, who used it, and when devices were around, over a range of time. */
export function PastPage({ range, onRangeChange }: PastPageProps) {
  const settings = useSettings()
  const shown = settings.isSuccess ? fitRange(range, settings.data.historyDays) : range

  return (
    <PageColumn>
      <PageHeader title="The past" subtitle="How much data moved, and who used it.">
        {settings.isSuccess ? (
          <Segmented
            label="How far back to look"
            value={shown}
            onChange={(next) => {
              onRangeChange(parseRange(next))
            }}
            options={RANGES.map((choice) => ({
              value: choice.value,
              label: choice.label,
              // A range longer than what is kept would only show empty space.
              disabled: choice.days > settings.data.historyDays,
              ariaLabel:
                choice.days > settings.data.historyDays
                  ? `${choice.label}, longer than the ${retentionLabel(settings.data.historyDays)} that SpiderRed keeps`
                  : undefined,
            }))}
          />
        ) : null}
      </PageHeader>

      {settings.isPending ? <LoadingRows count={2} /> : null}
      {settings.isError ? (
        <ErrorState message={settings.error.message} onRetry={() => void settings.refetch()} />
      ) : null}
      {settings.isSuccess ? (
        <>
          <PastContent range={shown} />
          <p className="text-sm text-muted-foreground">
            SpiderRed keeps {retentionLabel(settings.data.historyDays)} of history. It saves amounts
            and names, never what was said or shown.
          </p>
          {/* Until Settings is rebuilt, how long history is kept is still changed here. */}
          <KeepHistorySetting historyDays={settings.data.historyDays} />
          <DeleteHistorySetting />
        </>
      ) : null}
    </PageColumn>
  )
}

function PastContent({ range }: { range: HistoryRange }) {
  const usage = useUsageHistory(range)
  const programs = useProgramHistory(range)
  const websites = useWebsiteHistory(range)
  const devices = useDeviceHistory(range)
  const quality = useQualityHistory(range)
  const sensor = useLookupSensor()

  if (usage.isSuccess && usage.data.items.every((bucket) => bucket.watchedSeconds === 0)) {
    return (
      <EmptyState title="Nothing to show for this time yet">
        History fills in while SpiderRed runs. Come back in a few minutes.
      </EmptyState>
    )
  }

  return (
    <>
      <Query result={usage}>{(history) => <UsageCard history={history} />}</Query>

      <div className="grid gap-6 lg:grid-cols-2">
        <Query result={programs}>
          {(list) => (
            <TopUsageCard
              title="Top programs"
              listLabel="Programs that used the most data"
              kind="program"
              emptyText="No program use was measured. To count it, SpiderRed's background helper has to be running."
              list={list}
            />
          )}
        </Query>
        <Query result={websites}>
          {(list) => (
            <TopUsageCard
              title="Top websites"
              listLabel="Websites that used the most data"
              kind="website"
              note="Website names are a good guess, not a promise. Several websites can share one address."
              emptyText="No website use was measured."
              list={list}
            />
          )}
        </Query>
      </div>

      <Query result={websites}>
        {(list) => (
          <KindCard kinds={list.kinds.length > 0 ? list.kinds : (programs.data?.kinds ?? [])} />
        )}
      </Query>

      <YourWeek />

      <Query result={devices}>{(list) => <PresenceCard list={list} />}</Query>
      {/* Names are only counted while the home name server runs. */}
      {sensor.isSuccess && sensor.data.state !== 'off' ? <DeviceLookupsCard /> : null}
      <Query result={quality}>{(found) => <QualityHistoryCard history={found} />}</Query>
    </>
  )
}

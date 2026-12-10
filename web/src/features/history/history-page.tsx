import type { HistoryRange } from '@/api/generated/HistoryRange'
import { EmptyState, ErrorState, LoadingRows, Query } from '@/components/layout/state-views'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { useSettings } from '@/features/settings/use-settings'

import { QualitySection } from '@/features/quality/quality-chart'
import { useQualityHistory } from '@/features/quality/use-quality'
import { SpeedTestHistory } from '@/features/speed-test/speed-test-history'
import { useSpeedTests } from '@/features/speed-test/use-speed-test'

import { DevicePresenceCard } from './device-presence'
import { DeleteHistorySetting, KeepHistorySetting } from './keep-history'
import { availableRanges, fitRange, parseRange, RANGES, retentionLabel } from './ranges'
import { TopList } from './top-list'
import { UsageSection } from './usage-chart'
import {
  useDeviceHistory,
  useProgramHistory,
  useUsageHistory,
  useWebsiteHistory,
} from './use-history'

interface HistoryPageProps {
  range: HistoryRange
  onRangeChange: (range: HistoryRange) => void
}

/** How much data was used and when devices were online, over the last hour, day, week … year. */
export function HistoryPage({ range, onRangeChange }: HistoryPageProps) {
  const settings = useSettings()

  return (
    <div className="space-y-4">
      <p className="text-sm text-muted-foreground">
        How much data your network used, and when your devices were around. SpiderRed keeps this on
        this PC only.
      </p>

      {settings.isPending ? <LoadingRows count={2} /> : null}
      {settings.isError ? (
        <ErrorState message={settings.error.message} onRetry={() => void settings.refetch()} />
      ) : null}
      {settings.isSuccess ? (
        <HistoryBody
          historyDays={settings.data.historyDays}
          range={range}
          onRangeChange={onRangeChange}
        />
      ) : null}
    </div>
  )
}

function HistoryBody({
  historyDays,
  range,
  onRangeChange,
}: HistoryPageProps & { historyDays: number }) {
  // Asking for more than SpiderRed keeps would only show empty space.
  const shown = fitRange(range, historyDays)
  const choices = availableRanges(historyDays)

  return (
    <div className="space-y-4">
      <div className="space-y-2">
        <ToggleGroup
          type="single"
          variant="outline"
          value={shown}
          aria-label="How far back to look"
          onValueChange={(value) => {
            // Clicking the choice that is already picked sends an empty value. Keep the choice.
            if (value !== '') onRangeChange(parseRange(value))
          }}
        >
          {choices.map((choice) => (
            <ToggleGroupItem key={choice.value} value={choice.value}>
              {choice.label}
            </ToggleGroupItem>
          ))}
        </ToggleGroup>
        <p className="text-sm text-muted-foreground">
          SpiderRed keeps {retentionLabel(historyDays)} of history.
          {choices.length < RANGES.length
            ? ' To look further back, choose a longer time below.'
            : ''}
        </p>
      </div>

      <HistoryContent range={shown} />
      <KeepHistorySetting historyDays={historyDays} />
      <DeleteHistorySetting />
    </div>
  )
}

function HistoryContent({ range }: { range: HistoryRange }) {
  const usage = useUsageHistory(range)
  const programs = useProgramHistory(range)
  const websites = useWebsiteHistory(range)
  const devices = useDeviceHistory(range)
  const quality = useQualityHistory(range)
  const speedTests = useSpeedTests()

  if (usage.isSuccess && usage.data.items.every((bucket) => bucket.watchedSeconds === 0)) {
    return (
      <EmptyState title="Nothing to show for this time yet">
        History fills in while SpiderRed runs. Come back in a few minutes.
      </EmptyState>
    )
  }

  return (
    <div className="space-y-4">
      <Query result={usage}>{(history) => <UsageSection history={history} />}</Query>
      <Query result={quality}>{(found) => <QualitySection history={found} />}</Query>
      <Query result={speedTests}>{(list) => <SpeedTestHistory list={list} />}</Query>
      <Query result={programs}>
        {(list) => (
          <TopList
            title="Programs that used the most data"
            kind="program"
            help="Programs on this PC. Some Windows programs are protected, so we cannot always tell their name."
            emptyText="No program use was measured. To count it, SpiderRed's background helper has to be running."
            list={list}
          />
        )}
      </Query>
      <Query result={websites}>
        {(list) => (
          <TopList
            title="Websites that used the most data"
            kind="website"
            help="Websites that programs on this PC talked to. SpiderRed saves the website name and how much data it used. It never saves the address, and never what was sent."
            note="Website names are a good guess, not a promise. Several websites can share one address, and some programs look names up in ways SpiderRed cannot see."
            emptyText="No website use was measured."
            list={list}
          />
        )}
      </Query>
      <Query result={devices}>{(list) => <DevicePresenceCard list={list} />}</Query>
    </div>
  )
}

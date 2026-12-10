import { useId } from 'react'
import { Bar, BarChart, CartesianGrid, XAxis, YAxis } from 'recharts'

import type { HistoryRange } from '@/api/generated/HistoryRange'
import type { HistoryResolution } from '@/api/generated/HistoryResolution'
import type { UsageBucket } from '@/api/generated/UsageBucket'
import type { UsageHistory } from '@/api/generated/UsageHistory'
import { HelpTip } from '@/components/layout/help-tip'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import {
  ChartContainer,
  ChartLegend,
  ChartLegendContent,
  ChartTooltip,
  ChartTooltipContent,
  type ChartConfig,
} from '@/components/ui/chart'
import { formatBucket, formatBytes, formatDuration } from '@/lib/format'

import { rangePhrase } from './ranges'

/** What one card shows: whose traffic it is, and what to say when it could not be measured. */
interface Scope {
  title: string
  help: string
  /** Said when nothing was measured in the whole range. */
  unavailable: string
  pick: (bucket: UsageBucket) => { received: number; sent: number; seconds: number }
}

const THIS_PC: Scope = {
  title: 'This PC',
  help: 'Everything this PC sent to and received from the internet. Traffic inside your home is not counted here.',
  unavailable:
    "We could not measure this. To count what this PC uses, SpiderRed's background helper has to be running.",
  pick: (bucket) => ({
    received: bucket.thisPcReceivedBytes,
    sent: bucket.thisPcSentBytes,
    seconds: bucket.thisPcMeasuredSeconds,
  }),
}

const WHOLE_HOME: Scope = {
  title: 'Whole home',
  help: 'Your router counts every byte that goes to and from the internet, for every device. SpiderRed asks it for the count, only while Search my network is on. Not every router shares this.',
  unavailable:
    'We could not measure this. Turn on Search my network on the Devices page. Not every router shares its counts, and nothing is wrong if yours does not.',
  pick: (bucket) => ({
    received: bucket.homeReceivedBytes,
    sent: bucket.homeSentBytes,
    seconds: bucket.homeMeasuredSeconds,
  }),
}

const CHART_CONFIG = {
  received: { label: 'Downloaded', color: 'var(--chart-1)' },
  sent: { label: 'Uploaded', color: 'var(--chart-2)' },
} satisfies ChartConfig

/** Data used over a range: one card for this PC and one for the whole home. */
export function UsageSection({ history }: { history: UsageHistory }) {
  return (
    <div className="space-y-4">
      <UsageCard scope={WHOLE_HOME} history={history} />
      <UsageCard scope={THIS_PC} history={history} />
    </div>
  )
}

function UsageCard({ scope, history }: { scope: Scope; history: UsageHistory }) {
  const titleId = useId()
  const rows = history.items.map((bucket) => {
    const used = scope.pick(bucket)
    // A bucket that was not measured stays empty. It is not the same as "used nothing".
    return {
      start: bucket.start,
      received: used.seconds > 0 ? used.received : null,
      sent: used.seconds > 0 ? used.sent : null,
      seconds: used.seconds,
    }
  })
  const measuredSeconds = rows.reduce((sum, row) => sum + row.seconds, 0)
  const received = rows.reduce((sum, row) => sum + (row.received ?? 0), 0)
  const sent = rows.reduce((sum, row) => sum + (row.sent ?? 0), 0)

  return (
    <Card role="region" aria-labelledby={titleId}>
      <CardHeader>
        <CardTitle className="flex items-center gap-1">
          <span id={titleId}>{scope.title}</span>
          <HelpTip label={`About: ${scope.title}`}>{scope.help}</HelpTip>
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-3">
        {measuredSeconds === 0 ? (
          <p className="text-sm text-muted-foreground">{scope.unavailable}</p>
        ) : (
          <>
            <Summary
              range={history.range}
              received={received}
              sent={sent}
              measuredSeconds={measuredSeconds}
            />
            <UsageBars rows={rows} resolution={history.resolution} />
          </>
        )}
      </CardContent>
    </Card>
  )
}

/** The chart in words. The picture adds detail, the words carry the meaning. */
function Summary({
  range,
  received,
  sent,
  measuredSeconds,
}: {
  range: HistoryRange
  received: number
  sent: number
  measuredSeconds: number
}) {
  return (
    <div>
      <p className="font-medium">
        Downloaded {formatBytes(received)} and uploaded {formatBytes(sent)} {rangePhrase(range)}.
      </p>
      <p className="text-sm text-muted-foreground">
        SpiderRed measured this for {formatDuration(measuredSeconds)}. Time it was not running is
        left out.
      </p>
    </div>
  )
}

interface Row {
  start: string
  received: number | null
  sent: number | null
}

function UsageBars({ rows, resolution }: { rows: Row[]; resolution: HistoryResolution }) {
  const label = (value: unknown) =>
    typeof value === 'string' ? formatBucket(value, resolution) : ''
  return (
    <ChartContainer config={CHART_CONFIG} className="aspect-auto h-52 w-full">
      <BarChart data={rows} accessibilityLayer margin={{ left: 0, right: 8 }}>
        <CartesianGrid vertical={false} />
        <XAxis
          dataKey="start"
          tickFormatter={label}
          tickLine={false}
          axisLine={false}
          minTickGap={32}
          interval="preserveStartEnd"
        />
        <YAxis
          tickFormatter={(value: number) => formatBytes(value)}
          tickLine={false}
          axisLine={false}
          width={64}
        />
        <ChartTooltip
          content={
            <ChartTooltipContent
              labelFormatter={label}
              formatter={(value, name) => (
                <span className="flex w-full justify-between gap-4">
                  <span className="text-muted-foreground">{name}</span>
                  <span className="font-medium tabular-nums">
                    {typeof value === 'number' ? formatBytes(value) : ''}
                  </span>
                </span>
              )}
            />
          }
        />
        <ChartLegend content={<ChartLegendContent />} />
        <Bar dataKey="received" name="Downloaded" stackId="data" fill="var(--color-received)" />
        <Bar dataKey="sent" name="Uploaded" stackId="data" fill="var(--color-sent)" />
      </BarChart>
    </ChartContainer>
  )
}

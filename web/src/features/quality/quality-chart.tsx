import { useId } from 'react'
import { CartesianGrid, Line, LineChart, XAxis, YAxis } from 'recharts'

import type { HistoryRange } from '@/api/generated/HistoryRange'
import type { HistoryResolution } from '@/api/generated/HistoryResolution'
import type { QualityBucket } from '@/api/generated/QualityBucket'
import type { QualityHistory } from '@/api/generated/QualityHistory'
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
import { rangePhrase } from '@/features/history/ranges'
import { formatBucket } from '@/lib/format'

import { formatLoss, formatMilliseconds } from './quality-text'

const CHART_CONFIG = {
  home: { label: 'Your router', color: 'var(--chart-1)' },
  internet: { label: 'The internet', color: 'var(--chart-2)' },
} satisfies ChartConfig

/** How many requests were sent to one link over the range, and how many got no answer. */
function totals(buckets: QualityBucket[], link: 'home' | 'internet') {
  let sent = 0
  let lost = 0
  for (const bucket of buckets) {
    const point = bucket[link]
    if (point === null) continue
    sent += point.samples
    lost += (point.samples * point.lossPercent) / 100
  }
  return { sent, lost, percent: sent === 0 ? 0 : (lost / sent) * 100 }
}

/** How good the connection was over a range: the time of an answer, and what was lost. */
export function QualitySection({ history }: { history: QualityHistory }) {
  const titleId = useId()
  const home = totals(history.items, 'home')
  const internet = totals(history.items, 'internet')
  const measured = home.sent > 0 || internet.sent > 0

  return (
    <Card role="region" aria-labelledby={titleId}>
      <CardHeader>
        <CardTitle className="flex items-center gap-1">
          <span id={titleId}>Connection quality</span>
          <HelpTip label="About: Connection quality">
            How long the router and the name server of this PC took to answer a ping, on average,
            and how many pings got no answer. A gap in the line means nothing was measured, for
            example while SpiderRed was not running or the check was switched off.
          </HelpTip>
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-3">
        {measured ? (
          <>
            <Summary range={history.range} home={home} internet={internet} />
            <Bars rows={history.items} resolution={history.resolution} />
          </>
        ) : (
          <p className="text-sm text-muted-foreground">
            Nothing was measured. The connection check can be switched on in Settings.
          </p>
        )}
      </CardContent>
    </Card>
  )
}

function Summary({
  range,
  home,
  internet,
}: {
  range: HistoryRange
  home: ReturnType<typeof totals>
  internet: ReturnType<typeof totals>
}) {
  return (
    <div>
      <p className="font-medium">
        {sentence('Your router', home)}
        {internet.sent > 0 ? ` ${sentence('The internet', internet)}` : ''}
      </p>
      <p className="text-sm text-muted-foreground">Counted {rangePhrase(range)}.</p>
    </div>
  )
}

function sentence(name: string, link: ReturnType<typeof totals>): string {
  if (link.sent === 0) return ''
  return `${name} lost ${formatLoss(link.percent)} of the pings.`
}

function Bars({ rows, resolution }: { rows: QualityBucket[]; resolution: HistoryResolution }) {
  const data = rows.map((bucket) => ({
    start: bucket.start,
    home: bucket.home?.averageMs ?? null,
    internet: bucket.internet?.averageMs ?? null,
  }))
  const label = (value: unknown) =>
    typeof value === 'string' ? formatBucket(value, resolution) : ''
  return (
    <ChartContainer config={CHART_CONFIG} className="aspect-auto h-44 w-full">
      <LineChart data={data} accessibilityLayer margin={{ left: 0, right: 8 }}>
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
          tickFormatter={(value: number) => formatMilliseconds(value)}
          tickLine={false}
          axisLine={false}
          width={56}
        />
        <ChartTooltip
          content={
            <ChartTooltipContent
              labelFormatter={label}
              formatter={(value, name) => (
                <span className="flex w-full justify-between gap-4">
                  <span className="text-muted-foreground">{name}</span>
                  <span className="font-medium tabular-nums">
                    {typeof value === 'number' ? formatMilliseconds(value) : ''}
                  </span>
                </span>
              )}
            />
          }
        />
        <ChartLegend content={<ChartLegendContent />} />
        <Line
          dataKey="home"
          name="Your router"
          type="monotone"
          stroke="var(--color-home)"
          dot={false}
          connectNulls={false}
        />
        <Line
          dataKey="internet"
          name="The internet"
          type="monotone"
          stroke="var(--color-internet)"
          dot={false}
          connectNulls={false}
        />
      </LineChart>
    </ChartContainer>
  )
}

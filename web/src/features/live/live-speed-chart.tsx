import { Area, AreaChart, CartesianGrid, XAxis, YAxis } from 'recharts'

import {
  ChartContainer,
  ChartLegend,
  ChartLegendContent,
  ChartTooltip,
  ChartTooltipContent,
  type ChartConfig,
} from '@/components/ui/chart'
import { formatClock, formatRate } from '@/lib/format'

import type { SpeedRow } from './live-series'

const CHART_CONFIG = {
  received: { label: 'Downloading', color: 'var(--chart-1)' },
  sent: { label: 'Uploading', color: 'var(--chart-2)' },
} satisfies ChartConfig

const clock = (value: unknown) => (typeof value === 'string' ? formatClock(value) : '')

/** Download and upload over the last minutes, as two filled lines. */
export function LiveSpeedChart({ rows }: { rows: SpeedRow[] }) {
  return (
    <ChartContainer config={CHART_CONFIG} className="aspect-auto h-44 w-full">
      <AreaChart data={rows} accessibilityLayer margin={{ left: 0, right: 8 }}>
        <CartesianGrid vertical={false} />
        <XAxis
          dataKey="at"
          tickFormatter={clock}
          tickLine={false}
          axisLine={false}
          minTickGap={48}
          interval="preserveStartEnd"
        />
        <YAxis
          tickFormatter={(value: number) => formatRate(value)}
          tickLine={false}
          axisLine={false}
          width={72}
        />
        <ChartTooltip
          content={
            <ChartTooltipContent
              labelFormatter={clock}
              formatter={(value, name) => (
                <span className="flex w-full justify-between gap-4">
                  <span className="text-muted-foreground">{name}</span>
                  <span className="font-medium tabular-nums">
                    {typeof value === 'number' ? formatRate(value) : ''}
                  </span>
                </span>
              )}
            />
          }
        />
        <ChartLegend content={<ChartLegendContent />} />
        <Area
          dataKey="received"
          name="Downloading"
          type="monotone"
          stroke="var(--color-received)"
          fill="var(--color-received)"
          fillOpacity={0.25}
          isAnimationActive={false}
        />
        <Area
          dataKey="sent"
          name="Uploading"
          type="monotone"
          stroke="var(--color-sent)"
          fill="var(--color-sent)"
          fillOpacity={0.25}
          isAnimationActive={false}
        />
      </AreaChart>
    </ChartContainer>
  )
}

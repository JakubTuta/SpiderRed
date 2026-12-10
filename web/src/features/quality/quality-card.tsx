import { Link } from '@tanstack/react-router'
import { CircleAlert, CircleCheck, CircleHelp, CircleX } from 'lucide-react'
import { useId } from 'react'
import { CartesianGrid, Line, LineChart, XAxis, YAxis } from 'recharts'

import type { LinkQuality } from '@/api/generated/LinkQuality'
import type { Quality } from '@/api/generated/Quality'
import { HelpTip } from '@/components/layout/help-tip'
import { Query } from '@/components/layout/state-views'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import {
  ChartContainer,
  ChartLegend,
  ChartLegendContent,
  type ChartConfig,
} from '@/components/ui/chart'

import { formatLoss, formatMilliseconds, linkWord } from './quality-text'
import { useQuality } from './use-quality'

const CHART_CONFIG = {
  home: { label: 'Your router', color: 'var(--chart-1)' },
  internet: { label: 'The internet', color: 'var(--chart-2)' },
} satisfies ChartConfig

/** How good the way to the router and to the internet is, in words and as a chart. */
export function QualityCard() {
  const titleId = useId()
  const quality = useQuality()

  return (
    <Card role="region" aria-labelledby={titleId}>
      <CardHeader>
        <CardTitle className="flex items-center gap-1">
          <span id={titleId}>Connection quality</span>
          <HelpTip label="How is this measured?">
            Every few seconds SpiderRed sends a tiny &quot;are you there?&quot; message (a ping) to
            your router, and one to the name server your PC uses to find websites. It times the
            answer, and counts the ones that never come back. The chart shows the last 10 minutes.
            You can switch this off in Settings.
          </HelpTip>
        </CardTitle>
      </CardHeader>
      <CardContent>
        <Query result={quality}>{(data) => <Body quality={data} />}</Query>
      </CardContent>
    </Card>
  )
}

function Body({ quality }: { quality: Quality }) {
  if (!quality.enabled) {
    return (
      <p className="text-sm text-muted-foreground">
        The connection check is switched off. You can switch it on in{' '}
        <Link to="/settings" className="font-medium underline underline-offset-2">
          Settings
        </Link>
        .
      </p>
    )
  }
  return (
    <div className="space-y-3">
      <p className="font-medium">{quality.summary}</p>
      <ul className="space-y-1">
        {quality.home ? <LinkRow name="Your router" link={quality.home} /> : null}
        {quality.internet ? (
          <LinkRow name="The internet (name server)" link={quality.internet} />
        ) : null}
      </ul>
      <LatencyChart quality={quality} />
    </div>
  )
}

function LinkRow({ name, link }: { name: string; link: LinkQuality }) {
  const Icon =
    link.level === 'good'
      ? CircleCheck
      : link.level === 'poor'
        ? CircleAlert
        : link.level === 'bad'
          ? CircleX
          : CircleHelp
  return (
    <li className="flex flex-wrap items-center gap-x-2 text-sm">
      <Icon className="size-4 shrink-0" aria-hidden="true" />
      <span className="font-medium">{name}:</span> <span>{linkWord(link)}</span>{' '}
      {link.averageMs !== null ? (
        <span className="text-muted-foreground">
          · answers in {formatMilliseconds(link.averageMs)} · {formatLoss(link.lossPercent)} lost
        </span>
      ) : link.samples > 0 ? (
        <span className="text-muted-foreground">· {formatLoss(link.lossPercent)} lost</span>
      ) : null}
    </li>
  )
}

/** Time of each ping over the last minutes. A lost ping leaves a gap. */
function LatencyChart({ quality }: { quality: Quality }) {
  const home = quality.home?.recentMs ?? []
  const internet = quality.internet?.recentMs ?? []
  const length = Math.max(home.length, internet.length)
  if (length < 2) return null
  // Both lists end now. The shorter one started later.
  const rows = Array.from({ length }, (_, index) => ({
    index,
    home: home[index - (length - home.length)] ?? null,
    internet: internet[index - (length - internet.length)] ?? null,
  }))
  return (
    <ChartContainer config={CHART_CONFIG} className="aspect-auto h-36 w-full">
      <LineChart data={rows} accessibilityLayer margin={{ left: 0, right: 8 }}>
        <CartesianGrid vertical={false} />
        <XAxis dataKey="index" hide />
        <YAxis
          tickFormatter={(value: number) => formatMilliseconds(value)}
          tickLine={false}
          axisLine={false}
          width={56}
        />
        <ChartLegend content={<ChartLegendContent />} />
        <Line
          dataKey="home"
          name="Your router"
          type="monotone"
          stroke="var(--color-home)"
          dot={false}
          isAnimationActive={false}
        />
        <Line
          dataKey="internet"
          name="The internet"
          type="monotone"
          stroke="var(--color-internet)"
          dot={false}
          isAnimationActive={false}
        />
      </LineChart>
    </ChartContainer>
  )
}

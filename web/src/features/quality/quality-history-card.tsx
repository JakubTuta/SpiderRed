import type { QualityBucket } from '@/api/generated/QualityBucket'
import type { QualityHistory } from '@/api/generated/QualityHistory'
import { LineAreaChart, Legend, LegendItem, Swatch } from '@/components/kit/charts'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { TextLink } from '@/components/kit/button'
import { Notice } from '@/components/kit/messages'
import { axisLabels } from '@/features/history/usage-view'
import { rangePhrase } from '@/features/history/ranges'
import { formatBucket } from '@/lib/format'

import { formatLoss, formatMilliseconds } from './quality-text'

type Link = 'home' | 'internet'

/** How many requests were sent to one link over the range, and how many got no answer. */
function totals(buckets: readonly QualityBucket[], link: Link) {
  let sent = 0
  let lost = 0
  for (const bucket of buckets) {
    const point = bucket[link]
    if (point === null) continue
    sent += point.samples
    lost += (point.samples * point.lossPercent) / 100
  }
  return { sent, percent: sent === 0 ? 0 : (lost / sent) * 100 }
}

function sentence(name: string, link: ReturnType<typeof totals>): string {
  return link.sent === 0 ? '' : `${name} lost ${formatLoss(link.percent)} of the pings.`
}

/** How good the connection was over the range: the time of an answer, and what was lost. */
export function QualityHistoryCard({ history }: { history: QualityHistory }) {
  const home = totals(history.items, 'home')
  const internet = totals(history.items, 'internet')
  const measured = home.sent > 0 || internet.sent > 0
  const summary = [sentence('Your router', home), sentence('The internet', internet)]
    .filter((text) => text !== '')
    .join(' ')

  return (
    <Section aria-label="Connection quality">
      <SectionHeader
        title="Connection quality"
        hint="How long your router and the internet took to answer a ping, on average. A gap in the line means nothing was measured."
      />
      {measured ? (
        <>
          <div>
            <p className="font-medium">{summary}</p>
            <p className="text-sm text-muted-foreground">Counted {rangePhrase(history.range)}.</p>
          </div>
          <LineAreaChart
            height={160}
            ariaLabel={`Time to answer, ${rangePhrase(history.range)}. ${summary}`}
            points={history.items.map((bucket) => ({
              at: bucket.start,
              first: bucket.home?.averageMs ?? null,
              second: bucket.internet?.averageMs ?? null,
            }))}
            formatValue={formatMilliseconds}
            formatTime={(at) => formatBucket(at, history.resolution)}
            firstLabel="Your router"
            secondLabel="The internet"
            axisLabels={axisLabels(
              history.items.map((bucket) => bucket.start),
              history.range,
            )}
          />
          <Legend>
            <LegendItem swatch={<Swatch className="bg-chart" />}>Your router</LegendItem>
            <LegendItem swatch={<Swatch dashed />}>The internet (dashed)</LegendItem>
          </Legend>
        </>
      ) : (
        <Notice tone="neutral">
          Nothing was measured. The connection check can be switched on in{' '}
          <TextLink to="/settings">Settings</TextLink>.
        </Notice>
      )}
    </Section>
  )
}

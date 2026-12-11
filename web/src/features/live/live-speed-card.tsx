import { useState } from 'react'

import type { LiveSpeed } from '@/api/generated/LiveSpeed'
import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import { Swatch } from '@/components/kit/charts'
import { LineAreaChart } from '@/components/kit/charts'
import { Segmented } from '@/components/kit/controls'
import { HelpTip } from '@/components/kit/help-tip'
import { Notice } from '@/components/kit/messages'
import { Query } from '@/components/kit/states'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { formatClock, formatDuration } from '@/lib/format'
import { useRateUnit } from '@/lib/use-rate-unit'

import { useSettings } from '../settings/use-settings'
import { peaks, rowsFor, type SpeedRow, type SpeedView } from './live-series'
import { useLiveSpeed } from './use-live-speed'

/**
 * How much data this PC and the whole home move right now, and over the last ten minutes. It is
 * the traffic of this moment, not the top speed of the line: the speed test measures that.
 */
export function LiveSpeedCard({ network }: { network: NetworkSummary }) {
  const live = useLiveSpeed()
  const [choice, setChoice] = useState<SpeedView | null>(null)
  const hasHome = live.data?.points.some((point) => point.wholeHome !== null) === true
  // The whole home is the better picture when the router shares it.
  const view = choice ?? (hasHome ? 'home' : 'pc')

  return (
    <Section aria-label="Traffic right now">
      <SectionHeader
        title={
          <span className="flex items-center gap-1.5">
            Traffic right now
            <HelpTip label="Where does this come from?">
              This is what is moving at this moment. It is usually far below your top speed, because
              most of the time nothing needs the full speed. To measure the top speed, run the speed
              test. This PC: SpiderRed counts what your network adapter sends and receives, every
              few seconds. Whole home: your router counts every byte for every device. SpiderRed
              asks it for the count, only while Search my network is on. Not every router shares
              this.
            </HelpTip>
          </span>
        }
        hint={
          live.data
            ? `What is moving now, not your top speed. ${view === 'home' ? 'Read from your router, which counts every device.' : 'Read from this PC’s network adapter.'} A new point every ${String(Math.round(live.data.intervalMs / 1000))} seconds. Nothing here is saved.`
            : undefined
        }
      >
        {live.data ? (
          <Segmented
            label="Show the speed of"
            value={view}
            onChange={setChoice}
            options={[
              { value: 'pc', label: 'This PC' },
              { value: 'home', label: 'Whole home' },
            ]}
          />
        ) : null}
      </SectionHeader>
      <Query result={live}>{(speed) => <Body speed={speed} network={network} view={view} />}</Query>
    </Section>
  )
}

/** The speed of this PC alone, for the page of this PC. */
export function ThisPcSpeedCard() {
  const live = useLiveSpeed()
  return (
    <Section aria-label="Traffic right now">
      <SectionHeader
        title="Traffic right now"
        hint="What this PC moves now, not its top speed. Read from this PC’s network adapter. Nothing here is saved."
      />
      <Query result={live}>
        {(speed) => {
          const rows = rowsFor('pc', speed.points)
          const latest = rows.at(-1)
          return (
            <ThisPcBody
              rows={rows}
              intervalMs={speed.intervalMs}
              received={latest?.received}
              sent={latest?.sent}
            />
          )
        }}
      </Query>
    </Section>
  )
}

function ThisPcBody({
  rows,
  intervalMs,
  received,
  sent,
}: {
  rows: SpeedRow[]
  intervalMs: number
  received: number | null | undefined
  sent: number | null | undefined
}) {
  const { rate } = useRateUnit()
  return (
    <div className="flex flex-col gap-4">
      {received != null && sent != null ? (
        <div className="flex flex-wrap gap-x-10 gap-y-3">
          <Figure label="Download" value={rate(received)} swatch="solid" />
          <Figure label="Upload" value={rate(sent)} swatch="dashed" />
        </div>
      ) : (
        <Notice tone="neutral" role="status">
          Measuring… The first speed shows in a few seconds.
        </Notice>
      )}
      {rows.length > 1 ? <Chart rows={rows} intervalMs={intervalMs} view="pc" /> : null}
    </div>
  )
}

function Body({
  speed,
  network,
  view,
}: {
  speed: LiveSpeed
  network: NetworkSummary
  view: SpeedView
}) {
  const { rate } = useRateUnit()
  const rows = rowsFor(view, speed.points)
  const latest = rows.at(-1)
  const measured = latest?.received != null && latest.sent != null

  return (
    <div className="flex flex-col gap-4">
      {measured ? (
        <div className="flex flex-wrap gap-x-10 gap-y-3">
          <Figure label="Download" value={rate(latest.received ?? 0)} swatch="solid" />
          <Figure label="Upload" value={rate(latest.sent ?? 0)} swatch="dashed" />
        </div>
      ) : (
        <Missing view={view} network={network} />
      )}
      {rows.length > 1 ? <Chart rows={rows} intervalMs={speed.intervalMs} view={view} /> : null}
    </div>
  )
}

function Figure({
  label,
  value,
  swatch,
}: {
  label: string
  value: string
  swatch: 'solid' | 'dashed'
}) {
  return (
    <div role="group" aria-label={`${label} ${value}`}>
      <p className="flex items-center gap-2 text-[13px] text-muted-foreground">
        {swatch === 'dashed' ? (
          <Swatch dashed />
        ) : (
          <span aria-hidden="true" className="inline-block h-[3px] w-3.5 rounded bg-chart" />
        )}
        {label}
      </p>
      <p className="text-4xl leading-tight font-semibold tracking-tight tabular-nums">{value}</p>
    </div>
  )
}

function Chart({
  rows,
  intervalMs,
  view,
}: {
  rows: SpeedRow[]
  intervalMs: number
  view: SpeedView
}) {
  const { rate } = useRateUnit()
  const fastest = peaks(rows)
  const who = view === 'home' ? 'The whole home' : 'This PC'
  const seconds = ((rows.length - 1) * intervalMs) / 1000
  const span = formatDuration(seconds)
  const summary =
    fastest === null
      ? `${who}: no speed was measured yet.`
      : `In the last ${span}, ${who} downloaded at most ${rate(fastest.received)} and uploaded at most ${rate(fastest.sent)}.`
  return (
    <div className="flex flex-col gap-2">
      <LineAreaChart
        points={rows.map((row) => ({ at: row.at, first: row.received, second: row.sent }))}
        ariaLabel={summary}
        formatValue={rate}
        formatTime={formatClock}
        firstLabel="Downloading"
        secondLabel="Uploading"
        axisLabels={[`${span} ago`, `${formatDuration(seconds / 2)} ago`, 'Now']}
      />
      <p className="text-sm text-muted-foreground">{summary}</p>
    </div>
  )
}

/** Why there is no speed to show yet, in words. */
function Missing({ view, network }: { view: SpeedView; network: NetworkSummary }) {
  const settings = useSettings()
  const text =
    view === 'home'
      ? homeMissing(network, settings.data?.discoveryEnabled)
      : 'Measuring… The first speed shows in a few seconds.'
  return (
    <Notice tone="neutral" role="status">
      {text}
    </Notice>
  )
}

/** Why there is no speed for the whole home, in words. */
function homeMissing(network: NetworkSummary, searchOn: boolean | undefined): string {
  if (searchOn === false) return 'Turn on Search my network on the Devices page to see this.'
  if (network.routerSharesTraffic === false) {
    return 'Your router does not share this. That is common, and nothing is wrong.'
  }
  return network.routerSharesTraffic === true ? 'Measuring…' : 'Asking your router…'
}

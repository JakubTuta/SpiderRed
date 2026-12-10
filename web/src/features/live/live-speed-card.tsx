import { useId, useState } from 'react'

import type { LiveSpeed } from '@/api/generated/LiveSpeed'
import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import { HelpTip } from '@/components/layout/help-tip'
import { Query } from '@/components/layout/state-views'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { formatDuration, formatRate } from '@/lib/format'

import { useSettings } from '../settings/use-settings'
import { LiveSpeedChart } from './live-speed-chart'
import { peaks, rowsFor, type SpeedRow, type SpeedView } from './live-series'
import { useLiveSpeed } from './use-live-speed'

/** How fast this PC and the whole home move data right now, and over the last ten minutes. */
export function LiveSpeedCard({ network }: { network: NetworkSummary }) {
  const titleId = useId()
  const live = useLiveSpeed()

  return (
    <Card role="region" aria-labelledby={titleId}>
      <CardHeader>
        <CardTitle className="flex items-center gap-1">
          <span id={titleId}>Internet speed right now</span>
          <HelpTip label="Where does this come from?">
            This PC: SpiderRed counts what your network adapter sends and receives, every two
            seconds. Whole home: your router counts every byte for every device. SpiderRed asks it
            for the count, only while Search my network is on. Not every router shares this.
          </HelpTip>
        </CardTitle>
      </CardHeader>
      <CardContent>
        <Query result={live}>{(speed) => <Body speed={speed} network={network} />}</Query>
      </CardContent>
    </Card>
  )
}

function Body({ speed, network }: { speed: LiveSpeed; network: NetworkSummary }) {
  const [choice, setChoice] = useState<SpeedView | null>(null)
  const hasHome = speed.points.some((point) => point.wholeHome !== null)
  // The whole home is the better picture when the router shares it.
  const view = choice ?? (hasHome ? 'home' : 'pc')
  const rows = rowsFor(view, speed.points)

  return (
    <div className="space-y-3">
      <ToggleGroup
        type="single"
        variant="outline"
        size="sm"
        value={view}
        aria-label="Show the speed of"
        onValueChange={(value) => {
          // Clicking the choice that is already picked sends an empty value. Keep the choice.
          if (value === 'home' || value === 'pc') setChoice(value)
        }}
      >
        <ToggleGroupItem value="home">Whole home</ToggleGroupItem>
        <ToggleGroupItem value="pc">This PC</ToggleGroupItem>
      </ToggleGroup>
      <Current view={view} rows={rows} network={network} />
      {rows.length > 1 ? (
        <>
          <LiveSpeedChart rows={rows} />
          <Summary view={view} rows={rows} intervalMs={speed.intervalMs} />
        </>
      ) : null}
    </div>
  )
}

function Current({
  view,
  rows,
  network,
}: {
  view: SpeedView
  rows: SpeedRow[]
  network: NetworkSummary
}) {
  const settings = useSettings()
  const latest = rows.at(-1)
  if (latest?.received != null && latest.sent != null) {
    return (
      <p className="text-lg">
        <span className="font-medium">Downloading {formatRate(latest.received)}</span>
        <span className="text-muted-foreground"> · </span>
        <span className="font-medium">Uploading {formatRate(latest.sent)}</span>
      </p>
    )
  }
  const text =
    view === 'home'
      ? homeMissing(network, settings.data?.discoveryEnabled)
      : 'Measuring… The first speed shows in a few seconds.'
  return <p className="text-sm text-muted-foreground">{text}</p>
}

/** Why there is no speed for the whole home, in words. */
function homeMissing(network: NetworkSummary, searchOn: boolean | undefined): string {
  if (searchOn === false) return 'Turn on Search my network on the Devices page to see this.'
  if (network.routerSharesTraffic === false) {
    return 'Your router does not share this. That is common, and nothing is wrong.'
  }
  return network.routerSharesTraffic === true ? 'Measuring…' : 'Asking your router…'
}

/** The chart in words. The picture adds detail, the words carry the meaning. */
function Summary({
  view,
  rows,
  intervalMs,
}: {
  view: SpeedView
  rows: SpeedRow[]
  intervalMs: number
}) {
  const fastest = peaks(rows)
  if (fastest === null) return null
  const who = view === 'home' ? 'The whole home' : 'This PC'
  const span = formatDuration((rows.length * intervalMs) / 1000)
  return (
    <p className="text-sm text-muted-foreground">
      In the last {span}, {who} downloaded at most {formatRate(fastest.received)} and uploaded at
      most {formatRate(fastest.sent)}.
    </p>
  )
}

import { useId } from 'react'

import type { DevicePresence } from '@/api/generated/DevicePresence'
import type { DevicePresenceList } from '@/api/generated/DevicePresenceList'
import { HelpTip } from '@/components/layout/help-tip'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { cn } from '@/lib/utils'
import { formatBucket, formatDuration } from '@/lib/format'

/** What one cell of a strip says about its stretch of time. */
type CellState = 'unwatched' | 'offline' | 'some' | 'most' | 'all'

const CELL_CLASSES: Record<CellState, string> = {
  unwatched: 'border border-dashed border-border',
  offline: 'bg-muted',
  some: 'bg-primary/30',
  most: 'bg-primary/60',
  all: 'bg-primary',
}

/** How a device was doing in one bucket, given how long SpiderRed was watching in it. */
function cellState(onlineSeconds: number, watchedSeconds: number): CellState {
  if (watchedSeconds <= 0) return 'unwatched'
  if (onlineSeconds <= 0) return 'offline'
  const share = onlineSeconds / watchedSeconds
  if (share >= 0.75) return 'all'
  if (share >= 0.25) return 'most'
  return 'some'
}

/** When each device on the network was online. */
export function DevicePresenceCard({ list }: { list: DevicePresenceList }) {
  const titleId = useId()
  const first = list.starts[0]

  return (
    <Card role="region" aria-labelledby={titleId}>
      <CardHeader>
        <CardTitle className="flex items-center gap-1">
          <span id={titleId}>When devices were online</span>
          <HelpTip label="How does SpiderRed know?">
            SpiderRed sees a device when it answers on your network. A phone that sleeps to save
            power can look offline for a while. Your router and this PC are left out, because they
            are always there.
          </HelpTip>
        </CardTitle>
        <p className="text-sm text-muted-foreground">
          This shows when each device was at home. Tell the people you live with that SpiderRed
          keeps it, for as long as you choose at the bottom of this page.
        </p>
      </CardHeader>
      <CardContent className="space-y-4">
        {list.items.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            No devices to show yet. SpiderRed fills this in while it runs.
          </p>
        ) : (
          <>
            <ul className="space-y-4">
              {list.items.map((device) => (
                <li key={device.deviceId}>
                  <DevicePresenceStrip device={device} list={list} />
                </li>
              ))}
            </ul>
            {first !== undefined ? (
              <div className="flex justify-between text-xs text-muted-foreground">
                <span>{formatBucket(first, list.resolution)}</span>
                <span>Now</span>
              </div>
            ) : null}
            <PresenceLegend />
          </>
        )}
      </CardContent>
    </Card>
  )
}

/** One device's line of cells, with how long it was online. */
export function DevicePresenceStrip({
  device,
  list,
}: {
  device: DevicePresence
  list: DevicePresenceList
}) {
  const summary =
    device.onlineSeconds > 0
      ? `Online for ${formatDuration(device.onlineSeconds)}`
      : 'Not seen online'
  return (
    <div>
      <div className="flex items-baseline justify-between gap-3">
        <span className="font-medium break-all">{device.name}</span>
        <span className="shrink-0 text-sm text-muted-foreground">{summary}</span>
      </div>
      <div
        role="img"
        aria-label={`${device.name}: ${summary.toLowerCase()}`}
        className="mt-1 flex h-4 gap-px"
      >
        {device.buckets.map((online, index) => (
          <span
            key={list.starts[index] ?? index}
            className={cn(
              'h-full min-w-px flex-1 rounded-[1px]',
              CELL_CLASSES[cellState(online, list.watchedSeconds[index] ?? 0)],
            )}
          />
        ))}
      </div>
    </div>
  )
}

/** Says what the shades mean, in words, so colour is not the only signal. */
export function PresenceLegend() {
  const items: { state: CellState; text: string }[] = [
    { state: 'all', text: 'Online' },
    { state: 'most', text: 'Online most of the time' },
    { state: 'some', text: 'Online a little' },
    { state: 'offline', text: 'Not online' },
    { state: 'unwatched', text: 'SpiderRed was not running' },
  ]
  return (
    <ul aria-label="What the shades mean" className="flex flex-wrap gap-x-4 gap-y-1 text-xs">
      {items.map((item) => (
        <li key={item.state} className="flex items-center gap-1.5">
          <span
            aria-hidden="true"
            className={cn('size-3 rounded-[1px]', CELL_CLASSES[item.state])}
          />
          {item.text}
        </li>
      ))}
    </ul>
  )
}

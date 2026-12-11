import { Link } from '@tanstack/react-router'

import type { DevicePresence } from '@/api/generated/DevicePresence'
import type { DevicePresenceList } from '@/api/generated/DevicePresenceList'
import { Legend, LegendItem, PresenceTrack, type PresenceCell } from '@/components/kit/charts'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { formatBucket, formatDuration } from '@/lib/format'

/** An hour or day counts as "home" when the device was online for at least this share of it. */
const HOME_SHARE = 0.5

/** How one bucket of a device's strip looks, given how long SpiderRed was watching. */
export function presenceCell(onlineSeconds: number, watchedSeconds: number): PresenceCell {
  if (watchedSeconds <= 0) return 'notMeasured'
  return onlineSeconds / watchedSeconds >= HOME_SHARE ? 'home' : 'away'
}

/** When each device on the network was online, one strip per device. */
export function PresenceCard({ list }: { list: DevicePresenceList }) {
  const first = list.starts[0]
  return (
    <Section aria-label="When devices were online">
      <SectionHeader
        title="When devices were online"
        hint="SpiderRed sees a device when it answers on your network. A phone that sleeps to save power can look away for a while. Your router and this PC are left out, because they are always there. Tell the people you live with that SpiderRed keeps this."
      />
      {list.items.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          No devices to show yet. SpiderRed fills this in while it runs.
        </p>
      ) : (
        <>
          <ul className="flex flex-col gap-3.5">
            {list.items.map((device) => (
              <li key={device.deviceId}>
                <DeviceStrip device={device} list={list} />
              </li>
            ))}
          </ul>
          {first !== undefined ? (
            <div className="flex justify-between text-[13px] text-muted-foreground">
              <span>{formatBucket(first, list.resolution)}</span>
              <span>Now</span>
            </div>
          ) : null}
          <Legend>
            <LegendItem swatch={<span aria-hidden="true" className="size-3.5 rounded bg-chart" />}>
              Online
            </LegendItem>
            <LegendItem swatch={<span aria-hidden="true" className="size-3.5 rounded bg-track" />}>
              Away
            </LegendItem>
            <LegendItem
              swatch={
                <span aria-hidden="true" className="size-3.5 rounded border border-border2 hatch" />
              }
            >
              SpiderRed was not running
            </LegendItem>
          </Legend>
        </>
      )}
    </Section>
  )
}

function DeviceStrip({ device, list }: { device: DevicePresence; list: DevicePresenceList }) {
  const summary =
    device.onlineSeconds > 0
      ? `Online for ${formatDuration(device.onlineSeconds)}`
      : 'Not seen online'
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-baseline justify-between gap-3">
        <Link
          to="/devices/$id"
          params={{ id: String(device.deviceId) }}
          className="font-semibold break-all hover:underline"
        >
          {device.name}
        </Link>
        <span className="shrink-0 text-sm text-muted-foreground">{summary}</span>
      </div>
      <div className="flex">
        <PresenceTrack
          ariaLabel={`${device.name}: ${summary.toLowerCase()}`}
          cells={device.buckets.map((online, index) =>
            presenceCell(online, list.watchedSeconds[index] ?? 0),
          )}
        />
      </div>
    </div>
  )
}

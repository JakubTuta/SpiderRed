import type { Device } from '@/api/generated/Device'
import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { Rule } from '@/api/generated/Rule'
import { GlossaryTip } from '@/components/layout/glossary-tip'
import { HelpTip } from '@/components/layout/help-tip'
import { EmptyState, ErrorState, LoadingRows } from '@/components/layout/state-views'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent } from '@/components/ui/card'
import { BlockDeviceDialog } from '@/features/blocking/block-device-dialog'
import { deviceRuleBadge } from '@/features/blocking/rule-text'
import { useBlocking, useRules } from '@/features/blocking/use-blocking'
import { timeAgo } from '@/lib/format'

import { kindIcons, kindLabels } from './device-kind'
import { linkSentence } from './link-text'
import { MergeDeviceDialog } from './merge-device-dialog'
import { RenameDeviceDialog } from './rename-device-dialog'
import { useDevices } from './use-devices'

/** Everything SpiderRed has seen on the network. */
export function DeviceList() {
  const devices = useDevices()
  const rules = useRules()
  const blocking = useBlocking()
  const blocked = new Map(
    (rules.data ?? []).flatMap((rule) =>
      rule.subject.kind === 'device' ? [[rule.subject.deviceId, rule] as const] : [],
    ),
  )

  return (
    <section aria-labelledby="devices-heading" className="space-y-4">
      <div>
        <h2 id="devices-heading" className="text-2xl font-semibold tracking-tight">
          Devices
        </h2>
        <p className="text-sm text-muted-foreground">
          Phones, TVs, computers and other things connected to your network. Unless Search my
          network is on, a device shows up only after this PC has talked to it.
        </p>
      </div>

      {devices.isPending ? <LoadingRows /> : null}
      {devices.isError ? (
        <ErrorState message={devices.error.message} onRetry={() => void devices.refetch()} />
      ) : null}
      {devices.isSuccess && devices.data.length === 0 ? (
        <EmptyState title="No devices yet">
          Devices appear here as soon as this PC connects to your network.
        </EmptyState>
      ) : null}
      {devices.isSuccess && devices.data.length > 0 ? (
        <ul className="space-y-3">
          {devices.data.map((device) => (
            <li key={device.id}>
              <DeviceCard
                device={device}
                rule={blocked.get(device.id) ?? null}
                blocking={blocking.data}
              />
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  )
}

function DeviceCard({
  device,
  rule,
  blocking,
}: {
  device: Device
  rule: Rule | null
  blocking: BlockingStatus | undefined
}) {
  const badge = rule === null ? null : deviceRuleBadge(rule, blocking)
  return (
    <Card>
      <CardContent className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <DeviceIcon device={device} />
            <h3 className="font-medium">{device.name}</h3>
            {device.userName === null &&
            !device.isRouter &&
            !device.isThisPc &&
            device.discoveredName !== null ? (
              <HelpTip label="Where does this name come from?">
                The device told SpiderRed its own name. You can rename it any time.
              </HelpTip>
            ) : null}
            {device.isRouter ? <Badge variant="secondary">Router</Badge> : null}
            {device.isThisPc ? <Badge variant="secondary">This PC</Badge> : null}
            {badge === null ? null : (
              <Badge variant={badge.solid ? 'default' : 'secondary'}>{badge.text}</Badge>
            )}
            {device.usesPrivateAddress ? (
              <Badge variant="outline">
                Private address
                <GlossaryTip term="private-address" />
              </Badge>
            ) : null}
          </div>
          <p className="text-sm">
            <span className="font-medium">{device.online ? 'Online' : 'Not seen right now'}</span>
            <span className="text-muted-foreground">
              {device.online ? '' : `, last seen ${timeAgo(device.lastSeen)}`}
            </span>{' '}
            <GlossaryTip term="online" />
          </p>
          <KindLine device={device} />
          {device.link === null ? null : (
            <p className="text-sm">
              {linkSentence(device.link)} <GlossaryTip term="wifi-band" />
            </p>
          )}
          {device.model !== null ? (
            <p className="text-sm text-muted-foreground">Model: {device.model}</p>
          ) : null}
          <p className="text-sm break-all text-muted-foreground">
            {device.ips.length > 0 ? device.ips.join(', ') : 'No address known'}
          </p>
          <p className="text-xs break-all text-muted-foreground">
            Hardware address: {device.mac} <GlossaryTip term="hardware-address" />
          </p>
          {device.otherMacs.length > 0 ? (
            <p className="text-xs break-all text-muted-foreground">
              Also seen as: {device.otherMacs.join(', ')}
            </p>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-2">
          <RenameDeviceDialog device={device} />
          {device.isRouter || device.isThisPc ? null : (
            <>
              {rule === null ? <BlockDeviceDialog device={device} /> : null}
              <MergeDeviceDialog device={device} />
            </>
          )}
        </div>
      </CardContent>
    </Card>
  )
}

function DeviceIcon({ device }: { device: Device }) {
  const Icon = kindIcons[device.kind]
  return <Icon className="size-4 text-muted-foreground" aria-hidden="true" />
}

/** "Made by Samsung · Looks like a phone": what SpiderRed worked out about the device. */
function KindLine({ device }: { device: Device }) {
  const parts: string[] = []
  if (device.vendor !== null) parts.push(`Made by ${device.vendor}`)
  if (!device.isRouter && !device.isThisPc) {
    parts.push(
      device.kind === 'unknown' ? 'Type unknown' : `Looks like a ${kindLabels[device.kind]}`,
    )
  }
  if (parts.length === 0) return null

  return (
    <p className="text-sm text-muted-foreground">
      {parts.join(' · ')}{' '}
      <HelpTip label="How does SpiderRed guess?">
        SpiderRed looks at who made the device&apos;s network chip and at what the device says about
        itself. It can be wrong. You can always rename a device.
      </HelpTip>
    </p>
  )
}

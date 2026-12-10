import { Link } from '@tanstack/react-router'

import type { Device } from '@/api/generated/Device'
import type { Rule } from '@/api/generated/Rule'
import { HelpTip } from '@/components/layout/help-tip'
import { Button } from '@/components/ui/button'
import { BlockDeviceDialog } from '@/features/blocking/block-device-dialog'

import { kindIcons, kindLabels } from './device-kind'
import { MergeDeviceDialog } from './merge-device-dialog'
import { RenameDeviceDialog } from './rename-device-dialog'

/** The rule that blocks `deviceId`, if there is one. */
export function deviceRuleOf(rules: readonly Rule[] | undefined, deviceId: number): Rule | null {
  return (
    rules?.find((rule) => rule.subject.kind === 'device' && rule.subject.deviceId === deviceId) ??
    null
  )
}

/** Rename, block and combine: what a person can do with one device. */
export function DeviceActions({ device, rule }: { device: Device; rule: Rule | null }) {
  return (
    <>
      <RenameDeviceDialog device={device} />
      {device.isRouter || device.isThisPc ? null : (
        <>
          {rule === null ? (
            <BlockDeviceDialog device={device} />
          ) : (
            <Button variant="outline" size="sm" asChild>
              <Link to="/protection" aria-label={`Edit rule for ${device.name}`}>
                Edit rule
              </Link>
            </Button>
          )}
          <MergeDeviceDialog device={device} />
        </>
      )}
    </>
  )
}

export function DeviceIcon({ device }: { device: Device }) {
  const Icon = kindIcons[device.kind]
  return <Icon className="size-4 text-muted-foreground" aria-hidden="true" />
}

/** "Made by Samsung · Looks like a phone": what SpiderRed worked out about the device. */
export function KindLine({ device }: { device: Device }) {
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

import { Link } from '@tanstack/react-router'
import { useState } from 'react'

import type { Device } from '@/api/generated/Device'
import { buttonStyles, Button } from '@/components/kit/button'
import { Icon } from '@/components/kit/icon'
import { Chip, Fact, Facts, Stat, StatusDot, Tile } from '@/components/kit/labels'
import { Notice } from '@/components/kit/messages'
import { Card } from '@/components/kit/surfaces'
import { plural } from '@/lib/format'

import { kindIconNames, kindLabels } from './device-kind'
import { connectionText, firstSeenText, kindText, makerText, statusText } from './device-text'
import { inFilter } from './filter-devices'
import { isNewDevice } from './new-devices'
import type { MapNode } from './map-layout'
import { NetworkSearch } from './network-search'
import { RenameDeviceDialog } from './rename-device-dialog'

function PanelHeader({
  icon,
  title,
  children,
  onClose,
}: {
  icon: Parameters<typeof Tile>[0]['icon']
  title: string
  children?: React.ReactNode
  onClose?: () => void
}) {
  return (
    <div className="flex items-start gap-3.5">
      <Tile icon={icon} size={52} />
      <div className="min-w-0 flex-1">
        <h2 className="text-[22px] leading-tight font-semibold tracking-tight break-words">
          {title}
        </h2>
        {children}
      </div>
      {onClose ? (
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          icon="x"
          aria-label="Close details"
          onClick={onClose}
        />
      ) : null}
    </div>
  )
}

/** What SpiderRed knows about the picked device, and the two things most people do next. */
export function DevicePanel({
  device,
  now,
  onClose,
}: {
  device: Device
  now: Date
  onClose: () => void
}) {
  const [renaming, setRenaming] = useState(false)
  const fresh = isNewDevice(device, now)
  return (
    <Card className="flex flex-col gap-4 p-6">
      <PanelHeader icon={kindIconNames[device.kind]} title={device.name} onClose={onClose}>
        <p className="mt-1.5 flex items-center gap-2 text-sm text-text2">
          <StatusDot online={device.online} />
          {statusText(device, now)}
        </p>
      </PanelHeader>
      <Facts>
        <Fact label="Kind">{kindText(device)}</Fact>
        <Fact label="Made by">{makerText(device)}</Fact>
        <Fact label="Connection">{connectionText(device)}</Fact>
        <Fact label="Address">{device.ips[0] ?? 'No address known'}</Fact>
        <Fact label="First seen">{firstSeenText(device.firstSeen, now)}</Fact>
      </Facts>
      {fresh ? (
        <Notice tone="neutral" icon="sparkle">
          New today. If it&apos;s yours, give it a name.
        </Notice>
      ) : null}
      <div className="flex flex-col gap-2.5">
        <Link
          to="/devices/$id"
          params={{ id: String(device.id) }}
          className={buttonStyles({ variant: 'primary' })}
        >
          Open the device page
          <Icon name="arrow" size={18} />
        </Link>
        <Button
          icon="pencil"
          onClick={() => {
            setRenaming(true)
          }}
        >
          Rename
        </Button>
      </div>
      <RenameDeviceDialog device={device} open={renaming} onOpenChange={setRenaming} />
    </Card>
  )
}

/** A dot that stands for several devices: who is in it, and a way to pick one. */
export function GroupPanel({
  node,
  now,
  onPick,
  onClose,
}: {
  node: MapNode
  now: Date
  onPick: (device: Device) => void
  onClose: () => void
}) {
  const online = node.devices.filter((device) => device.online).length
  return (
    <Card className="flex flex-col gap-4 p-6">
      <PanelHeader icon={kindIconNames[node.kind]} title={node.label} onClose={onClose}>
        <p className="mt-1.5 text-sm text-text2">
          {plural(node.devices.length, 'device')} · {String(online)} online
        </p>
      </PanelHeader>
      <p className="text-sm text-text2">
        {node.reason === 'maybeOne'
          ? `These may be one ${kindLabels[node.kind]} that shows up more than once, because it uses a private address. Open one and choose “Same device as…” to combine them.`
          : 'They are shown as one dot to keep the map tidy. Pick one to see it.'}
      </p>
      <ul className="flex max-h-80 flex-col overflow-y-auto">
        {node.devices.map((device) => (
          <li key={device.id}>
            <button
              type="button"
              onClick={() => {
                onPick(device)
              }}
              className="flex w-full items-center gap-3 rounded-xl px-2 py-2.5 text-left hover:bg-hover"
            >
              <StatusDot online={device.online} />
              <span className="min-w-0 flex-1">
                <span className="block truncate font-medium">{device.name}</span>
                <span className="block text-[13px] text-muted-foreground">
                  {statusText(device, now)}
                </span>
              </span>
              <Icon name="chevR" size={16} className="text-muted-foreground" />
            </button>
          </li>
        ))}
      </ul>
    </Card>
  )
}

/** The side panel when nothing is picked: how many devices, what is new, and the search. */
export function OverviewPanel({
  devices,
  now,
  onPick,
}: {
  devices: readonly Device[]
  now: Date
  onPick: (device: Device) => void
}) {
  const online = devices.filter((device) => device.online).length
  const fresh = devices.filter((device) => inFilter(device, 'new', now))
  return (
    <Card className="flex flex-col gap-4 p-6">
      <h2 className="text-[22px] leading-tight font-semibold tracking-tight">At a glance</h2>
      <div className="grid grid-cols-3 gap-3">
        <Stat value={online} label="Online" />
        <Stat value={devices.length - online} label="Away" />
        <Stat value={fresh.length} label="New this week" />
      </div>
      {fresh.length > 0 ? (
        <div className="flex flex-col gap-1">
          <h3 className="text-sm font-semibold">New this week</h3>
          <ul>
            {fresh.map((device) => (
              <li key={device.id}>
                <button
                  type="button"
                  onClick={() => {
                    onPick(device)
                  }}
                  className="flex w-full items-center gap-3 rounded-xl px-2 py-2.5 text-left hover:bg-hover"
                >
                  <span className="min-w-0 flex-1 truncate font-medium">{device.name}</span>
                  <Chip tone="new">New</Chip>
                </button>
              </li>
            ))}
          </ul>
        </div>
      ) : (
        <p className="text-sm text-muted-foreground">
          Pick a device on the map or in the list to see more about it.
        </p>
      )}
      <NetworkSearch />
    </Card>
  )
}

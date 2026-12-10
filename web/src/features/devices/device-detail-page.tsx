import { Link } from '@tanstack/react-router'
import { ArrowLeft } from 'lucide-react'
import { useId, useState, type ReactNode } from 'react'

import { ApiError } from '@/api/client'
import type { DeviceDetail } from '@/api/generated/DeviceDetail'
import type { HistoryRange } from '@/api/generated/HistoryRange'
import { GlossaryTip } from '@/components/layout/glossary-tip'
import { EmptyState, ErrorState, LoadingRows, Query } from '@/components/layout/state-views'
import { Badge } from '@/components/ui/badge'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { deviceRuleBadge } from '@/features/blocking/rule-text'
import { useBlocking, useRules } from '@/features/blocking/use-blocking'
import { DevicePresenceStrip, PresenceLegend } from '@/features/history/device-presence'
import { availableRanges, fitRange, parseRange, rangePhrase } from '@/features/history/ranges'
import { useDeviceHistory } from '@/features/history/use-history'
import { DeviceNames } from '@/features/lookups/device-lookups'
import { useSettings } from '@/features/settings/use-settings'
import { formatDateTime, timeAgo } from '@/lib/format'

import { kindLabels } from './device-kind'
import { DeviceActions, DeviceIcon, deviceRuleOf, KindLine } from './device-parts'
import { parseDeviceId, saidText, serviceText, SOURCE_TEXT } from './device-text'
import { linkSentence } from './link-text'
import { useDevice } from './use-devices'

/** Everything SpiderRed knows about one device, and what a person can do with it. */
export function DeviceDetailPage({ id }: { id: string }) {
  const deviceId = parseDeviceId(id)
  return (
    <section aria-label="Device" className="space-y-4">
      <Link
        to="/devices"
        className="inline-flex items-center gap-1 rounded-sm text-sm font-medium text-muted-foreground hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
      >
        <ArrowLeft aria-hidden="true" className="size-4" />
        All devices
      </Link>
      {deviceId === null ? <NotFound /> : <Loaded id={deviceId} />}
    </section>
  )
}

function NotFound() {
  return (
    <EmptyState title="We cannot find this device">
      It may have been combined with another device. Go back to the list to see every device.
    </EmptyState>
  )
}

function Loaded({ id }: { id: number }) {
  const detail = useDevice(id)
  if (detail.isPending) return <LoadingRows />
  if (detail.isError) {
    if (detail.error instanceof ApiError && detail.error.status === 404) return <NotFound />
    return <ErrorState message={detail.error.message} onRetry={() => void detail.refetch()} />
  }
  return <Page detail={detail.data} />
}

function Page({ detail }: { detail: DeviceDetail }) {
  const { device } = detail
  const rules = useRules()
  const blocking = useBlocking()
  const rule = deviceRuleOf(rules.data, device.id)
  const badge = rule === null ? null : deviceRuleBadge(rule, blocking.data)
  const [wanted, setWanted] = useState<HistoryRange>('day')
  const settings = useSettings()
  const range = fitRange(wanted, settings.data?.historyDays ?? 30)
  // Names are kept by the hour and the day, so there is no range of minutes.
  const choices = availableRanges(settings.data?.historyDays ?? 30).filter(
    (choice) => choice.value !== 'hour',
  )
  const watched = !device.isRouter && !device.isThisPc

  return (
    <div className="space-y-4">
      <div className="space-y-2">
        <div className="flex flex-wrap items-center gap-2">
          <DeviceIcon device={device} />
          <h2 className="text-2xl font-semibold tracking-tight">{device.name}</h2>
          {device.isRouter ? <Badge variant="secondary">Router</Badge> : null}
          {device.isThisPc ? <Badge variant="secondary">This PC</Badge> : null}
          {badge === null ? null : (
            <Badge variant={badge.solid ? 'default' : 'secondary'}>{badge.text}</Badge>
          )}
        </div>
        <p className="text-sm">
          <span className="font-medium">{device.online ? 'Online now' : 'Not seen right now'}</span>
          <span className="text-muted-foreground">
            {device.online ? '' : `, last seen ${timeAgo(device.lastSeen)}`}
          </span>{' '}
          <GlossaryTip term="online" />
        </p>
        <KindLine device={device} />
        <div className="flex flex-wrap gap-2">
          <DeviceActions device={device} rule={rule} />
        </div>
      </div>

      <Panel title="About this device">
        <Facts device={device} />
      </Panel>
      <Panel title="Addresses">
        <Addresses device={device} />
      </Panel>
      <Panel title="What the device told SpiderRed">
        <Said detail={detail} />
      </Panel>
      {watched ? (
        <>
          <ToggleGroup
            type="single"
            variant="outline"
            size="sm"
            value={range}
            aria-label="How far back to look"
            onValueChange={(value) => {
              // Clicking the choice that is already picked sends an empty value. Keep the choice.
              if (value !== '') setWanted(parseRange(value))
            }}
          >
            {choices.map((choice) => (
              <ToggleGroupItem key={choice.value} value={choice.value}>
                {choice.label}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
          <Panel title="When it was online">
            <Presence id={device.id} name={device.name} range={range} />
          </Panel>
          <Panel title="Websites it asked for">
            <p className="mb-3 text-sm text-muted-foreground">
              Names the device asked this PC for {rangePhrase(range)}. This needs the home name
              server, which you can switch on under{' '}
              <Link to="/protection" className="font-medium underline underline-offset-4">
                Protection
              </Link>
              .
            </p>
            <DeviceNames deviceId={device.id} name={device.name} range={range} />
          </Panel>
        </>
      ) : null}
    </div>
  )
}

function Panel({ title, children }: { title: string; children: ReactNode }) {
  const titleId = useId()
  return (
    <Card role="region" aria-labelledby={titleId}>
      <CardHeader>
        <CardTitle>
          <h3 id={titleId}>{title}</h3>
        </CardTitle>
      </CardHeader>
      <CardContent>{children}</CardContent>
    </Card>
  )
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex flex-wrap gap-x-3">
      <dt className="w-40 shrink-0 text-muted-foreground">{label}</dt>
      <dd className="min-w-0 flex-1 break-words">{children}</dd>
    </div>
  )
}

function Facts({ device }: { device: DeviceDetail['device'] }) {
  return (
    <dl className="space-y-1 text-sm">
      <Fact label="Name shown">{device.name}</Fact>
      {device.userName === null ? null : <Fact label="Name you gave">{device.userName}</Fact>}
      {device.discoveredName === null ? null : (
        <Fact label="Name it gave itself">{device.discoveredName}</Fact>
      )}
      {device.model === null ? null : <Fact label="Model">{device.model}</Fact>}
      {device.vendor === null ? null : <Fact label="Made by">{device.vendor}</Fact>}
      {device.isRouter || device.isThisPc ? null : (
        <Fact label="Looks like">
          {device.kind === 'unknown' ? 'We cannot tell' : `A ${kindLabels[device.kind]}`}
        </Fact>
      )}
      {device.link === null ? null : (
        <Fact label="How it is connected">
          {linkSentence(device.link)} <GlossaryTip term="wifi-band" />
        </Fact>
      )}
      <Fact label="First seen">{formatDateTime(device.firstSeen)}</Fact>
      <Fact label="Last seen">
        {device.online
          ? 'Right now'
          : `${timeAgo(device.lastSeen)}, ${formatDateTime(device.lastSeen)}`}
      </Fact>
    </dl>
  )
}

function Addresses({ device }: { device: DeviceDetail['device'] }) {
  return (
    <dl className="space-y-1 text-sm">
      <Fact label="Network address">
        {device.ips.length > 0 ? device.ips.join(', ') : 'No address known'}{' '}
        <GlossaryTip term="ip-address" />
      </Fact>
      <Fact label="Hardware address">
        {device.mac} <GlossaryTip term="hardware-address" />
      </Fact>
      {device.otherMacs.length > 0 ? (
        <Fact label="Also seen as">{device.otherMacs.join(', ')}</Fact>
      ) : null}
      {device.usesPrivateAddress ? (
        <Fact label="Private address">
          This device uses a random hardware address, so it may show up more than once.{' '}
          <GlossaryTip term="private-address" />
        </Fact>
      ) : null}
    </dl>
  )
}

function Said({ detail }: { detail: DeviceDetail }) {
  if (detail.sources.length === 0 && detail.services.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        The device has not said anything about itself yet. It answers when &ldquo;Search my
        network&rdquo; is on and the device is awake. Many devices never answer.
      </p>
    )
  }
  return (
    <div className="space-y-3 text-sm">
      {detail.sources.length > 0 ? (
        <ul aria-label="What the device said" className="space-y-1">
          {detail.sources.map((said) => (
            <li key={said.source}>
              <span className="font-medium">{SOURCE_TEXT[said.source].label}:</span>{' '}
              {saidText(said)}
              <p className="text-xs text-muted-foreground">{SOURCE_TEXT[said.source].how}</p>
            </li>
          ))}
        </ul>
      ) : null}
      {detail.services.length > 0 ? (
        <div>
          <p className="font-medium">What it offers on the network</p>
          <ul aria-label="What the device offers" className="list-disc pl-5">
            {detail.services.map((service) => (
              <li key={service}>{serviceText(service)}</li>
            ))}
          </ul>
        </div>
      ) : null}
    </div>
  )
}

function Presence({ id, name, range }: { id: number; name: string; range: HistoryRange }) {
  const history = useDeviceHistory(range)
  return (
    <Query result={history}>
      {(list) => {
        const device = list.items.find((item) => item.deviceId === id)
        if (device === undefined) {
          return (
            <p className="text-sm text-muted-foreground">
              {name} was not seen online {rangePhrase(range)}.
            </p>
          )
        }
        return (
          <div className="space-y-3">
            <DevicePresenceStrip device={device} list={list} />
            <PresenceLegend />
          </div>
        )
      }}
    </Query>
  )
}

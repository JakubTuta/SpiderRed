import { getRouteApi, Link } from '@tanstack/react-router'
import { useState, type SyntheticEvent } from 'react'

import { ApiError } from '@/api/client'
import type { DeviceDetail } from '@/api/generated/DeviceDetail'
import { Button, linkStyles, TextLink } from '@/components/kit/button'
import { TextField } from '@/components/kit/controls'
import { Legend, LegendItem, PresenceTrack, Swatch } from '@/components/kit/charts'
import { Disclosure } from '@/components/kit/disclosure'
import { GlossaryTip } from '@/components/kit/help-tip'
import { Icon } from '@/components/kit/icon'
import { Chip, Fact, FactCard, Facts, StatusDot, Tile } from '@/components/kit/labels'
import { Unavailable } from '@/components/kit/messages'
import { EmptyState, ErrorState, LoadingRows, Query } from '@/components/kit/states'
import { Card, PageColumn, Section, SectionHeader } from '@/components/kit/surfaces'
import { RuleButton } from '@/features/blocking/rule-button'
import { deviceRuleBadge } from '@/features/blocking/rule-text'
import { useBlocking, useRules } from '@/features/blocking/use-blocking'
import { NamedLookupRows } from '@/features/lookups/lookup-rows'
import { useDeviceLookups, useLookupSensor } from '@/features/lookups/use-lookups'
import { useDeviceHistory } from '@/features/history/use-history'
import { formatDateTime, plural, timeAgo } from '@/lib/format'
import { useNow } from '@/lib/use-now'

import { kindIconNames } from './device-kind'
import { deviceRuleOf } from './device-rule'
import {
  connectionText,
  firstSeenText,
  kindText,
  makerText,
  parseDeviceId,
  saidText,
  serviceText,
  SOURCE_TEXT,
  statusText,
} from './device-text'
import { MergeDeviceDialog } from './merge-device-dialog'
import { NAME_MAX, nameToSave } from './rename-device-dialog'
import { presenceDays } from './presence-days'
import { ThisPcCards } from './this-pc-cards'
import { useDevice, useRenameDevice } from './use-devices'

const route = getRouteApi('/devices/$id')

/** Everything SpiderRed knows about one device, and what a person can do with it. */
export function DevicePage({ id }: { id: string }) {
  const deviceId = parseDeviceId(id)
  return (
    <PageColumn className="max-w-[960px]">
      <Link to="/devices" className={`${linkStyles} self-start`}>
        <Icon name="chevL" size={18} />
        Devices
      </Link>
      {deviceId === null ? <NotFound /> : <Loaded id={deviceId} />}
    </PageColumn>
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
  const watched = !device.isRouter && !device.isThisPc
  return (
    <>
      <Header detail={detail} />
      <About detail={detail} />
      {watched ? (
        <>
          <Presence id={device.id} name={device.name} />
          <Lookups id={device.id} name={device.name} />
        </>
      ) : null}
      {device.isThisPc ? <ThisPcCards /> : null}
      <Technical detail={detail} />
    </>
  )
}

function Header({ detail }: { detail: DeviceDetail }) {
  const { device } = detail
  const now = useNow()
  const { rename } = route.useSearch()
  const [renaming, setRenaming] = useState(rename === true)
  const [merging, setMerging] = useState(false)
  const rules = useRules()
  const blocking = useBlocking()
  const rule = deviceRuleOf(rules.data, device.id)
  const badge = rule === null ? null : deviceRuleBadge(rule, blocking.data)
  const locked = device.isRouter || device.isThisPc

  return (
    <Section className="flex-row flex-wrap items-center gap-6 p-7 sm:px-8">
      <Tile icon={kindIconNames[device.kind]} size={76} className="rounded-[22px]" />
      <div className="flex min-w-[260px] flex-1 flex-col gap-2">
        {renaming ? (
          <RenameInline
            device={device}
            onDone={() => {
              setRenaming(false)
            }}
          />
        ) : (
          <h1 className="text-4xl leading-tight font-semibold tracking-tight break-words">
            {device.name}
          </h1>
        )}
        <p className="flex flex-wrap items-center gap-2.5 text-text2">
          <StatusDot online={device.online} />
          {statusText(device, now)}
          <GlossaryTip term="online" />
          {device.isRouter ? <Chip>Router</Chip> : null}
          {device.isThisPc ? <Chip>This PC</Chip> : null}
          {badge === null ? null : (
            <Chip tone={badge.solid ? 'warn' : 'neutral'} icon={badge.solid ? 'ban' : undefined}>
              {badge.text}
            </Chip>
          )}
        </p>
      </div>
      <div className="flex basis-full flex-wrap gap-2.5">
        <Button
          icon="pencil"
          aria-label={`Rename ${device.name}`}
          onClick={() => {
            setRenaming(true)
          }}
        >
          Rename
        </Button>
        <Button
          icon="merge"
          disabled={locked}
          aria-label={`Same device as… (${device.name})`}
          onClick={() => {
            setMerging(true)
          }}
        >
          Same device as…
        </Button>
        {locked ? (
          <Button icon="ban" disabled>
            Stop its internet…
          </Button>
        ) : rule === null ? (
          <RuleButton
            preset={{ kind: 'device', deviceId: device.id }}
            label="Stop its internet…"
            ariaLabel={`Block internet for ${device.name}`}
            size="md"
            icon="ban"
          />
        ) : (
          <TextLink
            to="/blocking"
            aria-label={`Edit rule for ${device.name}`}
            className="self-center"
          >
            Edit its rule
          </TextLink>
        )}
      </div>
      <MergeDeviceDialog device={device} open={merging} onOpenChange={setMerging} />
    </Section>
  )
}

function RenameInline({ device, onDone }: { device: DeviceDetail['device']; onDone: () => void }) {
  const [name, setName] = useState(device.userName ?? '')
  const rename = useRenameDevice()
  const save = (newName: string | null) => {
    rename.mutate({ id: device.id, name: newName }, { onSuccess: onDone })
  }
  const submit = (event: SyntheticEvent) => {
    event.preventDefault()
    save(nameToSave(name))
  }
  return (
    <form onSubmit={submit} className="flex flex-col gap-2.5">
      <label htmlFor="device-name" className="text-sm font-semibold">
        Device name
      </label>
      <div className="flex flex-wrap gap-2.5">
        <TextField
          id="device-name"
          ref={focusOnMount}
          autoComplete="off"
          maxLength={NAME_MAX}
          value={name}
          onChange={(event) => {
            setName(event.target.value)
          }}
          className="h-12 min-w-[220px] flex-1 text-lg"
        />
        <Button type="submit" variant="primary" disabled={rename.isPending} className="h-12">
          Save
        </Button>
        <Button className="h-12" onClick={onDone}>
          Cancel
        </Button>
      </div>
      {device.userName === null ? null : (
        <button
          type="button"
          className={`${linkStyles} self-start bg-transparent p-0`}
          disabled={rename.isPending}
          onClick={() => {
            save(null)
          }}
        >
          Use the device&apos;s own name
        </button>
      )}
      {rename.isError ? (
        <p role="alert" className="text-sm text-warn">
          {rename.error.message}
        </p>
      ) : null}
    </form>
  )
}

function About({ detail }: { detail: DeviceDetail }) {
  const { device } = detail
  const now = useNow()
  const kindSource =
    device.isRouter || device.isThisPc
      ? null
      : detail.sources.length > 0
        ? 'From how it introduced itself'
        : device.vendor !== null
          ? 'From its network chip'
          : 'A guess, we have little to go on'
  return (
    <Section aria-label="About this device">
      <SectionHeader title="About" />
      <div className="grid grid-cols-[repeat(auto-fit,minmax(190px,1fr))] gap-3.5">
        <FactCard label="Kind" value={kindText(device)} source={kindSource} />
        <FactCard
          label="Made by"
          value={makerText(device)}
          source={device.vendor === null ? null : 'From its network chip'}
        />
        <FactCard
          label={
            <>
              Connection <GlossaryTip term="wifi-band" />
            </>
          }
          value={connectionText(device)}
          source={device.link === null ? "Your router doesn't say" : 'As your router says'}
        />
        <FactCard
          label="First seen"
          value={firstSeenText(device.firstSeen, now)}
          source={`Last seen ${device.online ? 'just now' : timeAgo(device.lastSeen, now)}`}
        />
      </div>
    </Section>
  )
}

const TICKS = ['Midnight', '6:00', 'Noon', '18:00', 'Midnight']

function Presence({ id, name }: { id: number; name: string }) {
  const history = useDeviceHistory('week')
  const now = useNow()
  return (
    <Section aria-label="When it was home this week">
      <SectionHeader
        title="When was it home this week?"
        hint="SpiderRed sees a device when it answers on your network. A phone that sleeps to save power can look away for a while."
      />
      <Query result={history}>
        {(list) => {
          const presence = list.items.find((item) => item.deviceId === id)
          if (presence === undefined) {
            return (
              <p className="text-sm text-muted-foreground">
                {name} was not seen at home this week, or it is not one of the 50 devices that were
                home longest.
              </p>
            )
          }
          const days = presenceDays(list, presence.buckets, now)
          const homeHours = days.reduce((sum, day) => sum + day.homeHours, 0)
          return (
            <>
              <p className="text-text2">
                {homeHours === 0
                  ? 'Not home for a whole hour in the days SpiderRed was watching.'
                  : `Home for about ${plural(homeHours, 'hour')} in the last 7 days.`}
              </p>
              <div className="flex flex-col gap-2.5">
                {days.map((day) => (
                  <div key={day.label} className="flex items-center gap-4">
                    <span className="w-24 shrink-0 text-sm text-text2">{day.label}</span>
                    <PresenceTrack
                      cells={day.cells}
                      ariaLabel={`${day.label}: home for ${plural(day.homeHours, 'hour')}`}
                    />
                  </div>
                ))}
                <div
                  aria-hidden="true"
                  className="flex justify-between pl-28 text-[13px] text-muted-foreground"
                >
                  {TICKS.map((tick, index) => (
                    <span key={index}>{tick}</span>
                  ))}
                </div>
              </div>
              <Legend>
                <LegendItem swatch={<Swatch className="bg-chart" />}>At home</LegendItem>
                <LegendItem swatch={<Swatch className="bg-track" />}>Away</LegendItem>
                <LegendItem swatch={<Swatch className="border border-border hatch" />}>
                  Not measured: SpiderRed wasn&apos;t running
                </LegendItem>
              </Legend>
            </>
          )
        }}
      </Query>
    </Section>
  )
}

function Lookups({ id, name }: { id: number; name: string }) {
  const sensor = useLookupSensor()
  const names = useDeviceLookups(id, 'week', true)
  const off = sensor.isSuccess && sensor.data.state === 'off'
  return (
    <Section aria-label="What it looked up most">
      <SectionHeader
        title="What did it look up most?"
        hint="This week. SpiderRed counts the website names a device asks for. It never sees what was on the page."
      />
      <Query result={names}>
        {(list) =>
          list.items.length > 0 ? (
            <NamedLookupRows items={list.items} otherLookups={list.otherLookups} />
          ) : off ? (
            <Unavailable title="The home name server is off">
              Websites a device asks for are counted only while it is on. You can switch it on under{' '}
              <TextLink to="/blocking" className="inline">
                Blocking
              </TextLink>
              .
            </Unavailable>
          ) : (
            <p className="text-sm text-muted-foreground">
              No names were saved for {name} this week.
            </p>
          )
        }
      </Query>
    </Section>
  )
}

function Technical({ detail }: { detail: DeviceDetail }) {
  const { device } = detail
  return (
    <Card>
      <Disclosure title="Technical details">
        <Facts className="pt-1">
          <Fact label="Name shown">{device.name}</Fact>
          {device.userName === null ? null : <Fact label="Name you gave">{device.userName}</Fact>}
          {device.discoveredName === null ? null : (
            <Fact label="Name it gave itself">{device.discoveredName}</Fact>
          )}
          {device.model === null ? null : <Fact label="Model">{device.model}</Fact>}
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
          {device.link?.kind === 'wifi' && device.link.signalDbm !== null ? (
            <Fact label="Signal">{String(device.link.signalDbm)} dBm</Fact>
          ) : null}
          <Fact label="First seen">{formatDateTime(device.firstSeen)}</Fact>
          <Fact label="Last seen">
            {device.online
              ? 'Right now'
              : `${timeAgo(device.lastSeen)}, ${formatDateTime(device.lastSeen)}`}
          </Fact>
        </Facts>
        <Said detail={detail} />
      </Disclosure>
    </Card>
  )
}

function Said({ detail }: { detail: DeviceDetail }) {
  if (detail.sources.length === 0 && detail.services.length === 0) {
    return (
      <p className="mt-5 text-sm text-muted-foreground">
        The device has not said anything about itself yet. It answers when &ldquo;Search my
        network&rdquo; is on and the device is awake. Many devices never answer.
      </p>
    )
  }
  return (
    <div className="mt-5 flex flex-col gap-4 text-sm">
      {detail.sources.length > 0 ? (
        <div>
          <h3 className="font-semibold">What the device told SpiderRed</h3>
          <ul aria-label="What the device said" className="mt-1.5 flex flex-col gap-2">
            {detail.sources.map((said) => (
              <li key={said.source}>
                <span className="font-medium">{SOURCE_TEXT[said.source].label}:</span>{' '}
                {saidText(said)}
                <p className="text-[13px] text-muted-foreground">{SOURCE_TEXT[said.source].how}</p>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {detail.services.length > 0 ? (
        <div>
          <h3 className="font-semibold">What it offers on the network</h3>
          <ul aria-label="What the device offers" className="mt-1.5 list-disc pl-5">
            {detail.services.map((service) => (
              <li key={service}>{serviceText(service)}</li>
            ))}
          </ul>
        </div>
      ) : null}
    </div>
  )
}

/** Puts the cursor in a field that was opened by a click, so a person can type at once. */
function focusOnMount(element: HTMLInputElement | null) {
  element?.focus()
}

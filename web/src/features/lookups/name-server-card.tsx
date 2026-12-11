import { useState } from 'react'

import type { DeviceRef } from '@/api/generated/DeviceRef'
import type { DnsCoverage } from '@/api/generated/DnsCoverage'
import type { DnsSensorStatus } from '@/api/generated/DnsSensorStatus'
import { Button } from '@/components/kit/button'
import { OnOffSwitch } from '@/components/kit/controls'
import { Disclosure } from '@/components/kit/disclosure'
import { GlossaryTip, HelpTip } from '@/components/kit/help-tip'
import { Chip, Fact, Facts } from '@/components/kit/labels'
import { AdminLock, Notice } from '@/components/kit/messages'
import { ErrorState, Query } from '@/components/kit/states'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { useBlocking } from '@/features/blocking/use-blocking'
import { kindLabels } from '@/features/devices/device-kind'
import { useSettings, useUpdateSettings } from '@/features/settings/use-settings'
import { formatDuration, timeAgo } from '@/lib/format'

import { statusSentence, tipsFor } from './sensor-text'
import { SetupWizard } from './setup-wizard'
import { useLookupSensor } from './use-lookups'

/**
 * The advanced choice to let other devices ask this PC for names, and how it is going. It is off
 * until set up (ADR-027). Only a Windows administrator may change it.
 */
export function NameServerCard() {
  const settings = useSettings()
  return (
    <Section aria-label="Home name server">
      <Query result={settings}>
        {(current) => <NameServerPanel enabled={current.dnsSensor} />}
      </Query>
    </Section>
  )
}

/** A word for how the home name server is doing. */
export function NameServerStateChip({
  status,
  enabled,
}: {
  status: DnsSensorStatus | undefined
  enabled: boolean
}) {
  if (!enabled) return <Chip tone="line">Off</Chip>
  switch (status?.state) {
    case 'running':
      return status.answering === false || status.problem !== null ? (
        <Chip tone="warn" icon="warn">
          Needs a look
        </Chip>
      ) : (
        <Chip tone="good" icon="check">
          Running
        </Chip>
      )
    case 'stopped':
      return (
        <Chip tone="warn" icon="warn">
          Not working
        </Chip>
      )
    case 'needsService':
      return (
        <Chip tone="warn" icon="warn">
          Needs the helper
        </Chip>
      )
    case 'starting':
    case undefined:
    case 'off':
      return <Chip tone="line">Starting…</Chip>
  }
}

function NameServerPanel({ enabled: saved }: { enabled: boolean }) {
  const update = useUpdateSettings()
  const blocking = useBlocking()
  const sensor = useLookupSensor()
  const [setupOpen, setSetupOpen] = useState(false)
  // Without the helper the setup explains what is missing, so the button stays.
  const adminOnly =
    blocking.isSuccess && blocking.data.state !== 'needsService' && !blocking.data.canChange
  // While a change is being saved, show the new choice right away.
  const enabled = update.isPending ? (update.variables.dnsSensor ?? saved) : saved
  const status = sensor.data
  const tips = enabled && status !== undefined && status.state !== 'off' ? tipsFor(status) : []

  return (
    <>
      <SectionHeader
        title={
          <span className="inline-flex items-center gap-2">
            Home name server
            <GlossaryTip term="home-name-server" />
          </span>
        }
        hint="This PC answers the website-name questions of devices at home. It makes website, device and ad blocking work for them. It passes every question on and never changes an answer."
      >
        <div className="flex items-center gap-3">
          <NameServerStateChip status={status} enabled={enabled} />
          <OnOffSwitch
            checked={enabled}
            label="Home name server"
            disabled={update.isPending || adminOnly}
            onCheckedChange={(on) => {
              update.mutate({ dnsSensor: on })
            }}
          />
        </div>
      </SectionHeader>

      <p role="status" className="text-sm font-medium text-text2">
        {enabled
          ? status === undefined
            ? 'On.'
            : statusSentence(status)
          : 'Off. Devices ask their own name server. It takes a few steps and a change in your router to set up, and you can undo it at any time.'}
      </p>

      {enabled && sensor.isError ? (
        <ErrorState message={sensor.error.message} onRetry={() => void sensor.refetch()} />
      ) : null}
      {enabled && status !== undefined && status.state !== 'off' ? (
        <Facts>
          <Fact label="Devices should use">
            <span className="font-mono">{status.address ?? 'unknown'}</span>
            {status.address === null ? '' : ' (this PC)'}
          </Fact>
          <Fact label="Backup">
            <span className="font-mono">{status.backup ?? 'unknown'}</span>
            {status.backup === null ? '' : ' (your router)'}
          </Fact>
          <Fact label="Passed on">
            {status.lookupsLastHour.toLocaleString('en-US')} lookups in the last hour
          </Fact>
          <Fact label="Last asked">
            {status.lastLookupAt ? timeAgo(status.lastLookupAt) : 'None from another device yet'}
          </Fact>
        </Facts>
      ) : null}

      {tips.map((tip) => (
        <Notice key={tip.id} tone="warn">
          {tip.text}
        </Notice>
      ))}

      {adminOnly ? <AdminLock /> : null}
      {update.isError ? (
        <Notice tone="warn" role="alert" title="We could not save this">
          {update.error.message}
        </Notice>
      ) : null}

      <div className="flex flex-wrap items-center gap-3">
        <Button
          disabled={!enabled && adminOnly}
          onClick={() => {
            setSetupOpen(true)
          }}
        >
          Open the setup guide
        </Button>
        {enabled ? (
          <p className="text-sm text-muted-foreground">
            When you turn it off, change your router back too. Until then, devices use their backup.
          </p>
        ) : null}
      </div>

      {enabled && status !== undefined && status.state !== 'off' ? (
        <Disclosure title="Which devices ask this PC?" className="-mx-[22px] -mb-3">
          <Coverage coverage={status.coverage} />
        </Disclosure>
      ) : null}
      <SetupWizard open={setupOpen} onOpenChange={setSetupOpen} />
    </>
  )
}

/** Below this, devices may simply not have asked yet. */
const ENOUGH_SECONDS = 60 * 60

/** Which devices ask this PC for names, and which seem to go around it. */
function Coverage({ coverage }: { coverage: DnsCoverage }) {
  const asked = coverage.using.length
  return (
    <div className="flex flex-col gap-4">
      {coverage.devicesOnline === 0 ? (
        <p className="text-sm text-muted-foreground">No other devices are online right now.</p>
      ) : (
        <p className="font-semibold">
          {asked} of {coverage.devicesOnline} online{' '}
          {coverage.devicesOnline === 1 ? 'device' : 'devices'} asked this PC.
        </p>
      )}
      <p className="text-sm text-muted-foreground">
        The devices that are online now, over the last 24 hours. Your router and this PC are left
        out.
        {coverage.measuredSeconds < ENOUGH_SECONDS
          ? ` The home name server has only been on for ${formatDuration(coverage.measuredSeconds)} in the last day, so a device may not have asked yet.`
          : ''}
      </p>
      <DeviceGroup title="Asked this PC" devices={coverage.using} />
      <DeviceGroup
        title="Did not ask"
        devices={coverage.notUsing}
        help="These devices may use another name server, or have not reconnected since you changed your router. Turning Wi-Fi off and on again often helps."
      />
      <DeviceGroup
        title="May go around this PC"
        devices={coverage.encryptedDns}
        help="These devices looked up the name of a service that offers encrypted lookups. They probably send most of their lookups there, and SpiderRed cannot see those."
        glossary
      />
    </div>
  )
}

function DeviceGroup({
  title,
  devices,
  help,
  glossary = false,
}: {
  title: string
  devices: DeviceRef[]
  help?: string
  glossary?: boolean
}) {
  if (devices.length === 0) return null
  return (
    <div className="flex flex-col gap-1.5">
      <p className="flex items-center gap-1.5 text-sm font-semibold">
        {title}
        {help ? <HelpTip label={`About: ${title}`}>{help}</HelpTip> : null}
        {glossary ? <GlossaryTip term="encrypted-dns" /> : null}
      </p>
      <ul aria-label={title} className="flex flex-col gap-1 text-sm">
        {devices.map((device) => (
          <li key={device.id}>
            {device.name} <span className="text-muted-foreground">({kindLabels[device.kind]})</span>
          </li>
        ))}
      </ul>
    </div>
  )
}

import { useId } from 'react'

import type { DeviceRef } from '@/api/generated/DeviceRef'
import type { DnsCoverage } from '@/api/generated/DnsCoverage'
import { GlossaryTip } from '@/components/layout/glossary-tip'
import { HelpTip } from '@/components/layout/help-tip'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { kindIcons, kindLabels } from '@/features/devices/device-kind'
import { formatDuration } from '@/lib/format'

/** Below this, devices may simply not have asked yet. */
const ENOUGH_SECONDS = 60 * 60

/** Which devices ask this PC for names, and which seem to go around it. */
export function CoverageCard({ coverage }: { coverage: DnsCoverage }) {
  const titleId = useId()
  const asked = coverage.using.length

  return (
    <Card role="region" aria-labelledby={titleId}>
      <CardHeader>
        <CardTitle className="flex items-center gap-1">
          <span id={titleId}>Which devices ask this PC</span>
          <GlossaryTip term="home-name-server" />
        </CardTitle>
        <p className="text-sm text-muted-foreground">
          The devices that are online now, over the last 24 hours. Your router and this PC are left
          out.
        </p>
      </CardHeader>
      <CardContent className="space-y-4">
        {coverage.devicesOnline === 0 ? (
          <p className="text-sm text-muted-foreground">No other devices are online right now.</p>
        ) : (
          <p className="font-medium">
            {asked} of {coverage.devicesOnline} online{' '}
            {coverage.devicesOnline === 1 ? 'device' : 'devices'} asked this PC.
          </p>
        )}
        {coverage.measuredSeconds < ENOUGH_SECONDS ? (
          <p className="text-sm text-muted-foreground">
            The home name server has only been on for {formatDuration(coverage.measuredSeconds)} in
            the last day. A device may not have asked yet.
          </p>
        ) : null}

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
      </CardContent>
    </Card>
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
    <div className="space-y-1">
      <p className="flex items-center gap-1 text-sm font-medium">
        {title}
        {help ? <HelpTip label={`About: ${title}`}>{help}</HelpTip> : null}
        {glossary ? <GlossaryTip term="encrypted-dns" /> : null}
      </p>
      <ul className="space-y-1 text-sm">
        {devices.map((device) => {
          const Icon = kindIcons[device.kind]
          return (
            <li key={device.id} className="flex items-center gap-2">
              <Icon className="size-4 text-muted-foreground" aria-hidden="true" />
              <span>{device.name}</span>
              <span className="text-muted-foreground">({kindLabels[device.kind]})</span>
            </li>
          )
        })}
      </ul>
    </div>
  )
}

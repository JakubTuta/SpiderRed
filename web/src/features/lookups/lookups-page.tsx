import { useState } from 'react'

import type { DnsSensorStatus } from '@/api/generated/DnsSensorStatus'
import { GlossaryTip } from '@/components/layout/glossary-tip'
import { Query } from '@/components/layout/state-views'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { timeAgo } from '@/lib/format'

import { CoverageCard } from './coverage-card'
import { DeviceLookupsCard } from './device-lookups'
import { statusSentence, tipsFor } from './sensor-text'
import { SetupWizard } from './setup-wizard'
import { useLookupSensor } from './use-lookups'

/** Which devices at home look up which names, when this PC is their name server (ADR-027). */
export function LookupsPage() {
  const sensor = useLookupSensor()
  const [setupOpen, setSetupOpen] = useState(false)

  return (
    <section aria-labelledby="lookups-heading" className="space-y-4">
      <div>
        <h2 id="lookups-heading" className="text-2xl font-semibold tracking-tight">
          Name lookups
        </h2>
        <p className="text-sm text-muted-foreground">
          Before a device opens a website, it asks for the website&apos;s name. When this PC answers
          those questions, SpiderRed can show which device asked for what.
        </p>
      </div>

      <Query result={sensor}>
        {(status) => (
          <>
            <StatusCard
              status={status}
              onSetup={() => {
                setSetupOpen(true)
              }}
            />
            {status.state === 'off' ? null : (
              <>
                <CoverageCard coverage={status.coverage} />
                <DeviceLookupsCard />
              </>
            )}
          </>
        )}
      </Query>

      <SetupWizard open={setupOpen} onOpenChange={setSetupOpen} />
    </section>
  )
}

function StatusCard({ status, onSetup }: { status: DnsSensorStatus; onSetup: () => void }) {
  const tips = status.state === 'off' ? [] : tipsFor(status)

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-1">
          Home name server
          <GlossaryTip term="home-name-server" />
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-3">
        <p role="status" className="text-sm font-medium">
          {statusSentence(status)}
        </p>

        {status.state === 'off' ? (
          <p className="text-sm text-muted-foreground">
            It takes a few steps and a change in your router. You can undo it at any time.
          </p>
        ) : (
          <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
            <dt className="text-muted-foreground">Devices ask this address</dt>
            <dd className="font-mono">{status.address ?? 'unknown'}</dd>
            <dt className="text-muted-foreground">Their backup is</dt>
            <dd className="font-mono">{status.backup ?? 'unknown'}</dd>
            <dt className="text-muted-foreground">Questions in the last hour</dt>
            <dd>{status.lookupsLastHour}</dd>
            <dt className="text-muted-foreground">Last question from another device</dt>
            <dd>{status.lastLookupAt ? timeAgo(status.lastLookupAt) : 'None yet'}</dd>
          </dl>
        )}

        {tips.length > 0 ? (
          <div className="space-y-1">
            <p className="text-sm font-medium">Good to know</p>
            <ul className="list-disc space-y-1 pl-5 text-sm text-muted-foreground">
              {tips.map((tip) => (
                <li key={tip.id}>{tip.text}</li>
              ))}
            </ul>
          </div>
        ) : null}

        <Button variant="outline" size="sm" onClick={onSetup}>
          {status.state === 'off' ? 'Set up…' : 'Show the setup steps'}
        </Button>
      </CardContent>
    </Card>
  )
}

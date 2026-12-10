import { useState } from 'react'

import { GlossaryTip } from '@/components/layout/glossary-tip'
import { ErrorState, Query } from '@/components/layout/state-views'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { useBlocking } from '@/features/blocking/use-blocking'
import { useSettings, useUpdateSettings } from '@/features/settings/use-settings'
import { timeAgo } from '@/lib/format'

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
    <Query result={settings}>{(current) => <NameServerPanel enabled={current.dnsSensor} />}</Query>
  )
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
    <Card>
      <CardHeader>
        <div className="flex items-center justify-between gap-4">
          <CardTitle className="flex items-center gap-2">
            <Label htmlFor="home-name-server" className="text-base">
              Home name server
            </Label>
            <Badge variant="secondary">Advanced</Badge>
            <GlossaryTip term="home-name-server" />
          </CardTitle>
          {enabled ? (
            <Switch
              id="home-name-server"
              checked
              disabled={update.isPending || adminOnly}
              onCheckedChange={() => {
                update.mutate({ dnsSensor: false })
              }}
            />
          ) : null}
        </div>
        <p className="text-sm text-muted-foreground">
          Lets other devices at home ask this PC for website names. Website rules, device rules and
          block lists need it. SpiderRed passes every question on and never changes an answer, and
          it can show which device looked up what.
        </p>
      </CardHeader>
      <CardContent className="space-y-3">
        <p role="status" className="text-sm font-medium">
          {enabled
            ? status === undefined
              ? 'On.'
              : statusSentence(status)
            : 'Off. Devices ask their own name server.'}
        </p>

        {enabled && sensor.isError ? (
          <ErrorState message={sensor.error.message} onRetry={() => void sensor.refetch()} />
        ) : null}
        {enabled && status !== undefined && status.state !== 'off' ? (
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
        ) : null}
        {!enabled ? (
          <p className="text-sm text-muted-foreground">
            It takes a few steps and a change in your router. You can undo it at any time.
          </p>
        ) : null}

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

        <Button
          variant="outline"
          size="sm"
          disabled={!enabled && adminOnly}
          onClick={() => {
            setSetupOpen(true)
          }}
        >
          {enabled ? 'Show the setup steps' : 'Set up…'}
        </Button>
        {enabled ? (
          <p className="text-sm text-muted-foreground">
            When you turn it off, change your router back too. Until then, devices use their backup
            name server.
          </p>
        ) : null}
        {adminOnly ? (
          <p className="text-sm text-muted-foreground">
            Only a Windows administrator can change this. Open SpiderRed as one to switch it.
          </p>
        ) : null}
        {update.isError ? (
          <Alert variant="destructive">
            <AlertTitle>We could not save this</AlertTitle>
            <AlertDescription>{update.error.message}</AlertDescription>
          </Alert>
        ) : null}
      </CardContent>
      <SetupWizard open={setupOpen} onOpenChange={setSetupOpen} />
    </Card>
  )
}

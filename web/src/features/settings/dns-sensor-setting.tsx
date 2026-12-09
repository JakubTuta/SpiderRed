import { Link } from '@tanstack/react-router'
import { useState } from 'react'

import type { Settings } from '@/api/generated/Settings'
import { GlossaryTip } from '@/components/layout/glossary-tip'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { useBlocking } from '@/features/blocking/use-blocking'
import { statusSentence } from '@/features/lookups/sensor-text'
import { SetupWizard } from '@/features/lookups/setup-wizard'
import { useLookupSensor } from '@/features/lookups/use-lookups'

import { useUpdateSettings } from './use-settings'

/** The advanced choice to let other devices ask this PC for names. Off until set up (ADR-027). */
export function DnsSensorSetting({ settings }: { settings: Settings }) {
  const update = useUpdateSettings()
  const blocking = useBlocking()
  // Only a Windows administrator may switch it. Without the helper the setup explains what is
  // missing, so the button stays.
  const adminOnly =
    blocking.isSuccess && blocking.data.state !== 'needsService' && !blocking.data.canChange
  const [setupOpen, setSetupOpen] = useState(false)
  // While a change is being saved, show the new choice right away.
  const enabled = update.isPending
    ? (update.variables.dnsSensor ?? settings.dnsSensor)
    : settings.dnsSensor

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
          Lets other devices at home ask this PC for website names, so SpiderRed can show which
          device looked up what. SpiderRed passes every question on and never changes an answer.
        </p>
      </CardHeader>
      <CardContent className="space-y-3">
        {enabled ? (
          <EnabledStatus />
        ) : (
          <>
            <p role="status" className="text-sm font-medium">
              Off. Devices ask their own name server.
            </p>
            <Button
              variant="outline"
              size="sm"
              disabled={adminOnly}
              onClick={() => {
                setSetupOpen(true)
              }}
            >
              Set up…
            </Button>
          </>
        )}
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

function EnabledStatus() {
  const sensor = useLookupSensor()

  return (
    <>
      <p role="status" className="text-sm font-medium">
        {sensor.isSuccess ? statusSentence(sensor.data) : 'On.'}
      </p>
      <p className="text-sm text-muted-foreground">
        When you turn it off, change your router back too. Until then, devices use their backup name
        server.
      </p>
      <Link to="/lookups" className="text-sm font-medium underline underline-offset-4">
        Open name lookups
      </Link>
    </>
  )
}

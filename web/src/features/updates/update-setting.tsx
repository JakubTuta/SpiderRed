import type { Settings } from '@/api/generated/Settings'
import type { UpdateStatus } from '@/api/generated/UpdateStatus'
import { canUpdate } from '@/api/updates'
import { HelpTip } from '@/components/layout/help-tip'
import { ErrorState, LoadingRows } from '@/components/layout/state-views'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { useUpdateSettings } from '@/features/settings/use-settings'
import { timeAgo } from '@/lib/format'

import { useCheckForUpdate, useInstallUpdate, useUpdateStatus } from './use-updates'

/**
 * Looking for new versions (ADR-028): the daily check switch, what the app found, and the
 * buttons to look now and to install. On by default. Nothing is installed without a click.
 */
export function UpdateSetting({ settings }: { settings: Settings }) {
  const save = useUpdateSettings()
  // While a change is being saved, show the new choice right away.
  const enabled = save.isPending
    ? (save.variables.checkUpdates ?? settings.checkUpdates)
    : settings.checkUpdates

  return (
    <Card>
      <CardHeader>
        <div className="flex items-center justify-between gap-4">
          <CardTitle>
            <Label htmlFor="check-updates" className="text-base">
              Check for new versions
            </Label>
          </CardTitle>
          <Switch
            id="check-updates"
            checked={enabled}
            disabled={save.isPending}
            onCheckedChange={(checked) => {
              save.mutate({ checkUpdates: checked })
            }}
          />
        </div>
        <p className="text-sm text-muted-foreground">
          Once a day, SpiderRed asks GitHub whether a newer version exists. It never installs one by
          itself.{' '}
          <HelpTip label="What does this send?">
            It asks for one small file at github.com, like opening a web page. GitHub can see your
            internet address and the time, as with any download. SpiderRed sends nothing else:
            nothing about your PC, your network or your devices.
          </HelpTip>
        </p>
      </CardHeader>
      <CardContent className="space-y-3">
        {canUpdate() ? (
          <Versions />
        ) : (
          <p className="text-sm text-muted-foreground">
            New versions are handled by the SpiderRed app on your PC. Open this page there to look
            for one.
          </p>
        )}
        {save.isError ? (
          <Alert variant="destructive">
            <AlertTitle>We could not save this</AlertTitle>
            <AlertDescription>{save.error.message}</AlertDescription>
          </Alert>
        ) : null}
      </CardContent>
    </Card>
  )
}

/** What is installed, what was found, and the buttons. Only inside the desktop app. */
function Versions() {
  const status = useUpdateStatus()
  const check = useCheckForUpdate()
  const install = useInstallUpdate()

  if (status.isPending) return <LoadingRows count={1} />
  if (status.isError) {
    return <ErrorState message={status.error.message} onRetry={() => void status.refetch()} />
  }

  const { phase } = status.data
  const busy = check.isPending || install.isPending || phase.state === 'checking'
  const installing = install.isPending || phase.state === 'installing'

  return (
    <div className="space-y-3">
      <p role="status" className="text-sm">
        {describe(status.data, check.isPending)}
      </p>
      {phase.state === 'available' && phase.notes !== '' ? (
        <p className="max-h-32 overflow-y-auto text-sm whitespace-pre-line text-muted-foreground">
          {phase.notes}
        </p>
      ) : null}
      {phase.state === 'failed' ? (
        <Alert>
          <AlertTitle>That did not work</AlertTitle>
          <AlertDescription>{phase.message}</AlertDescription>
        </Alert>
      ) : null}
      {installing ? (
        <p className="text-sm text-muted-foreground">
          SpiderRed will close and open again by itself. Windows may ask for your permission.
        </p>
      ) : null}
      {check.isError ? (
        <Alert variant="destructive">
          <AlertTitle>We could not look for a new version</AlertTitle>
          <AlertDescription>{check.error.message}</AlertDescription>
        </Alert>
      ) : null}
      {install.isError ? (
        <Alert variant="destructive">
          <AlertTitle>We could not start the installer</AlertTitle>
          <AlertDescription>{install.error.message}</AlertDescription>
        </Alert>
      ) : null}
      <div className="flex flex-wrap gap-2">
        {phase.state === 'available' ? (
          <Button
            disabled={busy || installing}
            onClick={() => {
              install.mutate()
            }}
          >
            Install version {phase.version}
          </Button>
        ) : null}
        <Button
          variant="outline"
          disabled={busy || installing}
          onClick={() => {
            check.mutate()
          }}
        >
          Check now
        </Button>
      </div>
    </div>
  )
}

/** One plain sentence about where things stand. */
function describe(status: UpdateStatus, looking: boolean): string {
  const { currentVersion, phase } = status
  if (looking) return 'Looking for a new version…'
  switch (phase.state) {
    case 'notChecked':
      return `You have version ${currentVersion}. SpiderRed has not looked for a new one yet.`
    case 'checking':
      return 'Looking for a new version…'
    case 'upToDate':
      return `You have the newest version, ${currentVersion}. It looked ${timeAgo(phase.checkedAt)}.`
    case 'available':
      return `Version ${phase.version} is ready. You have version ${currentVersion}.`
    case 'installing':
      return `Installing the new version. You have version ${currentVersion}.`
    case 'failed':
      return `You have version ${currentVersion}.`
  }
}

import type { Settings } from '@/api/generated/Settings'
import { HelpTip } from '@/components/layout/help-tip'
import { ErrorState, LoadingRows } from '@/components/layout/state-views'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { QualitySetting } from '@/features/quality/quality-setting'
import { UpdateSetting } from '@/features/updates/update-setting'

import { DigestSetting } from './digest-setting'
import { RouterSetting } from './router-setting'
import { useSettings, useUpdateSettings } from './use-settings'

/** Alerts, the connection check, updates and the router. Choices that belong to one page sit on that page. */
export function SettingsPage() {
  const settings = useSettings()

  return (
    <section aria-labelledby="settings-heading" className="space-y-4">
      <h2 id="settings-heading" className="text-2xl font-semibold tracking-tight">
        Settings
      </h2>

      {settings.isPending ? <LoadingRows count={1} /> : null}
      {settings.isError ? (
        <ErrorState message={settings.error.message} onRetry={() => void settings.refetch()} />
      ) : null}
      {settings.isSuccess ? <NotifySetting settings={settings.data} /> : null}
      {settings.isSuccess ? <DigestSetting settings={settings.data} /> : null}
      {settings.isSuccess ? <QualitySetting settings={settings.data} /> : null}
      {settings.isSuccess ? <UpdateSetting settings={settings.data} /> : null}
      {settings.isSuccess ? <RouterSetting /> : null}
    </section>
  )
}

function NotifySetting({ settings }: { settings: Settings }) {
  const update = useUpdateSettings()
  // While a change is being saved, show the new choice right away.
  const enabled = update.isPending
    ? (update.variables.notifyNewDevices ?? settings.notifyNewDevices)
    : settings.notifyNewDevices

  return (
    <Card>
      <CardHeader>
        <div className="flex items-center justify-between gap-4">
          <CardTitle>
            <Label htmlFor="notify-new-devices" className="text-base">
              Tell me about new devices
            </Label>
          </CardTitle>
          <Switch
            id="notify-new-devices"
            checked={enabled}
            disabled={update.isPending}
            onCheckedChange={(checked) => {
              update.mutate({ notifyNewDevices: checked })
            }}
          />
        </div>
        <p className="text-sm text-muted-foreground">
          Shows a message from Windows when a device you have not seen before joins your network.{' '}
          <HelpTip label="How do these messages work?">
            SpiderRed shows them even when its window is closed, as long as it keeps running in the
            tray. The first time it looks, or when you switch on Search my network, it stays quiet
            about the devices that were already there.
          </HelpTip>
        </p>
      </CardHeader>
      <CardContent className="space-y-3">
        {enabled && !settings.discoveryEnabled ? (
          <p className="text-sm text-muted-foreground">
            Without Search my network, SpiderRed only notices devices that this PC talks to.
          </p>
        ) : null}
        {update.isError ? (
          <Alert variant="destructive">
            <AlertTitle>We could not save this</AlertTitle>
            <AlertDescription>{update.error.message}</AlertDescription>
          </Alert>
        ) : null}
      </CardContent>
    </Card>
  )
}

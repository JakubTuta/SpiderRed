import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import type { Settings } from '@/api/generated/Settings'
import { HelpTip } from '@/components/layout/help-tip'
import { ErrorState, LoadingRows } from '@/components/layout/state-views'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { OtherNetworkNotice } from '@/features/network/other-network-notice'
import { useNetwork } from '@/features/network/use-network'
import { UpdateSetting } from '@/features/updates/update-setting'
import { timeAgo } from '@/lib/format'

import { DigestSetting } from './digest-setting'
import { DnsSensorSetting } from './dns-sensor-setting'
import { DeleteHistorySetting, KeepHistorySetting } from './history-settings'
import { RouterSetting } from './router-setting'
import { useSettings, useUpdateSettings } from './use-settings'

/** Choices that change how SpiderRed works. */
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
      {settings.isSuccess ? <SearchSetting settings={settings.data} /> : null}
      {settings.isSuccess ? <NotifySetting settings={settings.data} /> : null}
      {settings.isSuccess ? <DigestSetting settings={settings.data} /> : null}
      {settings.isSuccess ? <UpdateSetting settings={settings.data} /> : null}
      {settings.isSuccess ? <DnsSensorSetting settings={settings.data} /> : null}
      {settings.isSuccess ? <RouterSetting /> : null}
      {settings.isSuccess ? <KeepHistorySetting settings={settings.data} /> : null}
      {settings.isSuccess ? <DeleteHistorySetting /> : null}
    </section>
  )
}

function SearchSetting({ settings }: { settings: Settings }) {
  const update = useUpdateSettings()
  const network = useNetwork()
  // While a change is being saved, show the new choice right away.
  const enabled = update.isPending
    ? (update.variables.discoveryEnabled ?? settings.discoveryEnabled)
    : settings.discoveryEnabled

  return (
    <Card>
      <CardHeader>
        <div className="flex items-center justify-between gap-4">
          <CardTitle>
            <Label htmlFor="search-network" className="text-base">
              Search my network
            </Label>
          </CardTitle>
          <Switch
            id="search-network"
            checked={enabled}
            disabled={update.isPending}
            onCheckedChange={(checked) => {
              update.mutate({ discoveryEnabled: checked })
            }}
          />
        </div>
        <p className="text-sm text-muted-foreground">
          Finds every device on your network, not only the ones this PC has talked to.
        </p>
      </CardHeader>
      <CardContent className="space-y-3">
        <p role="status" className="text-sm font-medium">
          {searchStatus(enabled, network.data)}
        </p>
        <OtherNetworkNotice />
        {enabled && network.data?.searchLimited ? (
          <p className="text-sm text-muted-foreground">
            Your network is very big. A search asks only the 254 addresses next to this PC. Devices
            farther away still show up when they talk to this PC.
          </p>
        ) : null}
        <p className="text-sm text-muted-foreground">
          When this is on, SpiderRed asks each address on your home network, one by one, if a device
          is there. A search takes a minute or two and repeats every 5 minutes. The messages stay
          inside your home. Nothing goes to the internet.{' '}
          <HelpTip label="What does searching send?">
            For each address, SpiderRed sends one tiny message asking who is there. A device that is
            awake answers with its hardware address. SpiderRed never looks inside your devices.
          </HelpTip>
        </p>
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

/** One plain sentence about what searching is doing right now. */
function searchStatus(enabled: boolean, network: NetworkSummary | undefined): string {
  if (!enabled) return 'Off. Only devices this PC has talked to are listed.'
  if (network?.otherNetwork) return 'Paused. This is not your home network.'
  if (network?.searching) return 'Searching your network now…'
  if (network?.lastSearchAt) return `Last search finished ${timeAgo(network.lastSearchAt)}.`
  return 'On. The first search starts in a moment.'
}

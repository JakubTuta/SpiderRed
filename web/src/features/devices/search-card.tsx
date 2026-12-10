import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import { HelpTip } from '@/components/layout/help-tip'
import { Query } from '@/components/layout/state-views'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { OtherNetworkNotice } from '@/features/network/other-network-notice'
import { useNetwork } from '@/features/network/use-network'
import { useSettings, useUpdateSettings } from '@/features/settings/use-settings'
import { timeAgo } from '@/lib/format'

import { useSearchNow } from './use-devices'

/** The switch that makes SpiderRed look for every device at home, with a line on how it is going. */
export function SearchCard() {
  const settings = useSettings()
  return (
    <Query result={settings}>{(current) => <SearchPanel saved={current.discoveryEnabled} />}</Query>
  )
}

function SearchPanel({ saved }: { saved: boolean }) {
  const update = useUpdateSettings()
  const network = useNetwork()
  const searchNow = useSearchNow()
  // While a change is being saved, show the new choice right away.
  const enabled = update.isPending ? (update.variables.discoveryEnabled ?? saved) : saved

  return (
    <Card>
      <CardContent className="space-y-3">
        <div className="flex items-center justify-between gap-4">
          <Label htmlFor="search-network" className="text-base font-semibold">
            Search my network
          </Label>
          <Switch
            id="search-network"
            checked={enabled}
            disabled={update.isPending}
            onCheckedChange={(checked) => {
              update.mutate({ discoveryEnabled: checked })
            }}
          />
        </div>
        <p role="status" className="text-sm">
          {searchStatus(enabled, network.data)}{' '}
          <HelpTip label="What does searching send?">
            Finds every device at home, not only the ones this PC has talked to. SpiderRed asks each
            address on your home network if a device is there, one by one. A search takes a minute
            or two and repeats every 5 minutes. For each address it sends one tiny message asking
            who is there. A device that is awake answers with its hardware address. The messages
            stay inside your home. Nothing goes to the internet, and SpiderRed never looks inside
            your devices.
          </HelpTip>
        </p>
        {enabled && !network.data?.otherNetwork ? (
          <div className="flex flex-wrap items-center gap-3">
            <Button
              variant="outline"
              size="sm"
              disabled={searchNow.isPending || network.data?.searching === true}
              onClick={() => {
                searchNow.mutate()
              }}
            >
              Search now
            </Button>
            <p className="text-sm text-muted-foreground">
              Looks for new devices at once. You can do this once a minute.
            </p>
          </div>
        ) : null}
        {searchNow.isError ? (
          <Alert variant="destructive">
            <AlertTitle>We could not start a search</AlertTitle>
            <AlertDescription>{searchNow.error.message}</AlertDescription>
          </Alert>
        ) : null}
        <OtherNetworkNotice />
        {enabled && network.data?.searchLimited ? (
          <p className="text-sm text-muted-foreground">
            Your network is very big. A search asks only the 254 addresses next to this PC. Devices
            farther away still show up when they talk to this PC.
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

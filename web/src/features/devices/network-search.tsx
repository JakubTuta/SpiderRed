import { useState } from 'react'

import { ApiError, PROBLEM } from '@/api/client'
import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import { Button } from '@/components/kit/button'
import { OnOffSwitch } from '@/components/kit/controls'
import { HelpTip } from '@/components/kit/help-tip'
import { Notice } from '@/components/kit/messages'
import { ErrorState } from '@/components/kit/states'
import { OtherNetworkNotice } from '@/features/network/other-network-notice'
import { useNetwork } from '@/features/network/use-network'
import { useSettings, useUpdateSettings } from '@/features/settings/use-settings'
import { timeAgo } from '@/lib/format'

import { useSearchNow } from './use-devices'

const COOLDOWN_MS = 60_000

/** One plain sentence about what searching is doing right now. */
export function searchStatus(enabled: boolean, network: NetworkSummary | undefined): string {
  if (!enabled) return 'Off. Only devices this PC has talked to are listed.'
  if (network?.otherNetwork) return 'Paused. This is not your home network.'
  if (network?.searching) return 'Searching your network now…'
  if (network?.lastSearchAt) return `Last search finished ${timeAgo(network.lastSearchAt)}.`
  return 'On. The first search starts in a moment.'
}

/**
 * The switch that makes SpiderRed look for every device at home, how the search is going, and
 * "Search now". The server allows one press a minute; the button waits the same time.
 */
export function NetworkSearch() {
  const settings = useSettings()
  const update = useUpdateSettings()
  const network = useNetwork()
  const searchNow = useSearchNow()
  const [cooling, setCooling] = useState(false)

  if (settings.isError) {
    return <ErrorState message={settings.error.message} onRetry={() => void settings.refetch()} />
  }
  if (settings.data === undefined) return null
  const saved = settings.data.discoveryEnabled
  // While a change is being saved, show the new choice right away.
  const enabled = update.isPending ? (update.variables.discoveryEnabled ?? saved) : saved
  const searching = network.data?.searching === true
  const tooSoon = searchNow.error instanceof ApiError && searchNow.error.type === PROBLEM.tooSoon
  const canSearch = enabled && network.data?.otherNetwork !== true

  const press = () => {
    searchNow.mutate(undefined, {
      onSettled: () => {
        setCooling(true)
        window.setTimeout(() => {
          setCooling(false)
        }, COOLDOWN_MS)
      },
    })
  }

  return (
    <div className="flex flex-col gap-3 border-t border-line pt-4">
      <div className="flex items-center justify-between gap-3">
        <span className="font-semibold">Search my network</span>
        <OnOffSwitch
          checked={enabled}
          disabled={update.isPending}
          label="Search my network"
          onCheckedChange={(checked) => {
            update.mutate({ discoveryEnabled: checked })
          }}
        />
      </div>
      <p role="status" className="text-sm text-text2">
        {searchStatus(enabled, network.data)}{' '}
        <HelpTip label="What does searching send?">
          Finds every device at home, not only the ones this PC has talked to. SpiderRed asks each
          address on your home network if a device is there, one by one. A search takes a minute or
          two and repeats every 5 minutes. For each address it sends one tiny message asking who is
          there. The messages stay inside your home. Nothing goes to the internet, and SpiderRed
          never looks inside your devices.
        </HelpTip>
      </p>
      {canSearch ? (
        <Button
          icon="refresh"
          disabled={searchNow.isPending || searching || cooling}
          onClick={press}
        >
          {searching ? 'Searching…' : cooling ? 'Searched just now' : 'Search now'}
        </Button>
      ) : null}
      {searchNow.isError ? (
        <Notice
          tone={tooSoon ? 'neutral' : 'warn'}
          role="alert"
          title={tooSoon ? 'Searched a moment ago' : 'We could not start a search'}
        >
          {searchNow.error.message}
        </Notice>
      ) : null}
      <OtherNetworkNotice />
      {enabled && network.data?.searchLimited ? (
        <p className="text-sm text-muted-foreground">
          Your network is very big. A search asks only the 254 addresses next to this PC. Devices
          farther away still show up when they talk to this PC.
        </p>
      ) : null}
      {update.isError ? (
        <Notice tone="warn" role="alert" title="We could not save this">
          {update.error.message}
        </Notice>
      ) : null}
    </div>
  )
}

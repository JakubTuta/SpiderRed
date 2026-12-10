import { WifiOff } from 'lucide-react'
import type { ReactNode } from 'react'

import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import { GlossaryTip } from '@/components/layout/glossary-tip'
import { ErrorState, LoadingRows } from '@/components/layout/state-views'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { LiveSpeedCard } from '@/features/live/live-speed-card'
import { QualityCard } from '@/features/quality/quality-card'
import { SpeedTestCard } from '@/features/speed-test/speed-test-card'
import { plural } from '@/lib/format'

import { useNetwork } from './use-network'

/** How this PC is connected, how fast the whole home uses the internet, and the details. */
export function NetworkOverview() {
  const network = useNetwork()

  return (
    <section aria-labelledby="network-heading" className="space-y-4">
      <h2 id="network-heading" className="text-2xl font-semibold tracking-tight">
        Your network
      </h2>

      {network.isPending ? <LoadingRows count={2} /> : null}
      {network.isError ? (
        <ErrorState message={network.error.message} onRetry={() => void network.refetch()} />
      ) : null}
      {network.isSuccess ? <NetworkDetails network={network.data} /> : null}
    </section>
  )
}

function NetworkDetails({ network }: { network: NetworkSummary }) {
  if (!network.connected) {
    return (
      <Alert>
        <WifiOff />
        <AlertTitle>This PC is not connected to a network</AlertTitle>
        <AlertDescription>
          Connect to your router with a cable or Wi-Fi and this page will fill in by itself.
        </AlertDescription>
      </Alert>
    )
  }

  return (
    <div className="space-y-4">
      <Card>
        <CardHeader>
          <CardTitle>{connectionTitle(network)}</CardTitle>
          <p className="text-sm text-muted-foreground">
            {plural(network.onlineDeviceCount, 'device')} online, {network.deviceCount} known.
          </p>
        </CardHeader>
        <CardContent>
          <details>
            <summary className="w-fit cursor-pointer rounded-sm text-sm font-medium focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none">
              Network details
            </summary>
            <dl className="mt-3 grid gap-x-6 gap-y-4 sm:grid-cols-2">
              <Fact
                label="This PC's address"
                help={<GlossaryTip term="ip-address" />}
                value={network.localIp}
              />
              <Fact
                label="Your router's address"
                help={<GlossaryTip term="router" />}
                value={network.gatewayIp}
              />
              <Fact
                label="Name servers"
                help={<GlossaryTip term="name-server" />}
                value={network.dnsServers.length > 0 ? network.dnsServers.join(', ') : null}
              />
            </dl>
          </details>
        </CardContent>
      </Card>
      <LiveSpeedCard network={network} />
      <QualityCard />
      <SpeedTestCard />
    </div>
  )
}

function connectionTitle(network: NetworkSummary): string {
  switch (network.adapterKind) {
    case 'wifi':
      return 'Connected by Wi-Fi'
    case 'ethernet':
      return 'Connected by cable'
    default:
      return 'Connected'
  }
}

function Fact({ label, value, help }: { label: string; value: string | null; help?: ReactNode }) {
  return (
    <div>
      <dt className="flex items-center gap-1 text-sm text-muted-foreground">
        {label}
        {help}
      </dt>
      <dd className="font-medium break-all">{value ?? "We can't tell"}</dd>
    </div>
  )
}

import { Info, WifiOff } from 'lucide-react'
import type { ReactNode } from 'react'

import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import { HelpTip } from '@/components/layout/help-tip'
import { ErrorState, LoadingRows } from '@/components/layout/state-views'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { plural } from '@/lib/format'

import { HomeTrafficCard } from './home-traffic-card'
import { useNetwork } from './use-network'

/** "Your network" at a glance. */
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

      <Alert>
        <Info />
        <AlertTitle>Use SpiderRed on your own network only</AlertTitle>
        <AlertDescription>
          SpiderRed is meant for networks you own or look after, like your home. If other people
          live with you, let them know it is running.
        </AlertDescription>
      </Alert>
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
      <NetworkCard network={network} />
      <HomeTrafficCard network={network} />
    </div>
  )
}

function NetworkCard({ network }: { network: NetworkSummary }) {
  return (
    <Card>
      <CardHeader>
        <CardTitle>{connectionTitle(network)}</CardTitle>
        {network.adapterDescription ? (
          <p className="text-sm text-muted-foreground">{network.adapterDescription}</p>
        ) : null}
      </CardHeader>
      <CardContent>
        <dl className="grid gap-x-6 gap-y-4 sm:grid-cols-2">
          <Fact
            label="This PC's address"
            help={
              <HelpTip label="What is an address?">
                An IP address is like a house number. It tells other devices where to find this PC
                on your network.
              </HelpTip>
            }
            value={network.localIp}
          />
          <Fact
            label="Your router's address"
            help={
              <HelpTip label="What is a router?">
                The router is the box that connects your home to the internet and gives every device
                its address.
              </HelpTip>
            }
            value={network.gatewayIp}
          />
          <Fact
            label="Name servers"
            help={
              <HelpTip label="What are name servers?">
                Also called DNS. They turn website names like example.com into the numbers computers
                use to find them.
              </HelpTip>
            }
            value={network.dnsServers.length > 0 ? network.dnsServers.join(', ') : null}
          />
          <Fact label="Network range" value={network.subnet} />
          <Fact
            label="Devices"
            value={`${plural(network.onlineDeviceCount, 'device')} online, ${network.deviceCount} known`}
          />
        </dl>
      </CardContent>
    </Card>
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

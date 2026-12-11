import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import { GlossaryTip } from '@/components/kit/help-tip'
import { Disclosure } from '@/components/kit/disclosure'
import { Fact, Facts } from '@/components/kit/labels'
import { Card } from '@/components/kit/surfaces'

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

/** How this PC is connected, and the addresses behind it, for people who want to see them. */
export function NetworkDetails({ network }: { network: NetworkSummary }) {
  if (!network.connected) return null
  return (
    <Card>
      <Disclosure title="Network details" meta={connectionTitle(network)}>
        <Facts>
          <Fact
            label={
              <span className="inline-flex items-center gap-1">
                This PC&apos;s address <GlossaryTip term="ip-address" />
              </span>
            }
          >
            {network.localIp ?? "We can't tell"}
          </Fact>
          <Fact
            label={
              <span className="inline-flex items-center gap-1">
                Your router&apos;s address <GlossaryTip term="router" />
              </span>
            }
          >
            {network.gatewayIp ?? "We can't tell"}
          </Fact>
          <Fact
            label={
              <span className="inline-flex items-center gap-1">
                Name servers <GlossaryTip term="name-server" />
              </span>
            }
          >
            {network.dnsServers.length > 0 ? network.dnsServers.join(', ') : "We can't tell"}
          </Fact>
        </Facts>
      </Disclosure>
    </Card>
  )
}

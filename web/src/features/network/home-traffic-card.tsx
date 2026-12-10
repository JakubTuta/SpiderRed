import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import { HelpTip } from '@/components/layout/help-tip'
import { Query } from '@/components/layout/state-views'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { formatRate } from '@/lib/format'

import { useSettings } from '../settings/use-settings'

/** How fast the whole home uses the internet, as reported by the router. */
export function HomeTrafficCard({ network }: { network: NetworkSummary }) {
  const settings = useSettings()

  return (
    <Query result={settings}>
      {(saved) => (
        <Card>
          <CardHeader>
            <CardTitle className="flex items-center gap-1">
              Whole home internet use
              <HelpTip label="Where does this come from?">
                Your router counts every byte that goes to and from the internet. SpiderRed asks it
                for the count every few seconds, only while Search my network is on. Not every
                router shares this.
              </HelpTip>
            </CardTitle>
          </CardHeader>
          <CardContent>
            <TrafficText network={network} searchOn={saved.discoveryEnabled} />
          </CardContent>
        </Card>
      )}
    </Query>
  )
}

function TrafficText({ network, searchOn }: { network: NetworkSummary; searchOn: boolean }) {
  if (!searchOn) {
    return (
      <p className="text-sm text-muted-foreground">
        Turn on <span className="font-medium">Search my network</span> on the Devices page to see
        this.
      </p>
    )
  }
  if (network.routerSharesTraffic === false) {
    return (
      <p className="text-sm text-muted-foreground">
        Your router does not share this. That is common, and nothing is wrong.
      </p>
    )
  }
  if (network.homeTraffic !== null) {
    return (
      <p>
        <span className="font-medium">
          Downloading {formatRate(network.homeTraffic.downloadBytesPerSec)}
        </span>
        <span className="text-muted-foreground"> · </span>
        <span className="font-medium">
          Uploading {formatRate(network.homeTraffic.uploadBytesPerSec)}
        </span>
      </p>
    )
  }
  return (
    <p className="text-sm text-muted-foreground">
      {network.routerSharesTraffic === true ? 'Measuring…' : 'Asking your router…'}
    </p>
  )
}

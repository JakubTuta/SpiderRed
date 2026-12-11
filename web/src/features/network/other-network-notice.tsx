import { Button } from '@/components/kit/button'
import { Notice } from '@/components/kit/messages'
import { useSettings } from '@/features/settings/use-settings'

import { useAcceptNetwork, useNetwork } from './use-network'

/**
 * Tells the person that a search is paused because this is not the network SpiderRed knows as
 * home, and lets them say that it is theirs too.
 */
export function OtherNetworkNotice() {
  const settings = useSettings()
  const network = useNetwork()
  const accept = useAcceptNetwork()
  if (!settings.data?.discoveryEnabled || !network.data?.otherNetwork) return null

  return (
    <Notice tone="info" icon="info" title="This is not your home network">
      <p>
        SpiderRed does not search a network it does not know, in case it belongs to somebody else.
        If this network is yours too, tell SpiderRed and it will search here as well.
      </p>
      <Button
        size="sm"
        className="mt-3"
        disabled={accept.isPending}
        onClick={() => {
          accept.mutate()
        }}
      >
        This is my network
      </Button>
      {accept.isError ? <p className="mt-2">{accept.error.message}</p> : null}
    </Notice>
  )
}

import { ShieldQuestionMark } from 'lucide-react'

import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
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
    <Alert>
      <ShieldQuestionMark />
      <AlertTitle>This is not your home network</AlertTitle>
      <AlertDescription>
        <p>
          SpiderRed does not search a network it does not know, in case it belongs to somebody else.
          If this network is yours too, tell SpiderRed and it will search here as well.
        </p>
        <Button
          variant="outline"
          size="sm"
          disabled={accept.isPending}
          onClick={() => {
            accept.mutate()
          }}
        >
          This is my network
        </Button>
        {accept.isError ? <p>{accept.error.message}</p> : null}
      </AlertDescription>
    </Alert>
  )
}

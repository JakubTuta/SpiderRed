import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { acceptNetwork, getNetwork } from '@/api/client'
import { queryKeys } from '@/api/query-keys'

/** The network this PC is on. Kept fresh by the server's `network.changed` events. */
export function useNetwork() {
  return useQuery({ queryKey: queryKeys.network, queryFn: getNetwork })
}

/** Says this network is the person's own. The answer is the network as it is now. */
export function useAcceptNetwork() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: acceptNetwork,
    onSuccess: (network) => {
      queryClient.setQueryData(queryKeys.network, network)
    },
  })
}

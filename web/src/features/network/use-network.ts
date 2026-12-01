import { useQuery } from '@tanstack/react-query'

import { getNetwork } from '@/api/client'
import { queryKeys } from '@/api/query-keys'

/** The network this PC is on. Kept fresh by the server's `network.changed` events. */
export function useNetwork() {
  return useQuery({ queryKey: queryKeys.network, queryFn: getNetwork })
}

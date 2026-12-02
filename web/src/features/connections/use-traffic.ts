import { useQuery } from '@tanstack/react-query'

import { getTraffic } from '@/api/client'
import { queryKeys } from '@/api/query-keys'

/** How fast each program uses the network. Kept fresh by `traffic.changed` events. */
export function useTraffic() {
  return useQuery({ queryKey: queryKeys.traffic, queryFn: getTraffic })
}

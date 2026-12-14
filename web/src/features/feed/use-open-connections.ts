import { useQuery } from '@tanstack/react-query'

import { getOpenConnections } from '@/api/client'
import { queryKeys } from '@/api/query-keys'

/** How often the open connections are asked again. A connection closing sends no event. */
const EVERY_MS = 3000

/** The connections that are open now. Asked again every few seconds while the page is open. */
export function useOpenConnections() {
  return useQuery({
    queryKey: queryKeys.feedOpen,
    queryFn: getOpenConnections,
    refetchInterval: EVERY_MS,
  })
}

import { useQuery } from '@tanstack/react-query'

import { getConnections } from '@/api/client'
import { queryKeys } from '@/api/query-keys'

/** Active connections of programs on this PC. Kept fresh by `connections.changed` events. */
export function useConnections() {
  return useQuery({ queryKey: queryKeys.connections, queryFn: getConnections })
}

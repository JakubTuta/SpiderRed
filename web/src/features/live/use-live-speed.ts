import { useQuery } from '@tanstack/react-query'

import { getLiveSpeed } from '@/api/client'
import { queryKeys } from '@/api/query-keys'

/**
 * The last ten minutes of speed. The server's `live.changed` events add each new point to this
 * query (`api/events.ts`), so it is never stale and is fetched only when the stream was
 * interrupted.
 */
export function useLiveSpeed() {
  return useQuery({ queryKey: queryKeys.live, queryFn: getLiveSpeed, staleTime: Infinity })
}

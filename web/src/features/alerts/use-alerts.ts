import { useQuery } from '@tanstack/react-query'

import { getAlerts } from '@/api/client'
import { queryKeys } from '@/api/query-keys'

/** How often the alerts are asked for. A new device also makes them stale at once (`api/events.ts`). */
export const ALERTS_POLL_MS = 30_000

/** The newest alerts, oldest first. The server keeps only the last few. */
export function useAlerts() {
  return useQuery({
    queryKey: queryKeys.alerts,
    queryFn: getAlerts,
    refetchInterval: ALERTS_POLL_MS,
    select: (list) => list.items,
  })
}

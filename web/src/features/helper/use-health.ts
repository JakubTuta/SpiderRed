import { useQuery } from '@tanstack/react-query'

import { getHealth } from '@/api/client'
import { queryKeys } from '@/api/query-keys'

/** Which backend answers: the background service, or the one inside this window. */
export function useHealth() {
  return useQuery({ queryKey: queryKeys.health, queryFn: getHealth, staleTime: 60_000 })
}

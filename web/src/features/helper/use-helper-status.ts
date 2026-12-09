import { useQuery, useQueryClient } from '@tanstack/react-query'

import { resetApiConnection } from '@/api/connection'
import { canAskHelper, getHelperStatus } from '@/api/helper'
import type { HelperStatus } from '@/api/generated/HelperStatus'
import { queryKeys } from '@/api/query-keys'

/** How often the app is asked whether the helper answers. */
export const HELPER_POLL_MS = 5000

/**
 * Whether the background helper answers. Off outside the desktop app.
 *
 * When the helper comes back, it has a new address and token, and everything on screen may be
 * old: the connection is asked for again and every other query is refetched.
 */
export function useHelperStatus() {
  const queryClient = useQueryClient()
  return useQuery({
    queryKey: queryKeys.helper,
    queryFn: async (): Promise<HelperStatus> => {
      const before = queryClient.getQueryData<HelperStatus>(queryKeys.helper)
      const now = await getHelperStatus()
      if (before === 'stopped' && now === 'running') {
        resetApiConnection()
        void queryClient.invalidateQueries({
          predicate: (query) => query.queryKey[0] !== queryKeys.helper[0],
        })
      }
      return now
    },
    enabled: canAskHelper(),
    refetchInterval: HELPER_POLL_MS,
    retry: false,
  })
}

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { canDownloadLists, getBlockListRefresh, refreshBlockLists } from '@/api/block-lists'
import { getBlockLists, updateBlockList } from '@/api/client'
import type { UpdateBlockListRequest } from '@/api/generated/UpdateBlockListRequest'
import { blockingKeys, queryKeys } from '@/api/query-keys'

/** While the app downloads, ask again every second to see when it is done. */
const BUSY_REFRESH_MS = 1000

/** The block lists and what was chosen for each. Kept fresh by `blocking.changed` events. */
export function useBlockLists() {
  return useQuery({ queryKey: blockingKeys.lists, queryFn: getBlockLists })
}

/** What the desktop app is doing about downloads. Off outside the desktop app. */
export function useBlockListRefresh() {
  return useQuery({
    queryKey: queryKeys.blockListRefresh,
    queryFn: getBlockListRefresh,
    enabled: canDownloadLists(),
    refetchInterval: (query) => (query.state.data?.working ? BUSY_REFRESH_MS : false),
  })
}

/** Switches a list on or off, or makes it only watch. */
export function useUpdateBlockList() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ id, change }: { id: string; change: Partial<UpdateBlockListRequest> }) =>
      updateBlockList(id, change),
    onSuccess: (_list, { change }) => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.blocking })
      // A list that was just switched on needs its first copy now, not in six hours. The app
      // only downloads what has no copy, so the lists that are fresh are left alone.
      if (change.enabled === true && canDownloadLists()) {
        refreshBlockLists(false)
          .then((status) => {
            queryClient.setQueryData(queryKeys.blockListRefresh, status)
          })
          .catch(() => undefined)
          .finally(() => {
            void queryClient.invalidateQueries({ queryKey: queryKeys.blocking })
          })
      }
    },
  })
}

/** Downloads every list that is switched on again, because the person pressed **Update now**. */
export function useUpdateListsNow() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: () => refreshBlockLists(true),
    onSuccess: (status) => {
      queryClient.setQueryData(queryKeys.blockListRefresh, status)
    },
    // Also when it fails: a copy may have come in before the trouble.
    onSettled: () => queryClient.invalidateQueries({ queryKey: queryKeys.blocking }),
  })
}

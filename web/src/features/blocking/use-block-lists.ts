import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { getBlockLists, refreshBlockLists, updateBlockList } from '@/api/client'
import type { BlockListList } from '@/api/generated/BlockListList'
import type { UpdateBlockListRequest } from '@/api/generated/UpdateBlockListRequest'
import { blockingKeys, queryKeys } from '@/api/query-keys'

/** While the service downloads, ask again every second to see when it is done. */
const BUSY_REFRESH_MS = 1000

/** The block lists and how the download of their copies is going. */
function useBlockListData<T>(select: (data: BlockListList) => T) {
  return useQuery({
    queryKey: blockingKeys.lists,
    queryFn: getBlockLists,
    select,
    refetchInterval: (query) => (query.state.data?.refresh.working ? BUSY_REFRESH_MS : false),
  })
}

/** The block lists and what was chosen for each. Kept fresh by `blocking.changed` events. */
export function useBlockLists() {
  return useBlockListData((data) => data.items)
}

/** What the service is doing about the copies of the lists. */
export function useBlockListRefresh() {
  return useBlockListData((data) => data.refresh)
}

/**
 * Switches a list on or off, or makes it only watch. A list that was just switched on gets its
 * copy from the service at once.
 */
export function useUpdateBlockList() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ id, change }: { id: string; change: Partial<UpdateBlockListRequest> }) =>
      updateBlockList(id, change),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: queryKeys.blocking }),
  })
}

/** Downloads every list that is switched on again, because the person pressed **Update now**. */
export function useUpdateListsNow() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: () => refreshBlockLists(true),
    onSuccess: (lists) => {
      queryClient.setQueryData(blockingKeys.lists, lists)
    },
    // Also when it fails: a copy may have come in before the trouble.
    onSettled: () => queryClient.invalidateQueries({ queryKey: queryKeys.blocking }),
  })
}

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import {
  deleteHistory,
  getDeviceHistory,
  getHistorySize,
  getProgramHistory,
  getUsageHistory,
  getWebsiteHistory,
} from '@/api/client'
import type { HistoryRange } from '@/api/generated/HistoryRange'
import { historyKeys, queryKeys } from '@/api/query-keys'

/** How much data this PC and the whole home used over a range. */
export function useUsageHistory(range: HistoryRange) {
  return useQuery({ queryKey: historyKeys.usage(range), queryFn: () => getUsageHistory(range) })
}

/** The programs that used the most data over a range. */
export function useProgramHistory(range: HistoryRange) {
  return useQuery({
    queryKey: historyKeys.programs(range),
    queryFn: () => getProgramHistory(range),
  })
}

/** The websites that used the most data over a range. */
export function useWebsiteHistory(range: HistoryRange) {
  return useQuery({
    queryKey: historyKeys.websites(range),
    queryFn: () => getWebsiteHistory(range),
  })
}

/** How long each device was online over a range. */
export function useDeviceHistory(range: HistoryRange) {
  return useQuery({
    queryKey: historyKeys.devices(range),
    queryFn: () => getDeviceHistory(range),
  })
}

/** How much room the saved data takes. Asked again once a minute, because history grows. */
export function useHistorySize() {
  return useQuery({
    queryKey: historyKeys.size,
    queryFn: getHistorySize,
    refetchInterval: 60_000,
  })
}

/** Deletes all history. */
export function useDeleteHistory() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: deleteHistory,
    onSuccess: () => queryClient.invalidateQueries({ queryKey: queryKeys.history }),
  })
}

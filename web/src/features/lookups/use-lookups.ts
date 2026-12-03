import { useQuery } from '@tanstack/react-query'

import { getDeviceLookups, getLookupDevices, getLookupSensor } from '@/api/client'
import type { HistoryRange } from '@/api/generated/HistoryRange'
import { historyKeys, queryKeys } from '@/api/query-keys'

/** How the home name server is doing, and which devices ask it. */
export function useLookupSensor() {
  return useQuery({ queryKey: queryKeys.lookups, queryFn: getLookupSensor })
}

/** How often each device asked for names over a range. Not for `hour`. */
export function useLookupDevices(range: HistoryRange) {
  return useQuery({
    queryKey: historyKeys.lookupDevices(range),
    queryFn: () => getLookupDevices(range),
  })
}

/** The names one device asked for most often. Only asks while `enabled` is true. */
export function useDeviceLookups(deviceId: number, range: HistoryRange, enabled: boolean) {
  return useQuery({
    queryKey: historyKeys.deviceLookups(deviceId, range),
    queryFn: () => getDeviceLookups(deviceId, range),
    enabled,
  })
}

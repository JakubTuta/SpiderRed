import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { getDevice, getDevices, mergeDevice, renameDevice, searchNow } from '@/api/client'
import { deviceKeys, queryKeys } from '@/api/query-keys'

/** All known devices. Kept fresh by the server's `devices.changed` events. */
export function useDevices() {
  return useQuery({ queryKey: queryKeys.devices, queryFn: getDevices })
}

/** One device and what each source said about it. Kept fresh by `devices.changed` events. */
export function useDevice(id: number) {
  return useQuery({ queryKey: deviceKeys.detail(id), queryFn: () => getDevice(id) })
}

/** Starts a search of the network now. The network query shows when it runs. */
export function useSearchNow() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: searchNow,
    onSuccess: () => queryClient.invalidateQueries({ queryKey: queryKeys.network }),
  })
}

/** Says that two entries are one device. The first one stays. */
export function useMergeDevice() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ keepId, otherId }: { keepId: number; otherId: number }) =>
      mergeDevice(keepId, otherId),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: queryKeys.devices }),
  })
}

/** Gives a device a name, or removes its name when `name` is `null`. */
export function useRenameDevice() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ id, name }: { id: number; name: string | null }) => renameDevice(id, name),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: queryKeys.devices }),
  })
}

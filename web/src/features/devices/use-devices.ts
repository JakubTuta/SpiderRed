import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { getDevices, mergeDevice, renameDevice } from '@/api/client'
import { queryKeys } from '@/api/query-keys'

/** All known devices. Kept fresh by the server's `devices.changed` events. */
export function useDevices() {
  return useQuery({ queryKey: queryKeys.devices, queryFn: getDevices })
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

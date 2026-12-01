import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { getDevices, renameDevice } from '@/api/client'
import { queryKeys } from '@/api/query-keys'

/** All known devices. Kept fresh by the server's `devices.changed` events. */
export function useDevices() {
  return useQuery({ queryKey: queryKeys.devices, queryFn: getDevices })
}

/** Gives a device a name, or removes its name when `name` is `null`. */
export function useRenameDevice() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ id, name }: { id: number; name: string | null }) => renameDevice(id, name),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: queryKeys.devices }),
  })
}

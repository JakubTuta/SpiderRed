import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { canUpdate, checkForUpdate, getUpdateStatus, installUpdate } from '@/api/updates'
import type { UpdateStatus } from '@/api/generated/UpdateStatus'
import { queryKeys } from '@/api/query-keys'

/** While the app looks or installs, ask again every second to see when it is done. */
const BUSY_REFRESH_MS = 1000

function isBusy(status: UpdateStatus | undefined): boolean {
  return status?.phase.state === 'checking' || status?.phase.state === 'installing'
}

/** What the desktop app knows about newer versions. Off outside the desktop app. */
export function useUpdateStatus() {
  return useQuery({
    queryKey: queryKeys.updates,
    queryFn: getUpdateStatus,
    enabled: canUpdate(),
    refetchInterval: (query) => (isBusy(query.state.data) ? BUSY_REFRESH_MS : false),
  })
}

/** Looks for a newer version now. */
export function useCheckForUpdate() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: checkForUpdate,
    onSuccess: (status) => {
      queryClient.setQueryData(queryKeys.updates, status)
    },
  })
}

/** Installs the newer version. The app closes when the installer starts. */
export function useInstallUpdate() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: installUpdate,
    onSuccess: (status) => {
      queryClient.setQueryData(queryKeys.updates, status)
    },
  })
}

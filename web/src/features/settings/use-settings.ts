import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { getSettings, updateSettings } from '@/api/client'
import type { UpdateSettingsRequest } from '@/api/generated/UpdateSettingsRequest'
import { queryKeys } from '@/api/query-keys'

/** The saved settings. */
export function useSettings() {
  return useQuery({ queryKey: queryKeys.settings, queryFn: getSettings })
}

/** Saves the settings that are present in the change. */
export function useUpdateSettings() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (change: UpdateSettingsRequest) => updateSettings(change),
    // One save at a time, so the answers arrive in the order they were asked: each answer holds
    // all settings, and an older one landing last would put an old value back.
    scope: { id: 'settings' },
    // The answer holds the settings as they are now, so no refetch is needed. The week report
    // depends on some of them (search, how long history is kept), so it is asked for again. So
    // is the home name server, whose state follows its switch.
    onSuccess: (saved, change) => {
      queryClient.setQueryData(queryKeys.settings, saved)
      // The server starts the speed chart over when the time between readings changes.
      if (change.liveIntervalSecs !== undefined) {
        void queryClient.invalidateQueries({ queryKey: queryKeys.live })
      }
      void queryClient.invalidateQueries({ queryKey: queryKeys.insights })
      void queryClient.invalidateQueries({ queryKey: queryKeys.lookups })
    },
  })
}

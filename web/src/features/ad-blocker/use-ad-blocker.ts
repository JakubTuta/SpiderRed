import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { checkName, getBlockedStats, updateBlockList, updateSettings } from '@/api/client'
import type { HistoryRange } from '@/api/generated/HistoryRange'
import { blockingKeys, historyKeys, queryKeys } from '@/api/query-keys'

import { AD_LIST_ID } from './ad-blocker-text'

/** How many lookups were blocked over a range, and which names most. Not for `hour`. */
export function useBlockedStats(range: HistoryRange, enabled: boolean) {
  return useQuery({
    queryKey: historyKeys.blocked(range),
    queryFn: () => getBlockedStats(range),
    enabled,
  })
}

/** What the rules and lists do with `name`. Only asks for a name that was typed. */
export function useNameCheck(name: string) {
  return useQuery({
    queryKey: blockingKeys.check(name),
    queryFn: () => checkName(name),
    enabled: name !== '',
    // A name that is not a website is an answer, not something to try again.
    retry: false,
  })
}

/**
 * The one switch of the ad blocker. On: the home name server first, if it is off, then the list
 * of ads and trackers, acting. Off: only the list. The name server stays, because other rules may
 * need it and it has its own switch.
 */
export function useAdBlockerSwitch() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: async ({ on, nameServerOn }: { on: boolean; nameServerOn: boolean }) => {
      if (on && !nameServerOn) await updateSettings({ dnsSensor: true })
      await updateBlockList(
        AD_LIST_ID,
        on ? { enabled: true, watchOnly: false } : { enabled: false },
      )
    },
    // Also when it fails halfway: the name server may be on already.
    onSettled: () =>
      Promise.all([
        queryClient.invalidateQueries({ queryKey: queryKeys.settings }),
        queryClient.invalidateQueries({ queryKey: queryKeys.lookups }),
        queryClient.invalidateQueries({ queryKey: queryKeys.blocking }),
        queryClient.invalidateQueries({ queryKey: queryKeys.history }),
      ]),
  })
}

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import {
  createRule,
  deleteRule,
  getBlocking,
  getChanges,
  getDevicePreview,
  getProgramPreview,
  getWebsitesPreview,
  getRules,
  undoChange,
  updateBlocking,
  updateRule,
} from '@/api/client'
import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { CreateRuleRequest } from '@/api/generated/CreateRuleRequest'
import type { PauseChoice } from '@/api/generated/PauseChoice'
import type { UpdateRuleRequest } from '@/api/generated/UpdateRuleRequest'
import { blockingKeys, queryKeys } from '@/api/query-keys'

/** How blocking is doing. Kept fresh by the server's `blocking.changed` events. */
export function useBlocking() {
  return useQuery({ queryKey: blockingKeys.status, queryFn: getBlocking })
}

/** Every rule. */
export function useRules() {
  return useQuery({ queryKey: blockingKeys.rules, queryFn: getRules })
}

/** The last changes, newest first. */
export function useChanges() {
  return useQuery({ queryKey: blockingKeys.changes, queryFn: getChanges })
}

/** What a program did in the last week. Only asks while `enabled`. */
export function useProgramPreview(program: string, enabled: boolean) {
  return useQuery({
    queryKey: blockingKeys.preview(program),
    queryFn: () => getProgramPreview(program),
    enabled,
    // A refusal ("protected") is an answer, not something to try again.
    retry: false,
  })
}

/** What website names did in the last week. Only asks while `enabled`. */
export function useWebsitesPreview(names: string[], deviceId: number | null, enabled: boolean) {
  return useQuery({
    queryKey: blockingKeys.websitesPreview(names, deviceId),
    queryFn: () => getWebsitesPreview(names, deviceId),
    enabled,
    // A refusal ("never blocked", "not a name") is an answer, not something to try again.
    retry: false,
  })
}

/** What blocking all of a device's internet would touch, from the last week. */
export function useDevicePreview(deviceId: number, enabled: boolean) {
  return useQuery({
    queryKey: blockingKeys.devicePreview(deviceId),
    queryFn: () => getDevicePreview(deviceId),
    enabled,
    // A refusal ("protected") is an answer, not something to try again.
    retry: false,
  })
}

/** Everything about blocking is read again after a change, whoever else changed it too. */
function useRefreshBlocking() {
  const queryClient = useQueryClient()
  return () => queryClient.invalidateQueries({ queryKey: queryKeys.blocking })
}

/** Pauses blocking, or ends the pause. */
export function usePauseBlocking() {
  const refresh = useRefreshBlocking()
  return useMutation({
    mutationFn: (pause: PauseChoice) => updateBlocking({ pause }),
    onSuccess: refresh,
  })
}

/**
 * Makes a rule. Gives the rule and the id of the change that made it, which Undo needs: it is
 * read right after the make, while that change is still the newest.
 */
export function useCreateRule() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: async (request: CreateRuleRequest) => {
      const rule = await createRule(request)
      await queryClient.invalidateQueries({ queryKey: queryKeys.blocking })
      const status = queryClient.getQueryData<BlockingStatus>(blockingKeys.status)
      return { rule, changeId: status?.lastChangeId ?? null }
    },
  })
}

/** Changes a rule. */
export function useUpdateRule() {
  const refresh = useRefreshBlocking()
  return useMutation({
    mutationFn: ({ id, change }: { id: number; change: Partial<UpdateRuleRequest> }) =>
      updateRule(id, change),
    onSuccess: refresh,
  })
}

/** Removes a rule. */
export function useDeleteRule() {
  const refresh = useRefreshBlocking()
  return useMutation({
    mutationFn: (id: number) => deleteRule(id),
    onSuccess: refresh,
  })
}

/** Takes back the newest change that can be undone. */
export function useUndoChange() {
  const refresh = useRefreshBlocking()
  return useMutation({
    mutationFn: (id: number) => undoChange(id),
    // Also when it fails: the change may be gone, and the page should say what is left.
    onSettled: refresh,
  })
}

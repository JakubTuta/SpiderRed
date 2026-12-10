import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { getSpeedTests } from '@/api/client'
import { queryKeys } from '@/api/query-keys'
import { canTestSpeed, getSpeedTestStatus, startSpeedTest } from '@/api/speed-test'

/** While a test runs, ask the app how it goes this often. */
const RUNNING_REFRESH_MS = 500

/** Where the speed test stands. Off outside the desktop app. */
export function useSpeedTestStatus() {
  return useQuery({
    queryKey: queryKeys.speedTestStatus,
    queryFn: getSpeedTestStatus,
    enabled: canTestSpeed(),
    refetchInterval: (query) =>
      query.state.data?.state === 'running' ? RUNNING_REFRESH_MS : false,
  })
}

/** Starts a test. */
export function useStartSpeedTest() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: startSpeedTest,
    onSuccess: (status) => {
      queryClient.setQueryData(queryKeys.speedTestStatus, status)
    },
  })
}

/** The tests that were run before, newest first. Kept fresh by `speed-tests.changed`. */
export function useSpeedTests() {
  return useQuery({ queryKey: queryKeys.speedTests, queryFn: getSpeedTests })
}

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { connectRouter, forgetRouter, getRouter } from '@/api/client'
import type { ConnectRouterRequest } from '@/api/generated/ConnectRouterRequest'
import { queryKeys } from '@/api/query-keys'

/** How reading the router is going. Kept fresh by the server's `router.changed` events. */
export function useRouterStatus() {
  return useQuery({ queryKey: queryKeys.router, queryFn: getRouter })
}

/** Connects a router. The answer holds its state, so no refetch is needed for that. */
export function useConnectRouter() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (connection: ConnectRouterRequest) => connectRouter(connection),
    onSuccess: (status) => {
      queryClient.setQueryData(queryKeys.router, status)
      // The router's list adds names and links to the devices.
      void queryClient.invalidateQueries({ queryKey: queryKeys.devices })
    },
  })
}

/** Forgets the router and the names it gave. */
export function useForgetRouter() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: forgetRouter,
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.router })
      void queryClient.invalidateQueries({ queryKey: queryKeys.devices })
    },
  })
}

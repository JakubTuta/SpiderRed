import type { QueryClient } from '@tanstack/react-query'
import { useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'

import { getApiBaseUrl } from './base-url'
import { queryKeys } from './query-keys'

/** Server-sent event name → the query it makes stale. */
const EVENT_KEYS = {
  'network.changed': queryKeys.network,
  'devices.changed': queryKeys.devices,
  'connections.changed': queryKeys.connections,
} as const

/**
 * Opens the server's event stream and refetches whatever it says changed.
 * Events carry no data: the REST API stays the single source of truth.
 * Returns a function that closes the stream.
 */
export function connectEvents(queryClient: QueryClient, baseUrl: string): () => void {
  const source = new EventSource(`${baseUrl}/api/v1/events`)
  const refetchAll = () => void queryClient.invalidateQueries()

  for (const [eventName, key] of Object.entries(EVENT_KEYS)) {
    source.addEventListener(eventName, () => void queryClient.invalidateQueries({ queryKey: key }))
  }
  // Sent by the server when this client fell behind.
  source.addEventListener('resync', refetchAll)
  // Events may have been missed while the stream was down: refetch after a reconnection.
  let interrupted = false
  source.addEventListener('error', () => {
    interrupted = true
  })
  source.addEventListener('open', () => {
    if (interrupted) refetchAll()
    interrupted = false
  })

  return () => {
    source.close()
  }
}

/** Keeps the app live while it is mounted. */
export function useLiveUpdates(): void {
  const queryClient = useQueryClient()
  useEffect(() => {
    let disconnect: (() => void) | undefined
    let cancelled = false
    void getApiBaseUrl().then((baseUrl) => {
      if (!cancelled) disconnect = connectEvents(queryClient, baseUrl)
    })
    return () => {
      cancelled = true
      disconnect?.()
    }
  }, [queryClient])
}

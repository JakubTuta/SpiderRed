import type { QueryClient } from '@tanstack/react-query'
import { useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'

import { apiFetch } from './connection'
import { queryKeys } from './query-keys'
import { SseParser } from './sse'

/**
 * Server-sent event name → the queries it makes stale. The week report is built from devices
 * and history, so it follows both. `network.changed` and `traffic.changed` are far too frequent
 * for it. Who asks the home name server is read from the history too, so the saved counts
 * make it stale as well.
 */
const EVENT_KEYS = {
  'network.changed': [queryKeys.network],
  'devices.changed': [queryKeys.devices, queryKeys.insights],
  'connections.changed': [queryKeys.connections],
  'traffic.changed': [queryKeys.traffic],
  'history.changed': [queryKeys.history, queryKeys.insights, queryKeys.lookups],
  'lookups.changed': [queryKeys.lookups],
  'blocking.changed': [queryKeys.blocking],
  'router.changed': [queryKeys.router],
} as const

/** How long to wait before asking for the stream again, doubling up to the longest. */
export interface ReconnectDelay {
  shortestMs: number
  longestMs: number
}

const DEFAULT_DELAY: ReconnectDelay = { shortestMs: 1000, longestMs: 30_000 }

/**
 * Opens the server's event stream and refetches whatever it says changed.
 * Events carry no data: the REST API stays the single source of truth.
 *
 * The stream is read with `fetch`, because `EventSource` cannot send the token (ADR-019). When
 * it breaks, this reconnects with a growing pause. Events may have been missed meanwhile, so
 * everything is refetched after a reconnection.
 *
 * Returns a function that closes the stream.
 */
export function connectEvents(
  queryClient: QueryClient,
  delay: ReconnectDelay = DEFAULT_DELAY,
): () => void {
  const controller = new AbortController()
  void keepStreamOpen(queryClient, controller.signal, delay)
  return () => {
    controller.abort()
  }
}

async function keepStreamOpen(
  queryClient: QueryClient,
  signal: AbortSignal,
  delay: ReconnectDelay,
): Promise<void> {
  let interrupted = false
  let pause = delay.shortestMs
  while (!isAborted(signal)) {
    try {
      const response = await apiFetch('/api/v1/events', {
        headers: { Accept: 'text/event-stream' },
        signal,
      })
      if (!response.ok || response.body === null) throw new Error('no event stream')
      if (interrupted) void queryClient.invalidateQueries()
      interrupted = false
      pause = delay.shortestMs
      await readEvents(response.body, signal, (name) => {
        handleEvent(queryClient, name)
      })
      if (isAborted(signal)) return
    } catch {
      // Aborting is how the caller stops us. Anything else is a broken stream: try again.
      if (isAborted(signal)) return
    }
    interrupted = true
    await wait(pause, signal)
    pause = Math.min(pause * 2, delay.longestMs)
  }
}

/** Whether the caller has stopped us. A function, because the flag changes during `await`s. */
function isAborted(signal: AbortSignal): boolean {
  return signal.aborted
}

function handleEvent(queryClient: QueryClient, name: string): void {
  if (name === 'resync') {
    // Sent by the server when this client fell behind.
    void queryClient.invalidateQueries()
    return
  }
  const keys = (EVENT_KEYS as Record<string, readonly (readonly string[])[] | undefined>)[name]
  for (const queryKey of keys ?? []) void queryClient.invalidateQueries({ queryKey })
}

/** Reads the stream until it ends or `signal` aborts. */
async function readEvents(
  body: ReadableStream<Uint8Array>,
  signal: AbortSignal,
  onEvent: (name: string) => void,
): Promise<void> {
  const reader = body.getReader()
  const decoder = new TextDecoder()
  const parser = new SseParser()
  const stop = () => void reader.cancel().catch(() => undefined)
  signal.addEventListener('abort', stop, { once: true })
  try {
    for (;;) {
      const { done, value } = await reader.read()
      if (done) return
      for (const name of parser.push(decoder.decode(value, { stream: true }))) onEvent(name)
    }
  } finally {
    signal.removeEventListener('abort', stop)
  }
}

function wait(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    if (signal.aborted) {
      resolve()
      return
    }
    const timer = setTimeout(resolve, ms)
    signal.addEventListener(
      'abort',
      () => {
        clearTimeout(timer)
        resolve()
      },
      { once: true },
    )
  })
}

/** Keeps the app live while it is mounted. */
export function useLiveUpdates(): void {
  const queryClient = useQueryClient()
  useEffect(() => connectEvents(queryClient), [queryClient])
}

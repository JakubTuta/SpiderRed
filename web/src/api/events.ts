import type { QueryClient } from '@tanstack/react-query'
import { useQueryClient } from '@tanstack/react-query'
import { useEffect, useState } from 'react'

import { apiFetch } from './connection'
import type { LivePoint } from './generated/LivePoint'
import type { LiveSpeed } from './generated/LiveSpeed'
import { queryKeys } from './query-keys'
import { SseParser, type SseEvent } from './sse'

/** How much time the chart covers. The same as the server's: ten minutes. */
const LIVE_SECONDS_KEPT = 600

/**
 * Server-sent event name → the queries it makes stale. The week report is built from devices
 * and history, so it follows both. `network.changed` and `traffic.changed` are far too frequent
 * for it. A new device always comes with an alert, so the alerts follow the devices (there is no
 * `alerts.changed` event). Who asks the home name server is read from the history too, so the saved counts
 * make it stale as well.
 */
const EVENT_KEYS = {
  'network.changed': [queryKeys.network],
  'devices.changed': [queryKeys.devices, queryKeys.insights, queryKeys.alerts],
  'connections.changed': [queryKeys.connections],
  'traffic.changed': [queryKeys.traffic],
  'history.changed': [queryKeys.history, queryKeys.insights, queryKeys.lookups],
  'lookups.changed': [queryKeys.lookups],
  'blocking.changed': [queryKeys.blocking],
  'router.changed': [queryKeys.router],
  'quality.changed': [queryKeys.quality],
  'speed-tests.changed': [queryKeys.speedTests],
  'feed.changed': [queryKeys.feed],
} as const

/** When the stream is asked for again, and when it is given up on. */
interface StreamTiming {
  /** The first pause before asking again. It doubles up to `longestMs`. */
  shortestMs: number
  longestMs: number
  /**
   * A stream that sends nothing for this long is dead, even if the connection looks open. The
   * server sends a keep-alive line every 15 seconds.
   */
  silenceMs?: number
}

const DEFAULT_TIMING: StreamTiming = { shortestMs: 1000, longestMs: 30_000, silenceMs: 45_000 }

/**
 * Opens the server's event stream and refetches whatever it says changed. Events carry no data:
 * the REST API stays the single source of truth. The one exception is `live.changed`, which
 * carries a new point of the speed chart, because refetching every few seconds would be
 * wasteful (ADR-040).
 *
 * The stream is read with `fetch`, because `EventSource` cannot send the token (ADR-019). When
 * it breaks, this reconnects with a growing pause. Events may have been missed meanwhile, so
 * everything is refetched after a reconnection.
 *
 * `onConnection` hears when the stream is up and when it is down.
 *
 * Returns a function that closes the stream.
 */
export function connectEvents(
  queryClient: QueryClient,
  timing: StreamTiming = DEFAULT_TIMING,
  onConnection: (connected: boolean) => void = () => undefined,
): () => void {
  const controller = new AbortController()
  void keepStreamOpen(queryClient, controller.signal, timing, onConnection)
  return () => {
    controller.abort()
  }
}

async function keepStreamOpen(
  queryClient: QueryClient,
  signal: AbortSignal,
  timing: StreamTiming,
  onConnection: (connected: boolean) => void,
): Promise<void> {
  let interrupted = false
  let pause = timing.shortestMs
  while (!isAborted(signal)) {
    try {
      const response = await apiFetch('/api/v1/events', {
        headers: { Accept: 'text/event-stream' },
        signal,
      })
      if (!response.ok || response.body === null) throw new Error('no event stream')
      if (interrupted) void queryClient.invalidateQueries()
      interrupted = false
      pause = timing.shortestMs
      onConnection(true)
      await readEvents(response.body, signal, timing.silenceMs, (event) => {
        handleEvent(queryClient, event)
      })
      if (isAborted(signal)) return
    } catch {
      // Aborting is how the caller stops us. Anything else is a broken stream: try again.
      if (isAborted(signal)) return
    }
    interrupted = true
    onConnection(false)
    await wait(pause, signal)
    pause = Math.min(pause * 2, timing.longestMs)
  }
}

/** Whether the caller has stopped us. A function, because the flag changes during `await`s. */
function isAborted(signal: AbortSignal): boolean {
  return signal.aborted
}

function handleEvent(queryClient: QueryClient, event: SseEvent): void {
  if (event.name === 'resync') {
    // Sent by the server when this client fell behind.
    void queryClient.invalidateQueries()
    return
  }
  if (event.name === 'live.changed') {
    addLivePoint(queryClient, event.data)
    return
  }
  const keys = (EVENT_KEYS as Record<string, readonly (readonly string[])[] | undefined>)[
    event.name
  ]
  for (const queryKey of keys ?? []) void queryClient.invalidateQueries({ queryKey })
}

/**
 * Adds the point of a `live.changed` event to the chart, when the chart has been loaded. A chart
 * that is not loaded yet starts from the whole list, which has this point already.
 */
function addLivePoint(queryClient: QueryClient, data: string): void {
  const point = parseLivePoint(data)
  if (point === null) return
  queryClient.setQueryData<LiveSpeed>(queryKeys.live, (old) =>
    old === undefined
      ? undefined
      : { ...old, points: [...old.points, point].slice(-livePointsKept(old.intervalMs)) },
  )
}

/** How many points make ten minutes when they are `intervalMs` apart. */
function livePointsKept(intervalMs: number): number {
  return Math.max(1, Math.round((LIVE_SECONDS_KEPT * 1000) / Math.max(1, intervalMs)))
}

/** The point in `data`, or `null` when the text is not one. The text comes from the network. */
function parseLivePoint(data: string): LivePoint | null {
  let value: unknown
  try {
    value = JSON.parse(data)
  } catch {
    return null
  }
  if (!isRecord(value) || typeof value.at !== 'string' || !isSpeed(value.thisPc)) return null
  if (value.wholeHome !== null && !isSpeed(value.wholeHome)) return null
  // Checked above: the shape is a `LivePoint`.
  return value as unknown as LivePoint
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null
}

function isSpeed(value: unknown): boolean {
  return (
    isRecord(value) &&
    typeof value.downloadBytesPerSec === 'number' &&
    typeof value.uploadBytesPerSec === 'number'
  )
}

/**
 * Reads the stream until it ends, goes silent for `silenceMs`, or `signal` aborts. A silent stream
 * is closed and counts as ended.
 */
async function readEvents(
  body: ReadableStream<Uint8Array>,
  signal: AbortSignal,
  silenceMs: number | undefined,
  onEvent: (event: SseEvent) => void,
): Promise<void> {
  const reader = body.getReader()
  const decoder = new TextDecoder()
  const parser = new SseParser()
  const stop = () => void reader.cancel().catch(() => undefined)
  signal.addEventListener('abort', stop, { once: true })
  try {
    for (;;) {
      const chunk = await readWithin(reader, silenceMs)
      if (chunk === 'silent') {
        stop()
        return
      }
      if (chunk.done) return
      for (const event of parser.push(decoder.decode(chunk.value, { stream: true }))) onEvent(event)
    }
  } finally {
    signal.removeEventListener('abort', stop)
  }
}

/** The next piece of the stream, or `'silent'` when none came within `ms`. */
function readWithin(
  reader: ReadableStreamDefaultReader<Uint8Array>,
  ms: number | undefined,
): Promise<ReadableStreamReadResult<Uint8Array> | 'silent'> {
  if (ms === undefined) return reader.read()
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      resolve('silent')
    }, ms)
    reader.read().then(
      (result) => {
        clearTimeout(timer)
        resolve(result)
      },
      (error: unknown) => {
        clearTimeout(timer)
        reject(error instanceof Error ? error : new Error('the event stream broke'))
      },
    )
  })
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

/**
 * Keeps the app live while it is mounted and the window can be seen. A window that is hidden
 * (the app sits in the tray) closes the stream, and a window that shows again opens it and
 * refetches, because events may have been missed. Says whether the stream is up. It starts as
 * up, so the first moments do not show a warning.
 */
export function useLiveUpdates(): boolean {
  const queryClient = useQueryClient()
  const [connected, setConnected] = useState(true)
  useEffect(() => {
    let close: (() => void) | undefined
    let wasHidden = false
    const follow = () => {
      if (document.visibilityState === 'hidden') {
        wasHidden = true
        close?.()
        close = undefined
        return
      }
      if (close !== undefined) return
      if (wasHidden) void queryClient.invalidateQueries()
      wasHidden = false
      close = connectEvents(queryClient, DEFAULT_TIMING, setConnected)
    }
    follow()
    document.addEventListener('visibilitychange', follow)
    return () => {
      document.removeEventListener('visibilitychange', follow)
      close?.()
    }
  }, [queryClient])
  return connected
}

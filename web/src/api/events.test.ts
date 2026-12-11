import { QueryClient } from '@tanstack/react-query'
import { waitFor } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { api, eventStream, emitEvent, endEventStreams } from '@/test/handlers'
import { server } from '@/test/server'

import { connectEvents } from './events'
import { historyKeys, queryKeys } from './query-keys'

const QUICK = { shortestMs: 5, longestMs: 20 }

const running: (() => void)[] = []

afterEach(() => {
  // A stream left open would reconnect into the next test.
  for (const stop of running.splice(0)) stop()
})

async function setup() {
  const client = new QueryClient()
  for (const key of Object.values(queryKeys)) client.setQueryData(key, [])
  const stop = connectEvents(client, QUICK)
  running.push(stop)
  await waitFor(() => {
    expect(eventStream.controllers).toHaveLength(1)
  })
  const isStale = (key: readonly string[]) => client.getQueryState(key)?.isInvalidated === true
  return { client, stop, isStale }
}

describe('connectEvents', () => {
  it('sends the token with the request for the stream', async () => {
    await setup()
    expect(eventStream.authorizations).toEqual(['Bearer test-token'])
  })

  it('makes only the matching query stale', async () => {
    const { isStale } = await setup()
    emitEvent('devices.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.devices)).toBe(true)
    })
    expect(isStale(queryKeys.network)).toBe(false)
    expect(isStale(queryKeys.connections)).toBe(false)
  })

  it('asks for the home name server again when it changes or history is saved', async () => {
    const { isStale } = await setup()

    emitEvent('lookups.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.lookups)).toBe(true)
    })
    expect(isStale(queryKeys.devices)).toBe(false)
    expect(isStale(queryKeys.insights)).toBe(false)
  })

  it('asks for the router again when it changes, and for nothing else', async () => {
    const { isStale } = await setup()

    emitEvent('router.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.router)).toBe(true)
    })
    expect(isStale(queryKeys.devices)).toBe(false)
    expect(isStale(queryKeys.blocking)).toBe(false)
  })

  it('asks for the connection quality again, and for nothing else, when it changes', async () => {
    const { isStale } = await setup()

    emitEvent('quality.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.quality)).toBe(true)
    })
    expect(isStale(queryKeys.devices)).toBe(false)
    expect(isStale(queryKeys.history)).toBe(false)
  })

  it('asks for the speed tests again, and for nothing else, when one is saved', async () => {
    const { isStale } = await setup()

    emitEvent('speed-tests.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.speedTests)).toBe(true)
    })
    expect(isStale(queryKeys.quality)).toBe(false)
    expect(isStale(queryKeys.history)).toBe(false)
  })

  it('asks for the live feed again, and for nothing else, when it has new lines', async () => {
    const { isStale } = await setup()

    emitEvent('feed.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.feed)).toBe(true)
    })
    expect(isStale(queryKeys.devices)).toBe(false)
    expect(isStale(queryKeys.connections)).toBe(false)
  })

  it('asks for rules, changes and the pause again when blocking changes', async () => {
    const { isStale } = await setup()

    emitEvent('blocking.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.blocking)).toBe(true)
    })
    expect(isStale(queryKeys.devices)).toBe(false)
    expect(isStale(queryKeys.history)).toBe(false)
  })

  it('asks for the week report again when devices or history change, but not for every poll', async () => {
    const { client, isStale } = await setup()

    emitEvent('network.changed')
    emitEvent('traffic.changed')
    emitEvent('connections.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.connections)).toBe(true)
    })
    expect(isStale(queryKeys.insights)).toBe(false)

    emitEvent('devices.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.insights)).toBe(true)
    })
    client.setQueryData(queryKeys.insights, [])
    expect(isStale(queryKeys.insights)).toBe(false)

    emitEvent('history.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.insights)).toBe(true)
    })
  })

  it('makes every history query stale when the history changed', async () => {
    const { client, isStale } = await setup()
    client.setQueryData(historyKeys.usage('day'), [])
    client.setQueryData(historyKeys.programs('week'), [])
    emitEvent('history.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.history)).toBe(true)
    })
    expect(isStale(historyKeys.usage('day'))).toBe(true)
    expect(isStale(historyKeys.programs('week'))).toBe(true)
    expect(isStale(queryKeys.devices)).toBe(false)
  })

  describe('live.changed', () => {
    const point = (second: number) => ({
      at: `2026-12-10T10:00:${String(second).padStart(2, '0')}Z`,
      thisPc: { downloadBytesPerSec: second, uploadBytesPerSec: 1 },
      wholeHome: null,
    })
    const start = { intervalMs: 2000, points: [point(0)] }

    /** What the chart holds after the event had time to arrive. */
    async function liveAfter(data: string, before: unknown = start) {
      const { client, isStale } = await setup()
      client.setQueryData(queryKeys.live, before)
      emitEvent('live.changed', data)
      emitEvent('devices.changed')
      // Events arrive in order: once the second is handled, the first has been too.
      await waitFor(() => {
        expect(isStale(queryKeys.devices)).toBe(true)
      })
      return client.getQueryData<{ points: unknown[] }>(queryKeys.live)
    }

    it('adds its point to the chart without asking the server again', async () => {
      const { client, isStale } = await setup()
      client.setQueryData(queryKeys.live, start)

      emitEvent('live.changed', JSON.stringify(point(2)))

      await waitFor(() => {
        expect(client.getQueryData<{ points: unknown[] }>(queryKeys.live)?.points).toHaveLength(2)
      })
      expect(isStale(queryKeys.live)).toBe(false)
    })

    it('keeps only the last ten minutes', async () => {
      const full = {
        intervalMs: 2000,
        points: Array.from({ length: 300 }, (_, i) => point(i % 60)),
      }

      const after = await liveAfter(JSON.stringify(point(59)), full)

      expect(after?.points).toHaveLength(300)
      expect(after?.points.at(-1)).toEqual(point(59))
    })

    it('keeps ten minutes whatever the time between readings is', async () => {
      const slow = {
        intervalMs: 10_000,
        points: Array.from({ length: 60 }, (_, i) => point(i % 60)),
      }

      const after = await liveAfter(JSON.stringify(point(59)), slow)

      expect(after?.points).toHaveLength(60)
      const quick = {
        intervalMs: 1000,
        points: Array.from({ length: 599 }, (_, i) => point(i % 60)),
      }
      const more = await liveAfter(JSON.stringify(point(59)), quick)
      expect(more?.points).toHaveLength(600)
    })

    it.each(['{', '{}', 'null', '{"at":"x","thisPc":{},"wholeHome":null}'])(
      'leaves the chart alone when the data is %s',
      async (data) => {
        const after = await liveAfter(data)

        expect(after?.points).toHaveLength(1)
      },
    )

    it('does not make a chart that was never loaded', async () => {
      const { client, isStale } = await setup()
      client.removeQueries({ queryKey: queryKeys.live })

      emitEvent('live.changed', JSON.stringify(point(2)))
      emitEvent('devices.changed')
      await waitFor(() => {
        expect(isStale(queryKeys.devices)).toBe(true)
      })

      expect(client.getQueryData(queryKeys.live)).toBeUndefined()
    })
  })

  it('ignores events it does not know', async () => {
    const { isStale } = await setup()
    emitEvent('something.else')
    emitEvent('devices.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.devices)).toBe(true)
    })
    expect(isStale(queryKeys.network)).toBe(false)
  })

  it('refetches everything after the server says we fell behind', async () => {
    const { isStale } = await setup()
    emitEvent('resync')
    await waitFor(() => {
      expect(Object.values(queryKeys).every(isStale)).toBe(true)
    })
  })

  it('refetches everything after a reconnection but not after the first connection', async () => {
    const { isStale } = await setup()
    // The first connection refetched nothing: a change event is handled before any other.
    emitEvent('devices.changed')
    await waitFor(() => {
      expect(isStale(queryKeys.devices)).toBe(true)
    })
    expect(isStale(queryKeys.network)).toBe(false)

    endEventStreams()
    await waitFor(() => {
      expect(Object.values(queryKeys).every(isStale)).toBe(true)
    })
    expect(eventStream.authorizations).toHaveLength(2)
  })

  it('gives up on a stream that goes silent and asks for a new one', async () => {
    const client = new QueryClient()
    running.push(connectEvents(client, { ...QUICK, silenceMs: 60 }))

    await waitFor(() => {
      expect(eventStream.authorizations).toHaveLength(2)
    })
  })

  it('keeps a stream that sends nothing but keep-alive lines', async () => {
    const client = new QueryClient()
    // Wide margins: a busy machine can hold a timer for tens of milliseconds, and the stream
    // must still count as alive. Seven beats take longer than one silence limit in total.
    running.push(connectEvents(client, { ...QUICK, silenceMs: 400 }))
    await waitFor(() => {
      expect(eventStream.controllers).toHaveLength(1)
    })

    for (let beat = 0; beat < 7; beat++) {
      eventStream.controllers[0]?.enqueue(new TextEncoder().encode(': keep-alive\n\n'))
      await new Promise((resolve) => setTimeout(resolve, 100))
    }

    expect(eventStream.authorizations).toHaveLength(1)
  })

  it('tells when the stream is down and when it is back', async () => {
    const client = new QueryClient()
    const states: boolean[] = []
    running.push(
      connectEvents(client, QUICK, (connected) => {
        states.push(connected)
      }),
    )
    await waitFor(() => {
      expect(states).toEqual([true])
    })

    endEventStreams()

    await waitFor(() => {
      expect(states).toEqual([true, false, true])
    })
  })

  it('closes the stream when stopped', async () => {
    const { stop } = await setup()
    stop()
    await waitFor(() => {
      expect(eventStream.controllers).toHaveLength(0)
    })
    // It does not come back.
    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(eventStream.authorizations).toHaveLength(1)
  })
})

describe('connectEvents pauses', () => {
  // Taken now, because the tests below replace the global one.
  const realSetTimeout = globalThis.setTimeout
  const realSleep = (ms: number) => new Promise((resolve) => realSetTimeout(resolve, ms))

  /** Real time for the app's requests to settle; fake time only moves when the test says so. */
  async function until(condition: () => boolean): Promise<void> {
    for (let tries = 0; tries < 500 && !condition(); tries++) await realSleep(4)
    expect(condition()).toBe(true)
  }

  /** Lets the app finish its request and start waiting, then returns how many requests it made. */
  async function untilWaiting(requests: () => number, count: number): Promise<void> {
    await until(() => requests() === count && vi.getTimerCount() === 1)
  }

  /** The server is up but never gives a stream. */
  function refuseAlways(requests: { count: number }): void {
    server.use(
      http.get(api('/api/v1/events'), () => {
        requests.count += 1
        return new HttpResponse(null, { status: 503 })
      }),
    )
  }

  afterEach(() => {
    vi.useRealTimers()
  })

  it('waits twice as long after each refusal, up to the longest pause', async () => {
    const requests = { count: 0 }
    refuseAlways(requests)
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    running.push(connectEvents(new QueryClient(), { shortestMs: 100, longestMs: 300 }))

    let seen = 0
    for (const pause of [100, 200, 300, 300]) {
      seen += 1
      await untilWaiting(() => requests.count, seen)
      await vi.advanceTimersByTimeAsync(pause - 1)
      await realSleep(25)
      expect(requests.count).toBe(seen)
      await vi.advanceTimersByTimeAsync(1)
    }
    await until(() => requests.count === seen + 1)
  })

  it('starts with the shortest pause again after a stream that worked', async () => {
    const requests = { count: 0 }
    const states: boolean[] = []
    // Two refusals, then the usual fake server answers.
    for (let refusal = 0; refusal < 2; refusal++) {
      server.use(
        http.get(
          api('/api/v1/events'),
          () => {
            requests.count += 1
            return new HttpResponse(null, { status: 503 })
          },
          { once: true },
        ),
      )
    }
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    running.push(
      connectEvents(new QueryClient(), { shortestMs: 100, longestMs: 800 }, (connected) => {
        states.push(connected)
      }),
    )

    await untilWaiting(() => requests.count, 1)
    await vi.advanceTimersByTimeAsync(100)
    await untilWaiting(() => requests.count, 2)
    await vi.advanceTimersByTimeAsync(200)
    await until(() => eventStream.controllers.length === 1)
    await until(() => states.includes(true))

    endEventStreams()
    await until(() => vi.getTimerCount() === 1)
    await vi.advanceTimersByTimeAsync(99)
    await realSleep(25)
    expect(eventStream.authorizations).toHaveLength(1)
    await vi.advanceTimersByTimeAsync(1)
    await until(() => eventStream.authorizations.length === 2)
    expect(states).toEqual([false, false, true, false, true])
  })

  it('stops waiting when it is closed', async () => {
    const requests = { count: 0 }
    refuseAlways(requests)
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const stop = connectEvents(new QueryClient(), { shortestMs: 100, longestMs: 300 })

    await untilWaiting(() => requests.count, 1)
    stop()
    expect(vi.getTimerCount()).toBe(0)
    await vi.advanceTimersByTimeAsync(10_000)
    await realSleep(25)
    expect(requests.count).toBe(1)
  })
})

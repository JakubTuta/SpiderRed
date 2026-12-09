import { QueryClient } from '@tanstack/react-query'
import { waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'

import { eventStream, emitEvent, endEventStreams } from '@/test/handlers'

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
    running.push(connectEvents(client, { ...QUICK, silenceMs: 80 }))
    await waitFor(() => {
      expect(eventStream.controllers).toHaveLength(1)
    })

    for (let beat = 0; beat < 10; beat++) {
      eventStream.controllers[0]?.enqueue(new TextEncoder().encode(': keep-alive\n\n'))
      await new Promise((resolve) => setTimeout(resolve, 25))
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

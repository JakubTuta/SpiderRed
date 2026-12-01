import { QueryClient } from '@tanstack/react-query'
import { describe, expect, it } from 'vitest'

import { FakeEventSource } from '@/test/fake-event-source'

import { connectEvents } from './events'
import { queryKeys } from './query-keys'

function setup() {
  const client = new QueryClient()
  for (const key of Object.values(queryKeys)) client.setQueryData(key, [])
  const stop = connectEvents(client, 'http://api.test')
  const source = FakeEventSource.instances[0]
  if (!source) throw new Error('no event source was opened')
  const isStale = (key: readonly string[]) => client.getQueryState(key)?.isInvalidated === true
  return { client, stop, source, isStale }
}

describe('connectEvents', () => {
  it('connects to the events endpoint', () => {
    const { source } = setup()
    expect(source.url).toBe('http://api.test/api/v1/events')
  })

  it('makes only the matching query stale', () => {
    const { source, isStale } = setup()
    source.emit('devices.changed')
    expect(isStale(queryKeys.devices)).toBe(true)
    expect(isStale(queryKeys.network)).toBe(false)
    expect(isStale(queryKeys.connections)).toBe(false)
  })

  it('refetches everything after the server says we fell behind', () => {
    const { source, isStale } = setup()
    source.emit('resync')
    expect(Object.values(queryKeys).every(isStale)).toBe(true)
  })

  it('refetches everything after a reconnection but not after the first connection', () => {
    const { source, isStale } = setup()
    source.emit('open')
    expect(Object.values(queryKeys).some(isStale)).toBe(false)

    source.emit('error')
    source.emit('open')
    expect(Object.values(queryKeys).every(isStale)).toBe(true)
  })

  it('closes the stream when stopped', () => {
    const { source, stop } = setup()
    stop()
    expect(source.closed).toBe(true)
  })
})

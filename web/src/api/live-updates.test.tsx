import { QueryClientProvider } from '@tanstack/react-query'
import { renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, describe, expect, it } from 'vitest'

import { eventStream } from '@/test/handlers'
import { createTestClient } from '@/test/render'

import { useLiveUpdates } from './events'
import { queryKeys } from './query-keys'

function show(state: 'visible' | 'hidden'): void {
  Object.defineProperty(document, 'visibilityState', { value: state, configurable: true })
  document.dispatchEvent(new Event('visibilitychange'))
}

afterEach(() => {
  show('visible')
})

describe('useLiveUpdates', () => {
  it('closes the event stream while the window is hidden and opens it again when it shows', async () => {
    const client = createTestClient()
    client.setQueryData(queryKeys.devices, [])
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    )
    const { unmount } = renderHook(() => useLiveUpdates(), { wrapper })
    await waitFor(() => {
      expect(eventStream.controllers).toHaveLength(1)
    })

    show('hidden')
    await waitFor(() => {
      expect(eventStream.controllers).toHaveLength(0)
    })

    show('visible')
    await waitFor(() => {
      expect(eventStream.controllers).toHaveLength(1)
    })
    // Events may have been missed while hidden.
    expect(client.getQueryState(queryKeys.devices)?.isInvalidated).toBe(true)
    unmount()
  })

  it('does not open the stream for a window that starts hidden', async () => {
    show('hidden')
    const client = createTestClient()
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    )
    const { unmount } = renderHook(() => useLiveUpdates(), { wrapper })

    await new Promise((resolve) => setTimeout(resolve, 100))
    expect(eventStream.controllers).toHaveLength(0)
    unmount()
  })
})

import { act, renderHook, waitFor } from '@testing-library/react'
import { HttpResponse, delay, http } from 'msw'
import { QueryClientProvider } from '@tanstack/react-query'
import type { ReactNode } from 'react'
import { describe, expect, it } from 'vitest'

import { queryKeys } from '@/api/query-keys'
import type { Settings } from '@/api/generated/Settings'
import { api, fake } from '@/test/handlers'
import { createTestClient } from '@/test/render'
import { server } from '@/test/server'

import { useUpdateSettings } from './use-settings'

describe('useUpdateSettings', () => {
  it('keeps the newest settings when the answers could arrive out of order', async () => {
    // The first answer is slow. Without care it lands last and puts the old settings back.
    let first = true
    server.use(
      http.patch(api('/api/v1/settings'), async ({ request }) => {
        const change = (await request.json()) as Partial<Settings>
        const wasFirst = first
        first = false
        fake.settings = { ...fake.settings, ...change }
        const answer = { ...fake.settings }
        if (wasFirst) await delay(80)
        return HttpResponse.json(answer)
      }),
    )
    const client = createTestClient()
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    )
    const { result } = renderHook(() => useUpdateSettings(), { wrapper })

    act(() => {
      result.current.mutate({ discoveryEnabled: true })
      result.current.mutate({ weeklyDigest: true })
    })

    await waitFor(() => {
      expect(client.getQueryData<Settings>(queryKeys.settings)?.weeklyDigest).toBe(true)
    })
    await new Promise((resolve) => setTimeout(resolve, 150))
    expect(client.getQueryData<Settings>(queryKeys.settings)).toMatchObject({
      discoveryEnabled: true,
      weeklyDigest: true,
    })
  })
})

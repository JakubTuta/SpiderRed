import { screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { HelperStatus } from '@/api/generated/HelperStatus'
import { getApiConnection, resetApiConnection } from '@/api/connection'
import { queryKeys } from '@/api/query-keys'
import { renderWithProviders } from '@/test/render'

import { HelperBanner } from './helper-banner'
import { HELPER_POLL_MS } from './use-helper-status'

const tauri = vi.hoisted(() => ({ invoke: vi.fn(), isTauri: vi.fn(() => true) }))
vi.mock('@tauri-apps/api/core', () => tauri)

/** Plays the desktop app: `helper_status` answers with whatever `state.now` says. */
function desktop(state: { now: HelperStatus }) {
  tauri.invoke.mockImplementation((command: string) => {
    if (command === 'helper_status') return Promise.resolve(state.now)
    if (command === 'api_connection') {
      return Promise.resolve({ baseUrl: 'http://127.0.0.1:1', token: 't' })
    }
    return Promise.reject(new Error(`unexpected command ${command}`))
  })
}

const BANNER = /background helper is not running/

beforeEach(() => {
  // The test setup points the page at a fixed address; the app is asked instead.
  vi.stubEnv('VITE_API_BASE_URL', '')
  resetApiConnection()
  tauri.invoke.mockReset()
  tauri.isTauri.mockReturnValue(true)
})

afterEach(() => {
  vi.unstubAllEnvs()
  resetApiConnection()
})

describe('HelperBanner', () => {
  it('stays quiet while the helper answers', async () => {
    desktop({ now: 'running' })
    renderWithProviders(<HelperBanner />)

    await waitFor(() => {
      expect(tauri.invoke).toHaveBeenCalledWith('helper_status')
    })
    expect(screen.queryByText(BANNER)).not.toBeInTheDocument()
  })

  it('says so when the helper stopped, and goes away when it is back', async () => {
    const state: { now: HelperStatus } = { now: 'stopped' }
    desktop(state)
    const { client } = renderWithProviders(<HelperBanner />)
    expect(await screen.findByRole('status')).toHaveTextContent(BANNER)

    state.now = 'running'
    await client.refetchQueries({ queryKey: queryKeys.helper })
    await waitFor(() => {
      expect(screen.queryByText(BANNER)).not.toBeInTheDocument()
    })
  })

  it('asks for a new connection and refetches everything when the helper is back', async () => {
    const state: { now: HelperStatus } = { now: 'stopped' }
    desktop(state)
    const { client } = renderWithProviders(<HelperBanner />)
    await screen.findByText(BANNER)
    client.setQueryData(queryKeys.devices, [])
    await getApiConnection()
    expect(tauri.invoke.mock.calls.filter(([name]) => name === 'api_connection')).toHaveLength(1)

    state.now = 'running'
    await client.refetchQueries({ queryKey: queryKeys.helper })

    expect(client.getQueryState(queryKeys.devices)?.isInvalidated).toBe(true)
    await getApiConnection()
    expect(tauri.invoke.mock.calls.filter(([name]) => name === 'api_connection')).toHaveLength(2)
  })

  it('does not refetch everything when the helper never stopped', async () => {
    desktop({ now: 'running' })
    const { client } = renderWithProviders(<HelperBanner />)
    client.setQueryData(queryKeys.devices, [])
    await waitFor(() => {
      expect(client.getQueryData(queryKeys.helper)).toBe('running')
    })

    await client.refetchQueries({ queryKey: queryKeys.helper })

    expect(client.getQueryState(queryKeys.devices)?.isInvalidated).toBe(false)
  })

  it('asks again every few seconds', async () => {
    desktop({ now: 'running' })
    const { client } = renderWithProviders(<HelperBanner />)
    await waitFor(() => {
      expect(client.getQueryData(queryKeys.helper)).toBe('running')
    })

    const observer = client.getQueryCache().find({ queryKey: queryKeys.helper })?.observers[0]
    expect(observer?.options.refetchInterval).toBe(HELPER_POLL_MS)
  })

  it('does not ask outside the desktop app', async () => {
    tauri.isTauri.mockReturnValue(false)
    renderWithProviders(<HelperBanner />)

    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(tauri.invoke).not.toHaveBeenCalled()
    expect(screen.queryByText(BANNER)).not.toBeInTheDocument()
  })
})

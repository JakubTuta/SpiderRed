import { screen, waitFor } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { HelperStatus } from '@/api/generated/HelperStatus'
import { getApiConnection, resetApiConnection } from '@/api/connection'
import { queryKeys } from '@/api/query-keys'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { HelperCard, helperView } from './helper-card'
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
  // With the desktop app, the page asks the address it was given (see `desktop` above).
  server.use(
    http.get('http://127.0.0.1:1/api/v1/health', () =>
      HttpResponse.json({ status: 'ok', version: '0.1.0', uptimeSecs: 1, mode: 'service' }),
    ),
  )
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

describe('HelperCard', () => {
  it('says all is well while the helper answers', async () => {
    desktop({ now: 'running' })
    renderWithProviders(<HelperCard slim={false} />)

    expect(await screen.findByText(/Background helper is running/)).toBeInTheDocument()
    expect(tauri.invoke).toHaveBeenCalledWith('helper_status')
    expect(screen.queryByText(BANNER)).not.toBeInTheDocument()
  })

  it('says so when the helper stopped, and goes away when it is back', async () => {
    const state: { now: HelperStatus } = { now: 'stopped' }
    desktop(state)
    const { client } = renderWithProviders(<HelperCard slim={false} />)
    expect(await screen.findByRole('status')).toHaveTextContent(BANNER)

    state.now = 'running'
    await client.refetchQueries({ queryKey: queryKeys.helper })
    expect(await screen.findByText(/Background helper is running/)).toBeInTheDocument()
    expect(screen.queryByText(BANNER)).not.toBeInTheDocument()
  })

  it('asks for a new connection and refetches everything when the helper is back', async () => {
    const state: { now: HelperStatus } = { now: 'stopped' }
    desktop(state)
    const { client } = renderWithProviders(<HelperCard slim={false} />)
    await screen.findByText(BANNER)
    client.setQueryData(queryKeys.devices, [])
    await getApiConnection()
    const asked = () => tauri.invoke.mock.calls.filter(([name]) => name === 'api_connection').length
    const before = asked()

    state.now = 'running'
    await client.refetchQueries({ queryKey: queryKeys.helper })

    expect(client.getQueryState(queryKeys.devices)?.isInvalidated).toBe(true)
    await getApiConnection()
    expect(asked()).toBe(before + 1)
  })

  it('does not refetch everything when the helper never stopped', async () => {
    desktop({ now: 'running' })
    const { client } = renderWithProviders(<HelperCard slim={false} />)
    client.setQueryData(queryKeys.devices, [])
    await waitFor(() => {
      expect(client.getQueryData(queryKeys.helper)).toBe('running')
    })

    await client.refetchQueries({ queryKey: queryKeys.helper })

    expect(client.getQueryState(queryKeys.devices)?.isInvalidated).toBe(false)
  })

  it('asks again every few seconds', async () => {
    desktop({ now: 'running' })
    const { client } = renderWithProviders(<HelperCard slim={false} />)
    await waitFor(() => {
      expect(client.getQueryData(queryKeys.helper)).toBe('running')
    })

    const observer = client.getQueryCache().find({ queryKey: queryKeys.helper })?.observers[0]
    expect(observer?.options.refetchInterval).toBe(HELPER_POLL_MS)
  })

  it('does not ask outside the desktop app', async () => {
    tauri.isTauri.mockReturnValue(false)
    renderWithProviders(<HelperCard slim={false} />)

    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(tauri.invoke).not.toHaveBeenCalled()
    expect(screen.queryByText(BANNER)).not.toBeInTheDocument()
  })

  it('shows only the icon, with the words as its name, when the menu is slim', async () => {
    desktop({ now: 'running' })
    renderWithProviders(<HelperCard slim />)

    const note = await screen.findByRole('status')
    expect(note).toHaveAccessibleName(/Background helper is running/)
    expect(note).not.toHaveTextContent(/running/)
  })
})

describe('helperView', () => {
  it('warns first when the helper stopped, whatever the mode', () => {
    expect(helperView('stopped', 'service')?.tone).toBe('warn')
  })

  it('says there is no helper when the backend runs in this window', () => {
    const view = helperView(undefined, 'inProcess')
    expect(view?.text).toMatch(/No background helper/)
    expect(view?.tone).toBe('neutral')
  })

  it('is good when the helper answers', () => {
    expect(helperView('running', 'service')?.tone).toBe('good')
    expect(helperView(undefined, 'service')?.tone).toBe('good')
  })

  it('says nothing while nothing is known', () => {
    expect(helperView(undefined, undefined)).toBeNull()
  })
})

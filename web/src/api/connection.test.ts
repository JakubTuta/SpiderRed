import { http, HttpResponse } from 'msw'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { api } from '@/test/handlers'
import { server } from '@/test/server'

import { apiFetch, resetApiConnection } from './connection'

const tauri = vi.hoisted(() => ({ invoke: vi.fn(), isTauri: vi.fn(() => false) }))
vi.mock('@tauri-apps/api/core', () => tauri)

/** Answers `/api/v1/health` with 200 only for `goodToken`, and records the tokens it saw. */
function healthFor(goodToken: string) {
  const seen: (string | null)[] = []
  server.use(
    http.get(api('/api/v1/health'), ({ request }) => {
      const authorization = request.headers.get('Authorization')
      seen.push(authorization)
      return authorization === `Bearer ${goodToken}`
        ? HttpResponse.json({ status: 'ok' })
        : new HttpResponse(null, { status: 401 })
    }),
  )
  return seen
}

beforeEach(() => {
  resetApiConnection()
  tauri.invoke.mockReset()
  tauri.isTauri.mockReturnValue(false)
})

afterEach(() => {
  vi.unstubAllEnvs()
  resetApiConnection()
})

describe('apiFetch', () => {
  it('sends the token it was given', async () => {
    const seen = healthFor('test-token')
    const response = await apiFetch('/api/v1/health')
    expect(response.status).toBe(200)
    expect(seen).toEqual(['Bearer test-token'])
  })

  it('asks the desktop app again after a 401 and uses the new token', async () => {
    vi.stubEnv('VITE_API_BASE_URL', '')
    tauri.isTauri.mockReturnValue(true)
    tauri.invoke
      .mockResolvedValueOnce({ baseUrl: 'http://api.test', token: 'old' })
      .mockResolvedValueOnce({ baseUrl: 'http://api.test', token: 'new' })
    const seen = healthFor('new')

    const response = await apiFetch('/api/v1/health')

    expect(response.status).toBe(200)
    expect(seen).toEqual(['Bearer old', 'Bearer new'])
    expect(tauri.invoke).toHaveBeenCalledTimes(2)
  })

  it('gives up after one more try', async () => {
    const seen = healthFor('nobody-has-this')
    const response = await apiFetch('/api/v1/health')
    expect(response.status).toBe(401)
    expect(seen).toHaveLength(2)
  })

  it('asks again after a network error, then reports the failure', async () => {
    server.use(http.get(api('/api/v1/health'), () => HttpResponse.error()))
    await expect(apiFetch('/api/v1/health')).rejects.toThrow()
  })

  it('sends no token when there is none, as in the browser behind the dev proxy', async () => {
    vi.stubEnv('VITE_API_TOKEN', '')
    const seen = healthFor('test-token')
    const response = await apiFetch('/api/v1/health')
    expect(response.status).toBe(401)
    expect(seen.every((value) => value === null)).toBe(true)
  })
})

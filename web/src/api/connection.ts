import { invoke, isTauri } from '@tauri-apps/api/core'

/** Where the backend lives and the token it expects (ADR-019). */
export interface ApiConnection {
  /** Address of the API. Empty means "the same address as this page". */
  baseUrl: string
  /** The bearer token, or `null` when something in between adds it. */
  token: string | null
}

/** What the desktop app's `api_connection` command answers. */
interface DesktopConnection {
  baseUrl: string
  token: string
}

let cached: Promise<ApiConnection> | undefined

/**
 * Where the backend lives.
 *
 * - Inside the desktop app: the app tells us its address and token.
 * - In a browser (`bun run dev:web`): the empty address, so requests go to the same address
 *   and the Vite dev server forwards `/api` to the backend and adds the token.
 * - `VITE_API_BASE_URL` and `VITE_API_TOKEN` override both (used by tests).
 */
export function getApiConnection(): Promise<ApiConnection> {
  cached ??= resolveConnection().catch((error: unknown) => {
    // Do not keep a failure: the next request asks again.
    cached = undefined
    throw error
  })
  return cached
}

/** Forgets the connection, so the next request asks again. Used after a failure. */
export function resetApiConnection(): void {
  cached = undefined
}

async function resolveConnection(): Promise<ApiConnection> {
  const baseUrl = import.meta.env.VITE_API_BASE_URL
  if (baseUrl !== undefined && baseUrl !== '') {
    const token = import.meta.env.VITE_API_TOKEN
    return { baseUrl, token: token === undefined || token === '' ? null : token }
  }
  if (isTauri()) return invoke<DesktopConnection>('api_connection')
  return { baseUrl: '', token: null }
}

/**
 * `fetch` for an API path. Adds the token. After a 401 or a network error it asks for the
 * connection again and tries once more, because the desktop app may have started another
 * backend in the meantime.
 */
export async function apiFetch(path: string, init: RequestInit = {}): Promise<Response> {
  for (let attempt = 0; ; attempt += 1) {
    const { baseUrl, token } = await getApiConnection()
    const headers = new Headers(init.headers)
    if (token !== null) headers.set('Authorization', `Bearer ${token}`)

    const lastAttempt = attempt > 0 || init.signal?.aborted === true
    let response: Response
    try {
      response = await fetch(`${baseUrl}${path}`, { ...init, headers })
    } catch (error) {
      if (lastAttempt) throw error
      resetApiConnection()
      continue
    }
    if (response.status === 401 && !lastAttempt) {
      resetApiConnection()
      continue
    }
    return response
  }
}

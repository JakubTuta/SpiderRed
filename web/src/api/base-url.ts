import { invoke, isTauri } from '@tauri-apps/api/core'

let cached: Promise<string> | undefined

/**
 * Where the backend lives.
 *
 * - Inside the desktop app: the app starts the backend on a random local port and tells us.
 * - In a browser (`bun run dev:web`): the empty string, so requests go to the same address
 *   and the Vite dev server forwards `/api` to the backend.
 * - `VITE_API_BASE_URL` overrides both (used by tests).
 */
export function getApiBaseUrl(): Promise<string> {
  cached ??= resolveBaseUrl()
  return cached
}

async function resolveBaseUrl(): Promise<string> {
  const override = import.meta.env.VITE_API_BASE_URL
  if (override !== undefined && override !== '') return override
  if (isTauri()) return invoke<string>('api_base_url')
  return ''
}

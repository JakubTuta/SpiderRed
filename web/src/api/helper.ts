import { invoke, isTauri } from '@tauri-apps/api/core'

import type { HelperStatus } from './generated/HelperStatus'

/**
 * Whether this page can ask for the helper's state: only the desktop app knows it. In a browser
 * (`bun run dev:web`) the backend is whatever the dev server forwards to.
 */
export function canAskHelper(): boolean {
  return isTauri()
}

/** Whether the desktop app reaches its backend now. */
export function getHelperStatus(): Promise<HelperStatus> {
  // `HelperStatus` is written by Rust and copied by `bun run gen:types`.
  return invoke<HelperStatus>('helper_status')
}

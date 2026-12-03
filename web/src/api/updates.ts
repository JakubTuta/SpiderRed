import { invoke, isTauri } from '@tauri-apps/api/core'

import type { UpdateStatus } from './generated/UpdateStatus'

/**
 * Whether this page runs inside the desktop app. Looking for new versions is the desktop app's
 * job (ADR-028): the background service makes no calls to the internet, so there is no HTTP
 * endpoint for it. In a browser (`bun run dev:web`) there is nothing to ask.
 */
export function canUpdate(): boolean {
  return isTauri()
}

// The three commands answer with `UpdateStatus`, a type that Rust writes and `bun run gen:types`
// copies, so the generic parameter is a statement about our own desktop app, not a guess.

/** What the app knows about newer versions. */
export function getUpdateStatus(): Promise<UpdateStatus> {
  return invoke<UpdateStatus>('update_status')
}

/** Looks for a newer version now. */
export function checkForUpdate(): Promise<UpdateStatus> {
  return invoke<UpdateStatus>('check_for_update')
}

/** Downloads and starts the installer. The app closes when it runs. */
export function installUpdate(): Promise<UpdateStatus> {
  return invoke<UpdateStatus>('install_update')
}

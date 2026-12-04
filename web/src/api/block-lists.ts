import { invoke, isTauri } from '@tauri-apps/api/core'

import type { BlockListRefresh } from './generated/BlockListRefresh'

/**
 * Whether this page runs inside the desktop app. Downloading the lists is the desktop app's job
 * (ADR-033): the background service makes no calls to the internet, so there is no HTTP endpoint
 * for it. In a browser (`bun run dev:web`) nothing is downloaded.
 */
export function canDownloadLists(): boolean {
  return isTauri()
}

// The two commands answer with `BlockListRefresh`, a type that Rust writes and `bun run
// gen:types` copies, so the generic parameter is a statement about our own desktop app.

/** What the app is doing about downloading the lists. */
export function getBlockListRefresh(): Promise<BlockListRefresh> {
  return invoke<BlockListRefresh>('block_list_status')
}

/**
 * Looks at the lists that are switched on now. With `force` every one of them is downloaded
 * again. Without it, only the ones that have no copy or whose copy is a week old.
 */
export function refreshBlockLists(force: boolean): Promise<BlockListRefresh> {
  return invoke<BlockListRefresh>('refresh_block_lists', { force })
}

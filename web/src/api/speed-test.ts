import { invoke, isTauri } from '@tauri-apps/api/core'

import type { SpeedTestStatus } from './generated/SpeedTestStatus'

/**
 * Whether this page runs inside the desktop app. The speed test calls a server on the internet,
 * and only the desktop app does that (ADR-042). In a browser (`bun run dev:web`) there is
 * nothing to ask.
 */
export function canTestSpeed(): boolean {
  return isTauri()
}

// Both commands answer with `SpeedTestStatus`, a type that Rust writes and `bun run gen:types`
// copies, so the generic parameter is a statement about our own desktop app, not a guess.

/** Where the test stands. */
export function getSpeedTestStatus(): Promise<SpeedTestStatus> {
  return invoke<SpeedTestStatus>('speed_test_status')
}

/** Starts a test. It runs in the app; ask for the status to see how it goes. */
export function startSpeedTest(): Promise<SpeedTestStatus> {
  return invoke<SpeedTestStatus>('start_speed_test')
}

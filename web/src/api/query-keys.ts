import type { HistoryRange } from './generated/HistoryRange'

/** Every TanStack Query key in the app. Keys match the server's `<resource>.changed` events. */
export const queryKeys = {
  network: ['network'] as const,
  devices: ['devices'] as const,
  connections: ['connections'] as const,
  traffic: ['traffic'] as const,
  settings: ['settings'] as const,
  history: ['history'] as const,
  insights: ['insights'] as const,
  lookups: ['lookups'] as const,
  updates: ['updates'] as const,
  helper: ['helper'] as const,
  health: ['health'] as const,
  alerts: ['alerts'] as const,
  blocking: ['blocking'] as const,
  router: ['router'] as const,
  live: ['live'] as const,
  feed: ['feed'] as const,
  /** Starts with `feed`, so a `feed.changed` event makes it stale too. */
  feedOpen: ['feed', 'open'] as const,
  quality: ['quality'] as const,
  speedTests: ['speed-tests'] as const,
  speedTestStatus: ['speed-test-status'] as const,
}

/** The device queries. Both start with `queryKeys.devices`, so one event makes them stale. */
export const deviceKeys = {
  detail: (id: number) => [...queryKeys.devices, id] as const,
}

/** The history queries. All start with `queryKeys.history`, so one event makes them all stale. */
export const historyKeys = {
  usage: (range: HistoryRange) => [...queryKeys.history, 'usage', range] as const,
  quality: (range: HistoryRange) => [...queryKeys.history, 'quality', range] as const,
  programs: (range: HistoryRange) => [...queryKeys.history, 'programs', range] as const,
  websites: (range: HistoryRange) => [...queryKeys.history, 'websites', range] as const,
  devices: (range: HistoryRange) => [...queryKeys.history, 'devices', range] as const,
  lookupDevices: (range: HistoryRange) => [...queryKeys.history, 'lookup-devices', range] as const,
  deviceLookups: (deviceId: number, range: HistoryRange) =>
    [...queryKeys.history, 'lookups', deviceId, range] as const,
  blocked: (range: HistoryRange) => [...queryKeys.history, 'blocked', range] as const,
  size: [...queryKeys.history, 'size'] as const,
}

/** The blocking queries. All start with `queryKeys.blocking`, so one event makes them all stale. */
export const blockingKeys = {
  status: [...queryKeys.blocking, 'status'] as const,
  rules: [...queryKeys.blocking, 'rules'] as const,
  changes: [...queryKeys.blocking, 'changes'] as const,
  lists: [...queryKeys.blocking, 'lists'] as const,
  check: (name: string) => [...queryKeys.blocking, 'check', name] as const,
  preview: (program: string) => [...queryKeys.blocking, 'preview', program] as const,
  devicePreview: (deviceId: number) => [...queryKeys.blocking, 'preview-device', deviceId] as const,
  websitesPreview: (names: string[], deviceId: number | null) =>
    [...queryKeys.blocking, 'preview-websites', names, deviceId] as const,
}

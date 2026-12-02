/** Every TanStack Query key in the app. Keys match the server's `<resource>.changed` events. */
export const queryKeys = {
  network: ['network'] as const,
  devices: ['devices'] as const,
  connections: ['connections'] as const,
  traffic: ['traffic'] as const,
  settings: ['settings'] as const,
}

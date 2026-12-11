import type { Device } from '@/api/generated/Device'

const HOUR_MS = 60 * 60 * 1000

/** How long a device counts as new: the day after it was first seen. */
export const NEW_WITHIN_MS = 24 * HOUR_MS

/** How long "new this week" counts. */
export const NEW_THIS_WEEK_MS = 7 * 24 * HOUR_MS

/**
 * Whether a device is new: first seen recently, and nobody gave it a name yet. The router and
 * this PC are never new. A named device is one the person has looked at.
 */
export function isNewDevice(device: Device, now: Date, withinMs = NEW_WITHIN_MS): boolean {
  if (device.isRouter || device.isThisPc || device.userName !== null) return false
  const first = Date.parse(device.firstSeen)
  return !Number.isNaN(first) && now.getTime() - first <= withinMs
}

/** The new devices, newest first. */
export function newDevices(
  devices: readonly Device[],
  now: Date,
  withinMs = NEW_WITHIN_MS,
): Device[] {
  return devices
    .filter((device) => isNewDevice(device, now, withinMs))
    .sort((a, b) => Date.parse(b.firstSeen) - Date.parse(a.firstSeen))
}

import type { Device } from '@/api/generated/Device'

import { kindLabels } from './device-kind'
import { isNewDevice, NEW_THIS_WEEK_MS } from './new-devices'
import type { DevicesFilter } from './search-params'

/** Whether the typed words appear in anything the person can see about the device. */
function matches(device: Device, search: string): boolean {
  const words = search.trim().toLowerCase()
  if (words === '') return true
  const seen = [
    device.name,
    device.vendor,
    device.model,
    device.mac,
    ...device.otherMacs,
    ...device.ips,
    kindLabels[device.kind],
  ]
  return seen.some((text) => text?.toLowerCase().includes(words) === true)
}

/** Whether a device belongs to one of the choices All, Online, Away and New. */
export function inFilter(device: Device, show: DevicesFilter, now: Date): boolean {
  if (show === 'all') return true
  if (show === 'online') return device.online
  if (show === 'away') return !device.online
  return isNewDevice(device, now, NEW_THIS_WEEK_MS)
}

/** The devices to show for what the person typed and picked. The order stays as it was sent. */
export function filterDevices(
  devices: readonly Device[],
  { search, show, now }: { search: string; show: DevicesFilter; now: Date },
): Device[] {
  return devices.filter((device) => matches(device, search) && inFilter(device, show, now))
}

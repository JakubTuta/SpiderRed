import type { Device } from '@/api/generated/Device'

import { kindLabels } from './device-kind'

/** Which devices to list. */
export type DeviceFilter = 'all' | 'online' | 'offline'

/** The order of the list: as the helper sends it (online first), or by name. */
export type DeviceSort = 'online' | 'name'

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

/** The devices to show for what the person typed, picked and chose to sort by. */
export function filterDevices(
  devices: Device[],
  { search, show, sort }: { search: string; show: DeviceFilter; sort: DeviceSort },
): Device[] {
  const shown = devices.filter(
    (device) =>
      matches(device, search) && (show === 'all' || (show === 'online') === device.online),
  )
  return sort === 'name' ? shown.sort((a, b) => a.name.localeCompare(b.name)) : shown
}

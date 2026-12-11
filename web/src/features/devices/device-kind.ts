import type { DeviceKind } from '@/api/generated/DeviceKind'
import type { IconName } from '@/components/kit/icon'

/** What a kind is called in a sentence like "Looks like a phone". */
export const kindLabels: Record<DeviceKind, string> = {
  router: 'router',
  computer: 'computer',
  phone: 'phone',
  tablet: 'tablet',
  tv: 'TV',
  speaker: 'speaker',
  printer: 'printer',
  gameConsole: 'game console',
  camera: 'camera',
  smartHome: 'smart-home gadget',
  storage: 'network drive',
  unknown: 'device',
}

/** The app's own icon for a kind of device (ADR-047). */
export const kindIconNames: Record<DeviceKind, IconName> = {
  router: 'router',
  computer: 'computer',
  phone: 'phone',
  tablet: 'phone',
  tv: 'tv',
  speaker: 'speaker',
  printer: 'printer',
  gameConsole: 'console',
  camera: 'camera',
  smartHome: 'bulb',
  storage: 'nas',
  unknown: 'unknown',
}

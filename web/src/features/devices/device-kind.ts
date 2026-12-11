import {
  CircleHelp,
  Gamepad2,
  HardDrive,
  House,
  Cctv,
  Monitor,
  Printer,
  Router,
  Smartphone,
  Speaker,
  Tablet,
  Tv,
  type LucideIcon,
} from 'lucide-react'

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

/** The icon that stands for a kind of device. */
export const kindIcons: Record<DeviceKind, LucideIcon> = {
  router: Router,
  computer: Monitor,
  phone: Smartphone,
  tablet: Tablet,
  tv: Tv,
  speaker: Speaker,
  printer: Printer,
  gameConsole: Gamepad2,
  camera: Cctv,
  smartHome: House,
  storage: HardDrive,
  unknown: CircleHelp,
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

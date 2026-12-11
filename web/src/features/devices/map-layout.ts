import type { Device } from '@/api/generated/Device'
import type { DeviceKind } from '@/api/generated/DeviceKind'

/** How many devices fit on the inner ring (cable) and on the outer ring (Wi-Fi, unknown). */
export const INNER_CAPACITY = 8
export const OUTER_CAPACITY = 16

/** How many similar devices it takes to fold them into one dot. */
const VENDOR_GROUP_MIN = 3
const PRIVATE_GROUP_MIN = 2

/** What a dot on the map stands for. */
export type MapNodeType = 'router' | 'device' | 'group' | 'more'

/** How a dot is joined to the router, when that is known. */
export type MapLink = 'wired' | 'wifi' | 'unknown'

/** Why devices were folded into one dot. */
export type GroupReason = 'sameMaker' | 'maybeOne'

/** One dot on the map. Positions are percentages of the map's width and height. */
export interface MapNode {
  /** Stable key: `router`, `device-4`, `group-…` or `more`. */
  key: string
  type: MapNodeType
  x: number
  y: number
  ring: 'center' | 'inner' | 'outer'
  /** The name under the dot. */
  label: string
  kind: DeviceKind
  /** The devices behind the dot, online first. A single device has one entry. */
  devices: Device[]
  online: boolean
  isNew: boolean
  link: MapLink
  reason: GroupReason | null
  /** For a "+N more" dot: how many devices it hides. */
  hidden: number
}

/** Everything the map draws. */
export interface MapLayout {
  nodes: MapNode[]
}

/** The words for many of one kind: "Phones", "Smart-home gadgets". */
const KIND_PLURALS: Record<DeviceKind, string> = {
  router: 'Routers',
  computer: 'Computers',
  phone: 'Phones',
  tablet: 'Tablets',
  tv: 'TVs',
  speaker: 'Speakers',
  printer: 'Printers',
  gameConsole: 'Game consoles',
  camera: 'Cameras',
  smartHome: 'Smart-home gadgets',
  storage: 'Network drives',
  unknown: 'Devices',
}

/** How a device is joined to the router: cable, Wi-Fi or "we can't tell". */
export function linkOf(device: Device): MapLink {
  if (device.link === null) return 'unknown'
  return device.link.kind === 'wired' ? 'wired' : 'wifi'
}

function onlineFirst(devices: readonly Device[]): Device[] {
  return [...devices].sort((a, b) => Number(b.online) - Number(a.online))
}

function sharedLink(devices: readonly Device[]): MapLink {
  const first = devices[0]
  if (first === undefined) return 'unknown'
  const link = linkOf(first)
  return devices.every((device) => linkOf(device) === link) ? link : 'unknown'
}

function single(
  device: Device,
  isNew: (device: Device) => boolean,
): Omit<MapNode, 'x' | 'y' | 'ring'> {
  return {
    key: `device-${String(device.id)}`,
    type: 'device',
    label: device.name,
    kind: device.kind,
    devices: [device],
    online: device.online,
    isNew: isNew(device),
    link: linkOf(device),
    reason: null,
    hidden: 0,
  }
}

function group(
  key: string,
  label: string,
  reason: GroupReason,
  members: readonly Device[],
): Omit<MapNode, 'x' | 'y' | 'ring'> {
  const devices = onlineFirst(members)
  return {
    key,
    type: 'group',
    label,
    kind: devices[0]?.kind ?? 'unknown',
    devices,
    online: devices.some((device) => device.online),
    isNew: false,
    link: sharedLink(devices),
    reason,
    hidden: 0,
  }
}

/**
 * Folds devices that are probably the same thing into one dot each. Devices with a private
 * address and the same self-given name may be one device that shows up twice. Three or more
 * unnamed devices of one kind from one maker (six smart bulbs) become one dot.
 */
function fold(
  devices: readonly Device[],
  isNew: (device: Device) => boolean,
): Omit<MapNode, 'x' | 'y' | 'ring'>[] {
  const taken = new Set<number>()
  const folded: Omit<MapNode, 'x' | 'y' | 'ring'>[] = []

  const maybeOne = new Map<string, Device[]>()
  for (const device of devices) {
    if (device.userName !== null || !device.usesPrivateAddress || device.discoveredName === null) {
      continue
    }
    const key = `${device.discoveredName}\u0000${device.kind}`
    maybeOne.set(key, [...(maybeOne.get(key) ?? []), device])
  }
  for (const [key, members] of maybeOne) {
    if (members.length < PRIVATE_GROUP_MIN) continue
    const first = members[0]
    if (first === undefined) continue
    members.forEach((member) => taken.add(member.id))
    folded.push(group(`group-maybe-${key}`, first.name, 'maybeOne', members))
  }

  const sameMaker = new Map<string, Device[]>()
  for (const device of devices) {
    if (taken.has(device.id)) continue
    if (device.userName !== null || device.vendor === null || device.kind === 'unknown') continue
    if (isNew(device)) continue
    const key = `${device.vendor}\u0000${device.kind}`
    sameMaker.set(key, [...(sameMaker.get(key) ?? []), device])
  }
  for (const [key, members] of sameMaker) {
    if (members.length < VENDOR_GROUP_MIN) continue
    const first = members[0]
    if (first === undefined) continue
    members.forEach((member) => taken.add(member.id))
    folded.push(group(`group-maker-${key}`, KIND_PLURALS[first.kind], 'sameMaker', members))
  }

  for (const device of devices) {
    if (!taken.has(device.id)) folded.push(single(device, isNew))
  }
  return folded
}

/** A point on an ellipse around the middle of the map, in percent. */
function onRing(index: number, count: number, startDegrees: number, rx: number, ry: number) {
  const angle = ((startDegrees + (360 / count) * index) * Math.PI) / 180
  return { x: 50 + rx * Math.cos(angle), y: 50 + ry * Math.sin(angle) }
}

/**
 * Places the devices on the map. The router is in the middle. Devices joined by cable sit on
 * the inner ring, everything else on the outer ring, and This PC is fixed at the top. Devices
 * that do not fit become one "+N more" dot that leads to the list. `pinned` is a device that
 * must stay on the map, such as the one that is picked.
 */
export function layoutMap(
  devices: readonly Device[],
  options: { isNew: (device: Device) => boolean; pinned?: number | null },
): MapLayout {
  const router = devices.find((device) => device.isRouter)
  const thisPc = devices.find((device) => device.isThisPc)
  const others = devices.filter((device) => !device.isRouter && !device.isThisPc)

  const folded = fold(others, options.isNew)
  // Ones that must stay and ones people look at first (new, online) come before the rest.
  const rank = (node: Omit<MapNode, 'x' | 'y' | 'ring'>) =>
    node.devices.some((device) => device.id === options.pinned)
      ? 0
      : node.isNew
        ? 1
        : node.online
          ? 2
          : 3
  const ordered = [...folded].sort((a, b) => rank(a) - rank(b))

  // Who stays on the map depends on rank, but where a dot sits does not: the dots keep the order
  // of `folded`, so picking a device or a device turning old never moves the others.
  const outerRoom = OUTER_CAPACITY - (thisPc === undefined ? 0 : 1)
  const room = { inner: INNER_CAPACITY, outer: outerRoom - 1 }
  const used = { inner: 0, outer: 0 }
  const kept = new Set<(typeof ordered)[number]>()
  const overflow: typeof ordered = []
  for (const node of ordered) {
    const ring = node.link === 'wired' ? 'inner' : 'outer'
    if (used[ring] < room[ring]) {
      used[ring] += 1
      kept.add(node)
    } else overflow.push(node)
  }
  // Without overflow the last outer place is free for a normal dot.
  if (overflow.length === 1 && used.outer === room.outer && overflow[0]?.link !== 'wired') {
    const last = overflow.pop()
    if (last !== undefined) kept.add(last)
  }
  const inner = folded.filter((node) => kept.has(node) && node.link === 'wired')
  const outer = folded.filter((node) => kept.has(node) && node.link !== 'wired')
  const hiddenDevices = overflow.reduce((sum, node) => sum + node.devices.length, 0)

  const nodes: MapNode[] = []
  if (router !== undefined) {
    nodes.push({
      ...single(router, options.isNew),
      type: 'router',
      key: 'router',
      x: 50,
      y: 50,
      ring: 'center',
    })
  }

  const outerNodes: (Omit<MapNode, 'x' | 'y' | 'ring'> | 'more')[] = []
  if (thisPc !== undefined) outerNodes.push(single(thisPc, options.isNew))
  outerNodes.push(...outer)
  if (hiddenDevices > 0) outerNodes.push('more')

  outerNodes.forEach((node, index) => {
    const at = onRing(index, outerNodes.length, -90, 39, 36)
    if (node === 'more') {
      nodes.push({
        key: 'more',
        type: 'more',
        label: `+${String(hiddenDevices)} more`,
        kind: 'unknown',
        devices: [],
        online: false,
        isNew: false,
        link: 'unknown',
        reason: null,
        hidden: hiddenDevices,
        ring: 'outer',
        ...at,
      })
    } else {
      nodes.push({ ...node, ring: 'outer', ...at })
    }
  })
  inner.forEach((node, index) => {
    nodes.push({ ...node, ring: 'inner', ...onRing(index, inner.length, -20, 20, 18) })
  })
  return { nodes }
}

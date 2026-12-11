import { describe, expect, it } from 'vitest'

import type { Device } from '@/api/generated/Device'

import { layoutMap, OUTER_CAPACITY } from './map-layout'

function device(id: number, change: Partial<Device> = {}): Device {
  return {
    id,
    mac: `aa:bb:cc:00:00:${id.toString(16).padStart(2, '0')}`,
    otherMacs: [],
    name: `Device ${String(id)}`,
    userName: null,
    discoveredName: null,
    model: null,
    vendor: null,
    kind: 'unknown',
    isRouter: false,
    isThisPc: false,
    usesPrivateAddress: false,
    online: true,
    ips: [`192.168.1.${String(id)}`],
    firstSeen: '2026-01-01T10:00:00Z',
    lastSeen: '2026-12-01T10:00:00Z',
    link: null,
    ...change,
  }
}

const router = device(1, { isRouter: true, name: 'Your router', kind: 'router' })
const thisPc = device(2, { isThisPc: true, name: 'This PC', kind: 'computer' })
const never = () => false

describe('layoutMap', () => {
  it('puts the router in the middle and This PC at the top', () => {
    const { nodes } = layoutMap([router, thisPc, device(3)], { isNew: never })
    const middle = nodes.find((node) => node.type === 'router')
    const pc = nodes.find((node) => node.key === 'device-2')
    expect(middle).toMatchObject({ x: 50, y: 50, ring: 'center' })
    expect(pc?.ring).toBe('outer')
    expect(pc?.x).toBeCloseTo(50)
    expect(pc?.y).toBeLessThan(20)
  })

  it('puts devices joined by cable inside and Wi-Fi or unknown links outside', () => {
    const { nodes } = layoutMap(
      [
        router,
        device(3, { link: { kind: 'wired', port: 2 } }),
        device(4, { link: { kind: 'wifi', band: 'ghz5', signalDbm: -50 } }),
        device(5),
      ],
      { isNew: never },
    )
    const ring = (key: string) => nodes.find((node) => node.key === key)?.ring
    expect(ring('device-3')).toBe('inner')
    expect(ring('device-4')).toBe('outer')
    expect(ring('device-5')).toBe('outer')
    expect(nodes.find((node) => node.key === 'device-5')?.link).toBe('unknown')
  })

  it('folds three or more unnamed devices of one maker and kind into one dot', () => {
    const bulbs = [3, 4, 5, 6].map((id) =>
      device(id, { kind: 'smartHome', vendor: 'Philips', online: id !== 6 }),
    )
    const { nodes } = layoutMap(
      [router, ...bulbs, device(7, { kind: 'smartHome', vendor: 'IKEA' })],
      {
        isNew: never,
      },
    )
    const groups = nodes.filter((node) => node.type === 'group')
    expect(groups).toHaveLength(1)
    expect(groups[0]).toMatchObject({
      label: 'Smart-home gadgets',
      reason: 'sameMaker',
      online: true,
    })
    expect(groups[0]?.devices).toHaveLength(4)
    expect(groups[0]?.devices.at(-1)?.online).toBe(false)
    expect(nodes.some((node) => node.key === 'device-7')).toBe(true)
  })

  it('does not fold a device that has a name from the person or is new', () => {
    const bulbs = [3, 4, 5].map((id) => device(id, { kind: 'smartHome', vendor: 'Philips' }))
    const named = [
      bulbs[0],
      bulbs[1],
      device(5, { kind: 'smartHome', vendor: 'Philips', userName: 'Lamp' }),
    ]
    expect(
      layoutMap([router, ...named.filter((d) => d !== undefined)], { isNew: never }).nodes.some(
        (node) => node.type === 'group',
      ),
    ).toBe(false)
    expect(
      layoutMap([router, ...bulbs], { isNew: (d) => d.id === 3 }).nodes.some(
        (node) => node.type === 'group',
      ),
    ).toBe(false)
  })

  it('says "maybe one" for private-address devices that gave the same name', () => {
    const twins = [3, 4].map((id) =>
      device(id, {
        kind: 'phone',
        usesPrivateAddress: true,
        discoveredName: 'Galaxy S23',
        name: 'Galaxy S23',
      }),
    )
    const { nodes } = layoutMap([router, ...twins], { isNew: never })
    expect(nodes.find((node) => node.type === 'group')).toMatchObject({
      label: 'Galaxy S23',
      reason: 'maybeOne',
    })
  })

  it('shows the rest as a "+N more" dot when the outer ring is full', () => {
    const crowd = Array.from({ length: 30 }, (_, index) => device(10 + index))
    const { nodes } = layoutMap([router, thisPc, ...crowd], { isNew: never })
    const more = nodes.find((node) => node.type === 'more')
    const outer = nodes.filter((node) => node.ring === 'outer')
    expect(outer).toHaveLength(OUTER_CAPACITY)
    expect(more?.hidden).toBe(30 - (OUTER_CAPACITY - 2))
    expect(more?.label).toBe(`+${String(more?.hidden)} more`)
  })

  it('uses the last outer place for a device when nothing overflows', () => {
    const crowd = Array.from({ length: OUTER_CAPACITY - 1 }, (_, index) => device(10 + index))
    const { nodes } = layoutMap([router, thisPc, ...crowd], { isNew: never })
    expect(nodes.some((node) => node.type === 'more')).toBe(false)
    expect(nodes.filter((node) => node.type === 'device')).toHaveLength(OUTER_CAPACITY)
  })

  it('keeps the picked device on the map and shows online and new devices first', () => {
    const crowd = Array.from({ length: 30 }, (_, index) =>
      device(10 + index, { online: index % 2 === 0 }),
    )
    const { nodes } = layoutMap([router, thisPc, ...crowd], { isNew: never, pinned: 39 })
    expect(nodes.some((node) => node.key === 'device-39')).toBe(true)
    const shown = nodes.filter((node) => node.type === 'device' && node.key !== 'device-2')
    expect(shown.filter((node) => node.online).length).toBeGreaterThan(
      shown.filter((node) => !node.online).length,
    )
  })

  it('keeps every dot in its place when a device is picked', () => {
    const few = [device(3), device(4), device(5), device(6)]
    const before = layoutMap([router, thisPc, ...few], { isNew: never })
    const after = layoutMap([router, thisPc, ...few], { isNew: never, pinned: 5 })
    expect(after.nodes.map((node) => [node.key, node.x, node.y])).toEqual(
      before.nodes.map((node) => [node.key, node.x, node.y]),
    )
  })

  it('keeps the dots in place when the picked device is one that would not fit', () => {
    const crowd = Array.from({ length: 30 }, (_, index) => device(10 + index))
    const before = layoutMap([router, thisPc, ...crowd], { isNew: never })
    const after = layoutMap([router, thisPc, ...crowd], { isNew: never, pinned: 39 })
    const at = (layout: typeof before) => new Map(layout.nodes.map((n) => [n.key, [n.x, n.y]]))
    const was = at(before)
    for (const [key, place] of at(after)) {
      const old = was.get(key)
      // A dot that stays on the map stays where it was, except those that make room.
      if (old !== undefined && key !== 'more') expect(place).toEqual(old)
    }
  })

  it('works without a router and without This PC', () => {
    const { nodes } = layoutMap([device(3)], { isNew: never })
    expect(nodes.map((node) => node.key)).toEqual(['device-3'])
  })
})

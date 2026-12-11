import { describe, expect, it } from 'vitest'

import type { Device } from '@/api/generated/Device'

import { filterDevices } from './filter-devices'

function device(id: number, change: Partial<Device>): Device {
  return {
    id,
    mac: `AA:BB:CC:00:00:0${id}`,
    otherMacs: [],
    name: `Device ${id}`,
    userName: null,
    discoveredName: null,
    model: null,
    vendor: null,
    kind: 'unknown',
    isRouter: false,
    isThisPc: false,
    usesPrivateAddress: false,
    online: true,
    ips: [`192.168.1.${id}`],
    firstSeen: '2026-12-01T10:00:00Z',
    lastSeen: '2026-12-01T10:00:00Z',
    link: null,
    ...change,
  }
}

const devices = [
  device(1, { name: 'Mia phone', kind: 'phone', vendor: 'Samsung' }),
  device(2, { name: 'Living room TV', kind: 'tv', online: false, model: 'Bravia' }),
  device(3, { name: 'Anna laptop', kind: 'computer', otherMacs: ['11:22:33:44:55:66'] }),
]
const now = new Date('2026-12-02T10:00:00Z')
const all = { search: '', show: 'all', now } as const

describe('filterDevices', () => {
  it('keeps every device in the order it was given when nothing is asked', () => {
    expect(filterDevices(devices, all).map((d) => d.id)).toEqual([1, 2, 3])
  })

  it('finds a device by name, maker, model, kind or address, ignoring case', () => {
    const ids = (search: string) => filterDevices(devices, { ...all, search }).map((d) => d.id)
    expect(ids('MIA')).toEqual([1])
    expect(ids('samsung')).toEqual([1])
    expect(ids('bravia')).toEqual([2])
    expect(ids('computer')).toEqual([3])
    expect(ids('192.168.1.2')).toEqual([2])
    expect(ids('aa:bb:cc:00:00:03')).toEqual([3])
    expect(ids('11:22:33')).toEqual([3])
    expect(ids('nothing like this')).toEqual([])
  })

  it('ignores spaces around the words', () => {
    expect(filterDevices(devices, { ...all, search: '  mia ' }).map((d) => d.id)).toEqual([1])
  })

  it('shows only devices that are online, or only those that are away', () => {
    expect(filterDevices(devices, { ...all, show: 'online' }).map((d) => d.id)).toEqual([1, 3])
    expect(filterDevices(devices, { ...all, show: 'away' }).map((d) => d.id)).toEqual([2])
  })

  it('shows devices first seen this week and not named yet as new', () => {
    const list = [
      device(1, { firstSeen: '2026-12-01T10:00:00Z' }),
      device(2, { firstSeen: '2026-12-01T10:00:00Z', userName: 'Kitchen radio' }),
      device(3, { firstSeen: '2026-10-01T10:00:00Z' }),
    ]
    expect(filterDevices(list, { ...all, show: 'new' }).map((d) => d.id)).toEqual([1])
  })

  it('does not touch the list it was given', () => {
    filterDevices(devices, { ...all, show: 'online' })
    expect(devices.map((d) => d.id)).toEqual([1, 2, 3])
  })
})

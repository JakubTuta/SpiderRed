import { describe, expect, it } from 'vitest'

import type { Device } from '@/api/generated/Device'

import { isNewDevice, newDevices } from './new-devices'

const NOW = new Date('2026-12-10T12:00:00Z')

function device(overrides: Partial<Device>): Device {
  return {
    id: 1,
    mac: 'aa:bb:cc:dd:ee:01',
    otherMacs: [],
    name: 'Unnamed device',
    userName: null,
    discoveredName: null,
    model: null,
    vendor: null,
    kind: 'unknown',
    isRouter: false,
    isThisPc: false,
    usesPrivateAddress: false,
    online: true,
    ips: [],
    firstSeen: '2026-12-10T11:00:00Z',
    lastSeen: '2026-12-10T11:00:00Z',
    link: null,
    ...overrides,
  }
}

describe('isNewDevice', () => {
  it('is new when it joined in the last day and has no name from the person', () => {
    expect(isNewDevice(device({}), NOW)).toBe(true)
  })

  it('is not new after a day', () => {
    expect(isNewDevice(device({ firstSeen: '2026-12-09T11:00:00Z' }), NOW)).toBe(false)
  })

  it('is not new once the person named it', () => {
    expect(isNewDevice(device({ userName: 'Anna phone' }), NOW)).toBe(false)
  })

  it('is never new for the router or this PC', () => {
    expect(isNewDevice(device({ isRouter: true }), NOW)).toBe(false)
    expect(isNewDevice(device({ isThisPc: true }), NOW)).toBe(false)
  })

  it('follows a longer window for "new this week"', () => {
    const old = device({ firstSeen: '2026-12-06T12:00:00Z' })
    expect(isNewDevice(old, NOW)).toBe(false)
    expect(isNewDevice(old, NOW, 7 * 24 * 60 * 60 * 1000)).toBe(true)
  })
})

describe('newDevices', () => {
  it('lists the newest first', () => {
    const list = newDevices(
      [
        device({ id: 1, firstSeen: '2026-12-10T08:00:00Z' }),
        device({ id: 2, firstSeen: '2026-12-10T11:30:00Z' }),
        device({ id: 3, userName: 'Named' }),
      ],
      NOW,
    )
    expect(list.map((d) => d.id)).toEqual([2, 1])
  })
})

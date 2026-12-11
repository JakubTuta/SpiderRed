import { describe, expect, it } from 'vitest'

import type { Device } from '@/api/generated/Device'

import {
  connectionText,
  kindAndMaker,
  kindText,
  makerText,
  parseDeviceId,
  saidText,
  serviceText,
  SOURCE_TEXT,
  statusText,
} from './device-text'

describe('serviceText', () => {
  it('says what a known service is', () => {
    expect(serviceText('_googlecast._tcp')).toBe(
      'Google Cast (Chromecast, Google TV, some TVs and speakers)',
    )
    expect(serviceText('_ipp._tcp')).toBe('Printing')
  })

  it('keeps the technical name of a service it does not know', () => {
    expect(serviceText('_acme-widget._tcp')).toBe('_acme-widget._tcp')
  })
})

describe('saidText', () => {
  it('puts the name and the model together', () => {
    expect(saidText({ name: 'Living room', model: 'Cast 2' })).toBe('Living room (model Cast 2)')
  })

  it('says only what was said', () => {
    expect(saidText({ name: 'Living room', model: null })).toBe('Living room')
    expect(saidText({ name: null, model: 'Cast 2' })).toBe('Model Cast 2')
    expect(saidText({ name: null, model: null })).toBe('')
  })
})

describe('parseDeviceId', () => {
  it('reads a whole number', () => {
    expect(parseDeviceId('17')).toBe(17)
  })

  it('refuses anything else', () => {
    for (const text of ['', 'abc', '1.5', '-3', '12abc', ' 4', '99999999999999999999']) {
      expect(parseDeviceId(text), text).toBeNull()
    }
  })
})

describe('SOURCE_TEXT', () => {
  it('has words for every source the backend knows', () => {
    expect(Object.keys(SOURCE_TEXT).sort()).toEqual(['dns', 'mdns', 'netbios', 'router', 'ssdp'])
  })
})

const phone: Device = {
  id: 1,
  mac: 'aa:bb:cc:00:00:01',
  otherMacs: [],
  name: "Anna's iPhone",
  userName: null,
  discoveredName: null,
  model: null,
  vendor: 'Apple',
  kind: 'phone',
  isRouter: false,
  isThisPc: false,
  usesPrivateAddress: false,
  online: true,
  ips: ['192.168.1.23'],
  firstSeen: '2026-03-02T10:00:00Z',
  lastSeen: '2026-12-01T10:00:00Z',
  link: { kind: 'wifi', band: 'ghz5', signalDbm: -50 },
}

describe('device lines', () => {
  const now = new Date('2026-12-01T13:00:00Z')

  it('says online or away with how long ago it was seen', () => {
    expect(statusText(phone, new Date('2026-12-01T10:00:10Z'))).toBe('Online · seen just now')
    expect(statusText({ ...phone, online: false }, now)).toBe('Away · seen 3 hours ago')
  })

  it('says what the device probably is, and admits when it does not know', () => {
    expect(kindText(phone)).toBe('Probably a phone')
    expect(kindText({ ...phone, kind: 'unknown' })).toBe("We can't tell yet")
    expect(kindText({ ...phone, isRouter: true })).toBe('Your router')
    expect(kindText({ ...phone, isThisPc: true })).toBe('This PC')
  })

  it('says who made it, or why that is unknown', () => {
    expect(makerText(phone)).toBe('Apple')
    expect(makerText({ ...phone, vendor: null, usesPrivateAddress: true })).toBe(
      'Unknown: it uses a private address',
    )
    expect(makerText({ ...phone, vendor: null })).toBe("Unknown: we don't know this maker")
  })

  it('says how it is connected, or that we cannot tell', () => {
    expect(connectionText(phone)).toBe('Wi-Fi 5 GHz, strong signal')
    expect(connectionText({ ...phone, link: null })).toBe("We can't tell")
  })

  it('puts the kind and the maker on one line', () => {
    expect(kindAndMaker(phone)).toBe('Phone · Apple')
    expect(kindAndMaker({ ...phone, kind: 'unknown', vendor: null })).toBe(
      'Unknown kind · maker unknown',
    )
  })
})

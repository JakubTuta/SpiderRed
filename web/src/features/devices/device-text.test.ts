import { describe, expect, it } from 'vitest'

import { parseDeviceId, saidText, serviceText, SOURCE_TEXT } from './device-text'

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

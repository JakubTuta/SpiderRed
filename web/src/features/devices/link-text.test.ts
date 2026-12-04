import { describe, expect, it } from 'vitest'

import { linkSentence, signalWords } from './link-text'

describe('signalWords', () => {
  it('turns dBm into a word and says nothing when the router does not say', () => {
    expect(signalWords(-40)).toBe('strong signal')
    expect(signalWords(-55)).toBe('strong signal')
    expect(signalWords(-60)).toBe('good signal')
    expect(signalWords(-70)).toBe('weak signal')
    expect(signalWords(-80)).toBe('very weak signal')
    expect(signalWords(null)).toBeNull()
  })
})

describe('linkSentence', () => {
  it('says how a device is connected', () => {
    expect(linkSentence({ kind: 'wired', port: 2 })).toBe('By cable, router port 2')
    expect(linkSentence({ kind: 'wired', port: null })).toBe('By cable')
    expect(linkSentence({ kind: 'wifi', band: 'ghz5', signalDbm: -76 })).toBe(
      'Wi-Fi 5 GHz, very weak signal',
    )
    expect(linkSentence({ kind: 'wifi', band: 'ghz24', signalDbm: null })).toBe('Wi-Fi 2.4 GHz')
  })
})

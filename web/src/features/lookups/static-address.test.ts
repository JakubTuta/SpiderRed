import { describe, expect, it } from 'vitest'

import { staticValues } from './static-address'

describe('staticValues', () => {
  it('suggests a high address next to the router on a /24 network', () => {
    expect(staticValues('192.168.18.1', '192.168.18.0/24')).toEqual({
      router: '192.168.18.1',
      prefix: 24,
      suggested: '192.168.18.250',
    })
  })

  it('gives the prefix but no suggestion on a network of another size', () => {
    expect(staticValues('10.0.0.1', '10.0.0.0/16')).toEqual({
      router: '10.0.0.1',
      prefix: 16,
      suggested: null,
    })
  })

  it('knows nothing when the network is not known', () => {
    expect(staticValues(null, null)).toEqual({ router: null, prefix: null, suggested: null })
  })

  it('suggests nothing when the router address is not a plain IPv4 address', () => {
    expect(staticValues('fe80::1', '192.168.1.0/24').suggested).toBeNull()
  })
})

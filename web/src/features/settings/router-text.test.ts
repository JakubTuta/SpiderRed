import { describe, expect, it } from 'vitest'

import { initialRouter } from '@/test/handlers'

import { routerIsRelevant } from './router-text'

describe('routerIsRelevant', () => {
  it('shows the card when SpiderRed knows how to read this router', () => {
    expect(routerIsRelevant(initialRouter())).toBe(true)
  })

  it('shows the card while a router is connected, whatever it is doing', () => {
    const connected = { ...initialRouter(), suggested: null, connector: 'halny' as const }
    expect(routerIsRelevant(connected)).toBe(true)
    expect(routerIsRelevant({ ...connected, state: 'wrongPassword' })).toBe(true)
  })

  it('shows the card when something is wrong, even if the router is not known', () => {
    expect(routerIsRelevant({ ...initialRouter(), suggested: null, state: 'needsService' })).toBe(
      true,
    )
  })

  it('hides the card for a router that SpiderRed cannot read and nothing is connected', () => {
    expect(routerIsRelevant({ ...initialRouter(), maker: 'Acme', suggested: null })).toBe(false)
  })
})

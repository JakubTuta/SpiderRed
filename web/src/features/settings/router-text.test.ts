import { describe, expect, it } from 'vitest'

import { initialRouter } from '@/test/handlers'

import { routerSentence } from './router-text'

describe('routerSentence', () => {
  it('says nothing is connected before a router is set up', () => {
    expect(routerSentence(initialRouter())).toBe('Not connected.')
  })

  it('counts the devices the router listed and says when', () => {
    const now = new Date('2026-12-05T10:00:00Z')
    const status = {
      ...initialRouter(),
      state: 'working' as const,
      deviceCount: 16,
      lastReadAt: '2026-12-05T09:59:00Z',
    }
    expect(routerSentence(status, now)).toBe('Working. The router listed 16 devices 1 minute ago.')
  })

  it('explains why SpiderRed stopped asking after a wrong password', () => {
    const status = { ...initialRouter(), state: 'wrongPassword' as const }
    expect(routerSentence(status)).toMatch(/does not lock you out/)
  })
})

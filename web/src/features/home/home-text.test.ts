import { describe, expect, it } from 'vitest'

import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import { connectedNetwork, disconnectedNetwork, initialBlocking } from '@/test/handlers'

import { blockingWord, homeHeadline } from './home-text'

const GOOD = { word: 'Good', tone: 'good' } as const
const POOR = { word: 'Poor', tone: 'warn' } as const

function input(overrides: Partial<Parameters<typeof homeHeadline>[0]> = {}) {
  return {
    network: connectedNetwork,
    blocking: initialBlocking(),
    quality: undefined,
    level: GOOD,
    helperStopped: false,
    newCount: 0,
    ...overrides,
  }
}

describe('homeHeadline', () => {
  it('is calm when all is well, and says how many devices are online', () => {
    const headline = homeHeadline(input())
    expect(headline.title).toBe('All calm at home.')
    expect(headline.sub).toBe('2 devices are online and your connection is good.')
  })

  it('mentions a device that joined for the first time', () => {
    expect(homeHeadline(input({ newCount: 1 })).sub).toContain('One device joined your network')
    expect(homeHeadline(input({ newCount: 3 })).sub).toContain('3 devices joined your network')
  })

  it('says blocking is paused, and that the rules are kept', () => {
    const blocking: BlockingStatus = { ...initialBlocking(), state: 'paused' }
    const headline = homeHeadline(input({ blocking }))
    expect(headline.title).toBe('Blocking is paused.')
    expect(headline.sub).toContain('rules are kept')
  })

  it('says blocking is not working, without fear words', () => {
    const blocking: BlockingStatus = { ...initialBlocking(), state: 'notWorking' }
    const headline = homeHeadline(input({ blocking }))
    expect(headline.title).toBe('Blocking is not working.')
    expect(headline.sub).not.toMatch(/danger|threat|attack/i)
  })

  it('says the connection is shaky when it is poor, with the words of the backend', () => {
    const quality = {
      enabled: true,
      home: null,
      internet: null,
      summary: 'Some pings are lost.',
      everySeconds: 5,
    }
    const headline = homeHeadline(input({ level: POOR, quality }))
    expect(headline.title).toBe('Your connection is a bit shaky.')
    expect(headline.sub).toBe('Some pings are lost.')
  })

  it('says there is no network before anything else', () => {
    const network: NetworkSummary = disconnectedNetwork
    const headline = homeHeadline(input({ network, helperStopped: true }))
    expect(headline.title).toBe('This PC is not connected.')
  })

  it('says the helper stopped, because what is shown may be old', () => {
    const headline = homeHeadline(input({ helperStopped: true }))
    expect(headline.title).toBe('The background helper is not running.')
  })

  it('does not claim anything while nothing has loaded', () => {
    const headline = homeHeadline(
      input({
        network: undefined,
        blocking: undefined,
        level: { word: 'Not enough data', tone: 'neutral' },
      }),
    )
    expect(headline.title).toBe('All calm at home.')
    expect(headline.sub).toBe('')
  })
})

describe('blockingWord', () => {
  it('has a word for each state', () => {
    expect(blockingWord({ ...initialBlocking(), state: 'on' })).toBe('On')
    expect(blockingWord({ ...initialBlocking(), state: 'paused' })).toBe('Paused')
    expect(blockingWord({ ...initialBlocking(), state: 'needsService' })).toBe('Needs the helper')
    expect(blockingWord(undefined)).toBe('–')
  })
})

import { describe, expect, it } from 'vitest'

import type { BlockList } from '@/api/generated/BlockList'
import type { NameCheck } from '@/api/generated/NameCheck'
import { initialBlockLists, initialLookupSensor, runningLookupSensor } from '@/test/handlers'

import { adBlockerView, checkSentence, lastDays, shareText } from './ad-blocker-text'

function aList(change: Partial<BlockList> = {}): BlockList {
  const [first] = initialBlockLists()
  if (!first) throw new Error('the fake catalog is empty')
  return { ...first, ...change }
}

describe('adBlockerView', () => {
  it('is off while the list is off', () => {
    const view = adBlockerView(initialLookupSensor(), false, aList())
    expect(view.on).toBe(false)
    expect(view.sentence).toBe('Off. Ads and trackers are not blocked.')
  })

  it('says a list that only watches blocks nothing', () => {
    const view = adBlockerView(
      runningLookupSensor(),
      true,
      aList({ enabled: true, watchOnly: true }),
    )
    expect(view.on).toBe(false)
    expect(view.sentence).toMatch(/only watching/)
  })

  it('says nothing is blocked when the list is on but the home name server is off', () => {
    const view = adBlockerView(initialLookupSensor(), false, aList({ enabled: true }))
    expect(view.on).toBe(false)
    expect(view.sentence).toMatch(/home name server is off/)
  })

  it('waits for the download, then says how many names it blocks', () => {
    const waiting = adBlockerView(runningLookupSensor(), true, aList({ enabled: true }))
    expect(waiting.on).toBe(true)
    expect(waiting.sentence).toMatch(/Waiting for the list/)

    const ready = adBlockerView(
      runningLookupSensor(),
      true,
      aList({ enabled: true, state: 'ready', nameCount: 150_000 }),
    )
    expect(ready.sentence).toBe(
      'On. Blocking 150000 names of ads and trackers for devices that ask this PC.',
    )
  })

  it('is honest when the home name server does not work', () => {
    const stopped = { ...runningLookupSensor(), state: 'stopped', problem: 'portInUse' } as const
    const view = adBlockerView(stopped, true, aList({ enabled: true, state: 'ready' }))
    expect(view.on).toBe(true)
    expect(view.sentence).toMatch(/not working\. Another program/)
    expect(view.sentence).toMatch(/Nothing is blocked until it works/)

    const helper = { ...runningLookupSensor(), state: 'needsService' } as const
    expect(adBlockerView(helper, true, aList({ enabled: true })).sentence).toMatch(
      /background helper/,
    )
    expect(adBlockerView(undefined, true, aList({ enabled: true })).sentence).toMatch(/starting/)
  })

  it('says so when the catalog has no such list', () => {
    expect(adBlockerView(undefined, true, undefined).sentence).toMatch(/not available/)
  })
})

describe('shareText', () => {
  it('rounds the share, and names a tiny one', () => {
    expect(shareText(8, 100)).toBe('8 %')
    expect(shareText(1, 3)).toBe('33 %')
    expect(shareText(1, 1000)).toBe('less than 1 %')
    expect(shareText(0, 50)).toBe('0 %')
    expect(shareText(0, 0)).toBe('0 %')
  })
})

describe('checkSentence', () => {
  const check = (outcome: NameCheck['outcome']): NameCheck => ({
    name: 'ads.example.com',
    outcome,
    ruleId: null,
    listId: null,
  })

  it('says who decides for each outcome', () => {
    expect(checkSentence(check('blocked'), 'the list Ads')).toBe(
      'ads.example.com is blocked by the list Ads.',
    )
    expect(checkSentence(check('watched'), 'your rule for ads.example.com')).toMatch(
      /would be blocked by your rule for ads\.example\.com, but that only watches/,
    )
    expect(checkSentence(check('allowed'), 'your rule for ads.example.com')).toBe(
      'ads.example.com is always allowed by your rule for ads.example.com, so nothing blocks it.',
    )
    expect(checkSentence(check('spared'), 'the list Ads')).toMatch(
      /^the list Ads names ads\.example\.com, but SpiderRed never blocks it/,
    )
    expect(checkSentence(check('open'), null)).toBe('Nothing blocks ads.example.com.')
  })

  it('does not make up a source it does not know', () => {
    expect(checkSentence(check('blocked'), null)).toBe('ads.example.com is blocked.')
    expect(checkSentence(check('spared'), null)).toMatch(/^A rule or a list names/)
  })
})

describe('lastDays', () => {
  it('adds hourly buckets up by day and keeps the last days', () => {
    const buckets = [
      { start: '2026-12-08T10:00:00Z', blocked: 5 },
      { start: '2026-12-09T08:00:00Z', blocked: 2 },
      { start: '2026-12-09T09:00:00Z', blocked: 3 },
      { start: '2026-12-10T08:00:00Z', blocked: 7 },
    ]

    expect(lastDays(buckets, 2, 'UTC').map((day) => day.blocked)).toEqual([5, 7])
    expect(lastDays(buckets, 7, 'UTC').map((day) => day.blocked)).toEqual([5, 5, 7])
  })

  it('leaves out a bucket with a start that is not a time', () => {
    expect(lastDays([{ start: 'soon', blocked: 1 }], 7)).toEqual([])
  })
})

import { describe, expect, it } from 'vitest'

import type { FeedEntry } from '@/api/generated/FeedEntry'

import { detailsOf, filterFeed, isFeedFilter, linesSince } from './feed-text'

function line(id: number, patch: Partial<FeedEntry> = {}): FeedEntry {
  return {
    id,
    at: '2026-12-10T10:00:00Z',
    kind: 'connection',
    who: 'chrome',
    text: 'chrome connected to example.com for secure web pages.',
    program: 'chrome',
    website: 'example.com',
    address: '93.184.216.34',
    port: 443,
    service: 'secure web pages',
    bytes: null,
    ...patch,
  }
}

describe('filterFeed', () => {
  const items = [
    line(1),
    line(2, {
      kind: 'lookup',
      text: 'Anna’s phone looked up tiktok.com.',
      website: 'tiktok.com',
      address: '192.168.1.20',
    }),
    line(3, {
      kind: 'blocked',
      text: 'ads.example.net was blocked for Anna’s phone.',
      address: '192.168.1.20',
    }),
  ]

  it('puts the newest line first', () => {
    expect(filterFeed(items, { show: 'all', search: '' }).map((entry) => entry.id)).toEqual([
      3, 2, 1,
    ])
  })

  it('keeps one kind of line', () => {
    expect(filterFeed(items, { show: 'lookup', search: '' }).map((entry) => entry.id)).toEqual([2])
  })

  it('finds a word in the sentence, the website or the address, in any case', () => {
    expect(filterFeed(items, { show: 'all', search: ' TIKTOK ' }).map((entry) => entry.id)).toEqual(
      [2],
    )
    expect(filterFeed(items, { show: 'all', search: '93.184' }).map((entry) => entry.id)).toEqual([
      1,
    ])
    expect(filterFeed(items, { show: 'all', search: '192.168' }).map((entry) => entry.id)).toEqual([
      3, 2,
    ])
  })

  it('does not change the list it was given', () => {
    filterFeed(items, { show: 'all', search: '' })
    expect(items.map((entry) => entry.id)).toEqual([1, 2, 3])
  })

  it('shows nothing when no line matches', () => {
    expect(filterFeed(items, { show: 'data', search: '' })).toEqual([])
  })
})

describe('isFeedFilter', () => {
  it('knows the choices and nothing else', () => {
    expect(isFeedFilter('all')).toBe(true)
    expect(isFeedFilter('blocked')).toBe(true)
    expect(isFeedFilter('')).toBe(false)
    expect(isFeedFilter('everything')).toBe(false)
  })
})

describe('linesSince', () => {
  it('counts the lines after the one that was newest', () => {
    expect(linesSince(10, 14)).toBe(4)
    expect(linesSince(10, 10)).toBe(0)
  })

  it('says none when the backend started counting again', () => {
    expect(linesSince(500, 3)).toBe(0)
  })
})

describe('detailsOf', () => {
  it('tells the other side, the port and what it is used for', () => {
    expect(detailsOf(line(1))).toEqual([
      { label: 'Other side', value: '93.184.216.34' },
      { label: 'Port', value: '443' },
      { label: 'Used for', value: 'secure web pages' },
    ])
  })

  it('says a device asked, for a lookup', () => {
    const details = detailsOf(
      line(1, { kind: 'lookup', address: '192.168.1.20', port: null, service: null }),
    )

    expect(details).toEqual([{ label: 'Asked from', value: '192.168.1.20' }])
  })

  it('says how much data moved in words', () => {
    const details = detailsOf(
      line(1, { kind: 'data', bytes: 3_020_000, port: null, service: null }),
    )

    expect(details.at(-1)).toEqual({ label: 'Amount', value: '3.0 MB' })
  })

  it('has nothing to say about a device that joined', () => {
    const joined = line(1, {
      kind: 'device',
      program: null,
      website: null,
      address: null,
      port: null,
      service: null,
    })

    expect(detailsOf(joined)).toEqual([])
  })
})

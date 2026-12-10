import { describe, expect, it } from 'vitest'

import type { BlockList } from '@/api/generated/BlockList'

import { licenseText, listBadge, listCopyText, listHitsText, websitesCount } from './list-text'

const NOW = new Date('2026-03-10T12:00:00Z')

function list(changes: Partial<BlockList> = {}): BlockList {
  return {
    id: 'example',
    title: 'Example list',
    description: 'Blocks examples.',
    homepage: 'https://example.com',
    license: 'MIT',
    licenseNote: '',
    enabled: true,
    watchOnly: false,
    state: 'ready',
    updatedAt: '2026-03-10T11:00:00Z',
    nameCount: 80_000,
    exceptionCount: 0,
    blockedLookups: 0,
    wouldBlockLookups: 0,
    ...changes,
  }
}

describe('websitesCount', () => {
  it('writes thousands with a comma and a plural', () => {
    expect(websitesCount(80_000)).toBe('80,000 websites')
    expect(websitesCount(0)).toBe('0 websites')
  })

  it('says one website for one', () => {
    expect(websitesCount(1)).toBe('1 website')
  })
})

describe('listBadge', () => {
  it('says off for a list that is off, whatever else is true', () => {
    expect(listBadge(list({ enabled: false, watchOnly: true, state: 'waitingForDownload' }))).toBe(
      'Off',
    )
  })

  it('says it waits when there is no copy yet', () => {
    expect(listBadge(list({ state: 'waitingForDownload' }))).toBe('Waiting for a copy')
  })

  it('tells watching from blocking', () => {
    expect(listBadge(list({ watchOnly: true }))).toBe('Only watching')
    expect(listBadge(list())).toBe('Blocking now')
  })

  it('keeps saying blocking for an old copy, because it is still used', () => {
    expect(listBadge(list({ state: 'old' }))).toBe('Blocking now')
  })
})

describe('listCopyText', () => {
  it('says what is going to happen for a list without a copy', () => {
    expect(listCopyText(list({ updatedAt: null }))).toMatch(/No copy yet/)
    expect(listCopyText(list({ updatedAt: null, enabled: false }))).toMatch(/Not downloaded/)
  })

  it('says how many websites and how old the copy is', () => {
    expect(listCopyText(list(), NOW)).toBe('80,000 websites. Updated 1 hour ago.')
  })

  it('says an old copy is old and still used', () => {
    const text = listCopyText(list({ state: 'old', updatedAt: '2026-03-01T12:00:00Z' }), NOW)
    expect(text).toMatch(/This copy is from 9 days ago\. It is still used/)
  })
})

describe('listHitsText', () => {
  it('has nothing to say for a list that is off', () => {
    expect(listHitsText(list({ enabled: false, blockedLookups: 5 }))).toBe('')
  })

  it('counts what a list that blocks did', () => {
    expect(listHitsText(list())).toBe('It has not blocked anything yet.')
    expect(listHitsText(list({ blockedLookups: 1 }))).toBe('A website was blocked 1 time so far.')
    expect(listHitsText(list({ blockedLookups: 12_345 }))).toBe(
      'A website was blocked 12,345 times so far.',
    )
  })

  it('counts what a list that only watches would have done', () => {
    const watching = list({ watchOnly: true })
    expect(listHitsText(watching)).toBe('Nothing it would block has been asked for yet.')
    expect(listHitsText({ ...watching, wouldBlockLookups: 1 })).toBe(
      'It would have blocked a website 1 time so far.',
    )
    expect(listHitsText({ ...watching, wouldBlockLookups: 3 })).toBe(
      'It would have blocked a website 3 times so far.',
    )
  })

  it('never reports blocked lookups for a list that only watches', () => {
    expect(listHitsText(list({ watchOnly: true, blockedLookups: 99 }))).not.toMatch(/99/)
  })
})

describe('licenseText', () => {
  it('names the license', () => {
    expect(licenseText(list())).toBe('License: MIT.')
  })

  it('adds the note when there is one', () => {
    expect(licenseText(list({ license: 'GPL-3.0', licenseNote: 'Only the list is used.' }))).toBe(
      'License: GPL-3.0. Only the list is used.',
    )
  })
})

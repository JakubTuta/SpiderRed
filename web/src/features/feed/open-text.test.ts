import { describe, expect, it } from 'vitest'

import type { OpenConnection } from '@/api/generated/OpenConnection'

import {
  dataWords,
  filterOpen,
  openedText,
  openForText,
  placeDetail,
  placeName,
  programsWithoutNames,
} from './open-text'

function row(patch: Partial<OpenConnection> = {}): OpenConnection {
  return {
    program: 'chrome',
    remoteKind: 'website',
    remoteName: 'example.com',
    address: '93.184.216.34',
    port: 443,
    service: 'secure web pages',
    connections: 1,
    openedAt: '2026-12-14T10:00:00Z',
    openedBeforeStart: false,
    receivedBytes: 3_200_000,
    sentBytes: 120_000,
    ...patch,
  }
}

const later = (seconds: number) => new Date(Date.parse('2026-12-14T10:00:00Z') + seconds * 1000)

describe('placeName and placeDetail', () => {
  it('names a website and gives its address, port and what the port is for', () => {
    expect(placeName(row())).toBe('example.com')
    expect(placeDetail(row())).toBe('93.184.216.34 : 443 · secure web pages')
  })

  it('shows the address, and says the name is unknown, when there is no name', () => {
    const unnamed = row({ remoteKind: 'internet', remoteName: 'Internet' })

    expect(placeName(unnamed)).toBe('93.184.216.34')
    expect(placeDetail(unnamed)).toBe('Port 443 · secure web pages · name unknown')
  })

  it('leaves out the words for a port that has none', () => {
    expect(placeDetail(row({ service: null }))).toBe('93.184.216.34 : 443')
  })

  it('names a device of the home by its name', () => {
    expect(placeName(row({ remoteKind: 'device', remoteName: 'Anna’s phone' }))).toBe(
      'Anna’s phone',
    )
  })
})

describe('openedText and openForText', () => {
  it('says when a connection opened and for how long', () => {
    expect(openedText(row({ openedAt: '2026-12-14T10:05:30Z' }))).toMatch(/^\d\d:\d\d:\d\d$/)
    expect(openForText(row(), later(5))).toBe('under a minute')
    expect(openForText(row(), later(25 * 60))).toBe('25 minutes')
    expect(openForText(row(), later(3 * 3600 + 120))).toBe('3 hours 2 minutes')
  })

  it('says "Before" and "At least" for a connection that was open at the first look', () => {
    const earlier = row({ openedBeforeStart: true })

    expect(openedText(earlier)).toMatch(/^Before \d\d:\d\d:\d\d$/)
    expect(openForText(earlier, later(25 * 60))).toBe('At least 25 minutes')
  })

  it('says it does not know how long a connection from before the first look has been open, at first', () => {
    expect(openForText(row({ openedBeforeStart: true }), later(20))).toBe('Unknown')
  })

  it('never says a negative time when the clock is a little behind', () => {
    expect(openForText(row(), later(-30))).toBe('under a minute')
  })
})

describe('dataWords', () => {
  it('says how much came in and went out', () => {
    expect(dataWords(row())).toBe('3.2 MB down, 120 KB up')
  })

  it('is nothing when data per program is not measured', () => {
    expect(dataWords(row({ receivedBytes: null, sentBytes: null }))).toBeNull()
  })
})

describe('filterOpen', () => {
  const rows = [
    row(),
    row({ program: 'vivaldi', remoteKind: 'internet', remoteName: 'Internet', address: '1.2.3.4' }),
    row({ program: 'onedrive', remoteName: 'files.example.net', service: null }),
  ]

  it('keeps every row for an empty search', () => {
    expect(filterOpen(rows, '  ')).toHaveLength(3)
  })

  it('matches the program, the name, the address and the words of the port, in any case', () => {
    expect(filterOpen(rows, 'VIVALDI').map((r) => r.program)).toEqual(['vivaldi'])
    expect(filterOpen(rows, 'files.example').map((r) => r.program)).toEqual(['onedrive'])
    expect(filterOpen(rows, '1.2.3').map((r) => r.program)).toEqual(['vivaldi'])
    expect(filterOpen(rows, 'secure web').map((r) => r.program)).toEqual(['chrome', 'vivaldi'])
  })
})

describe('programsWithoutNames', () => {
  const unnamed = (n: number, patch: Partial<OpenConnection> = {}) =>
    row({
      remoteKind: 'internet',
      remoteName: 'Internet',
      address: `1.2.3.${String(n)}`,
      ...patch,
    })

  it('names a program whose new connections have no website name', () => {
    const rows = [
      unnamed(1, { program: 'vivaldi' }),
      unnamed(2, { program: 'vivaldi' }),
      unnamed(3, { program: 'vivaldi' }),
    ]

    expect(programsWithoutNames(rows)).toEqual(['vivaldi'])
  })

  it('leaves out a program that has a name for any new connection', () => {
    const rows = [
      unnamed(1),
      unnamed(2),
      unnamed(3),
      row({ address: '9.9.9.9' }), // a website for the same program
    ]

    expect(programsWithoutNames(rows)).toEqual([])
  })

  it('does not count connections that were open before SpiderRed looked', () => {
    // Their lookups happened before it watched, or more than an hour ago.
    const rows = [1, 2, 3, 4].map((n) => unnamed(n, { openedBeforeStart: true }))

    expect(programsWithoutNames(rows)).toEqual([])
  })

  it('waits for three unnamed rows before it says so', () => {
    expect(programsWithoutNames([unnamed(1), unnamed(2)])).toEqual([])
  })

  it('does not count devices of the home', () => {
    const rows = [1, 2, 3].map((n) =>
      row({
        remoteKind: 'device',
        remoteName: `Device ${String(n)}`,
        address: `192.168.1.${String(n)}`,
      }),
    )

    expect(programsWithoutNames(rows)).toEqual([])
  })

  it('lists the programs in alphabetical order', () => {
    const rows = [
      ...[1, 2, 3].map((n) => unnamed(n, { program: 'vivaldi' })),
      ...[4, 5, 6].map((n) => unnamed(n, { program: 'brave' })),
    ]

    expect(programsWithoutNames(rows)).toEqual(['brave', 'vivaldi'])
  })
})

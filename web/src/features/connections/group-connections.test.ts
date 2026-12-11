import { describe, expect, it } from 'vitest'

import type { About } from '@/api/generated/About'
import type { Connection } from '@/api/generated/Connection'

import type { ProgramTraffic } from '@/api/generated/ProgramTraffic'

import {
  groupByProgram,
  matchesSearch,
  type ProgramActivity,
  sortBusiestFirst,
} from './group-connections'

/** Where every connection of these tests goes: the first one of a group is shown as an example. */
const EXAMPLE = { address: '8.8.8.8', port: 443, service: null }

function connection(
  program: string,
  remoteKind: Connection['remoteKind'],
  remoteName: string,
): Connection {
  return {
    program,
    processId: 1,
    localAddress: '192.168.1.2',
    localPort: 50000,
    remoteAddress: '8.8.8.8',
    remotePort: 443,
    remoteKind,
    remoteName,
    service: null,
  }
}

describe('groupByProgram', () => {
  it('counts connections per program and per other side', () => {
    const groups = groupByProgram([
      connection('chrome', 'internet', 'Internet'),
      connection('chrome', 'internet', 'Internet'),
      connection('chrome', 'device', 'Living room TV'),
      connection('zoom', 'internet', 'Internet'),
    ])

    expect(groups.map((g) => [g.program, g.connectionCount])).toEqual([
      ['chrome', 3],
      ['zoom', 1],
    ])
    expect(groups[0]?.peers).toEqual([
      { kind: 'internet', name: 'Internet', count: 2, example: EXAMPLE },
      { kind: 'device', name: 'Living room TV', count: 1, example: EXAMPLE },
    ])
  })

  it('puts the websites of one service together and carries what is known', () => {
    const youtube: About = {
      title: 'YouTube',
      category: 'streaming',
      explanation: 'A site for watching and sharing videos.',
      madeBy: 'Google',
      source: 'directory',
    }
    const chrome: About = { ...youtube, title: 'Google Chrome', category: 'browser' }
    const groups = groupByProgram(
      [
        connection('chrome', 'website', 'www.youtube.com'),
        connection('chrome', 'website', 'rr3---sn-abc.googlevideo.com'),
        connection('chrome', 'website', 'example.org'),
      ],
      {
        programs: { chrome },
        websites: { 'www.youtube.com': youtube, 'rr3---sn-abc.googlevideo.com': youtube },
      },
    )

    expect(groups[0]?.about).toEqual(chrome)
    expect(groups[0]?.peers).toEqual([
      { kind: 'website', name: 'example.org', count: 1, example: EXAMPLE },
      { kind: 'website', name: 'YouTube', count: 2, about: youtube, example: EXAMPLE },
    ])
  })

  it('keeps where the first connection of a group goes, and what its port is for', () => {
    const groups = groupByProgram([
      {
        ...connection('chrome', 'internet', 'Internet'),
        remoteAddress: '1.2.3.4',
        service: 'secure web pages',
      },
      { ...connection('chrome', 'internet', 'Internet'), remoteAddress: '5.6.7.8', remotePort: 80 },
    ])

    expect(groups[0]?.peers[0]?.example).toEqual({
      address: '1.2.3.4',
      port: 443,
      service: 'secure web pages',
    })
  })

  it('returns nothing for no connections', () => {
    expect(groupByProgram([])).toEqual([])
  })
})

/** The first group, for tests that know there is one. */
function first(groups: ProgramActivity[]): ProgramActivity {
  const [group] = groups
  if (group === undefined) throw new Error('expected a group')
  return group
}

function speed(program: string, down: number, up: number): ProgramTraffic {
  return { program, downloadBytesPerSec: down, uploadBytesPerSec: up }
}

describe('sortBusiestFirst', () => {
  it('puts the program that moves the most data first, counting both directions', () => {
    const groups = groupByProgram([
      connection('alpha', 'internet', 'Internet'),
      connection('bravo', 'internet', 'Internet'),
      connection('charlie', 'internet', 'Internet'),
    ])
    const speeds = new Map([
      ['alpha', speed('alpha', 100, 0)],
      ['bravo', speed('bravo', 50, 400)],
    ])

    expect(sortBusiestFirst(groups, speeds).map((g) => g.program)).toEqual([
      'bravo',
      'alpha',
      'charlie',
    ])
  })

  it('keeps programs that move nothing in order by their shown name', () => {
    const groups = groupByProgram([
      connection('zed.exe', 'internet', 'Internet'),
      connection('msedge', 'internet', 'Internet'),
      connection('abc.exe', 'internet', 'Internet'),
    ])
    const known: About = {
      title: 'Edge',
      category: null,
      explanation: null,
      madeBy: 'Microsoft',
      source: 'directory',
    }
    groups[1] = { ...first(groups.slice(1)), about: known }

    expect(sortBusiestFirst(groups, new Map()).map((g) => g.program)).toEqual([
      'abc.exe',
      'msedge',
      'zed.exe',
    ])
  })

  it('does not change the list it was given', () => {
    const groups = groupByProgram([
      connection('a', 'internet', 'Internet'),
      connection('b', 'internet', 'Internet'),
    ])
    sortBusiestFirst(groups, new Map([['b', speed('b', 1, 1)]]))
    expect(groups.map((g) => g.program)).toEqual(['a', 'b'])
  })
})

describe('matchesSearch', () => {
  const chrome = first(
    groupByProgram([
      connection('chrome', 'website', 'rr1.googlevideo.com'),
      connection('chrome', 'device', 'Living room TV'),
    ]),
  )

  it('matches every program while the box is empty or only spaces', () => {
    expect(matchesSearch(chrome, '')).toBe(true)
    expect(matchesSearch(chrome, '   ')).toBe(true)
  })

  it('matches the program name and who it talks to, ignoring case', () => {
    expect(matchesSearch(chrome, 'CHR')).toBe(true)
    expect(matchesSearch(chrome, 'living')).toBe(true)
    expect(matchesSearch(chrome, 'googlevideo')).toBe(true)
  })

  it('does not match something that is not there', () => {
    expect(matchesSearch(chrome, 'firefox')).toBe(false)
  })
})

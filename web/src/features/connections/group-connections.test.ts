import { describe, expect, it } from 'vitest'

import type { About } from '@/api/generated/About'
import type { Connection } from '@/api/generated/Connection'

import type { ProgramTraffic } from '@/api/generated/ProgramTraffic'

import {
  groupByProgram,
  matchesSearch,
  type ProgramActivity,
  DEFAULT_PROGRAM_SORT,
  firstDirection,
  sortPrograms,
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

describe('sortPrograms', () => {
  const groups = () =>
    groupByProgram([
      connection('alpha', 'internet', 'Internet'),
      connection('bravo', 'internet', 'Internet'),
      connection('bravo', 'internet', 'Internet'),
      connection('charlie', 'internet', 'Internet'),
    ])
  const speeds = new Map([
    ['alpha', speed('alpha', 100, 900)],
    ['bravo', speed('bravo', 50, 400)],
  ])
  const order = (sorted: ReturnType<typeof groups>) => sorted.map((g) => g.program)

  it('puts the biggest download first until the person picks a column', () => {
    expect(order(sortPrograms(groups(), speeds, DEFAULT_PROGRAM_SORT))).toEqual([
      'alpha',
      'bravo',
      'charlie',
    ])
  })

  it('sorts by upload, either way', () => {
    expect(order(sortPrograms(groups(), speeds, { key: 'upload', direction: 'desc' }))).toEqual([
      'alpha',
      'bravo',
      'charlie',
    ])
    expect(order(sortPrograms(groups(), speeds, { key: 'upload', direction: 'asc' }))).toEqual([
      'charlie',
      'bravo',
      'alpha',
    ])
  })

  it('sorts by the number of lines', () => {
    expect(order(sortPrograms(groups(), speeds, { key: 'lines', direction: 'desc' }))[0]).toBe(
      'bravo',
    )
  })

  it('sorts by the shown name, A to Z and Z to A', () => {
    const known: About = {
      title: 'Edge',
      category: null,
      explanation: null,
      madeBy: 'Microsoft',
      source: 'directory',
    }
    const list = groupByProgram([
      connection('zed.exe', 'internet', 'Internet'),
      connection('msedge', 'internet', 'Internet'),
      connection('abc.exe', 'internet', 'Internet'),
    ])
    list[1] = { ...first(list.slice(1)), about: known }

    expect(order(sortPrograms(list, new Map(), { key: 'program', direction: 'asc' }))).toEqual([
      'abc.exe',
      'msedge',
      'zed.exe',
    ])
    expect(order(sortPrograms(list, new Map(), { key: 'program', direction: 'desc' }))).toEqual([
      'zed.exe',
      'msedge',
      'abc.exe',
    ])
  })

  it('keeps programs that tie in order by their name, whichever way it runs', () => {
    const list = groups()
    const up = { key: 'download', direction: 'asc' } as const
    expect(order(sortPrograms(list, new Map(), up))).toEqual(['alpha', 'bravo', 'charlie'])
    expect(order(sortPrograms(list, new Map(), { ...up, direction: 'desc' }))).toEqual([
      'alpha',
      'bravo',
      'charlie',
    ])
  })

  it('does not change the list it was given', () => {
    const list = groups()
    sortPrograms(list, speeds, DEFAULT_PROGRAM_SORT)
    expect(order(list)).toEqual(['alpha', 'bravo', 'charlie'])
  })

  it('starts names at A and numbers at the biggest', () => {
    expect(firstDirection('program')).toBe('asc')
    expect(firstDirection('upload')).toBe('desc')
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

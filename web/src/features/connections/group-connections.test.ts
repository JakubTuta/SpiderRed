import { describe, expect, it } from 'vitest'

import type { About } from '@/api/generated/About'
import type { Connection } from '@/api/generated/Connection'

import { groupByProgram } from './group-connections'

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
      { kind: 'internet', name: 'Internet', count: 2 },
      { kind: 'device', name: 'Living room TV', count: 1 },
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
      { kind: 'website', name: 'example.org', count: 1 },
      { kind: 'website', name: 'YouTube', count: 2, about: youtube },
    ])
  })

  it('returns nothing for no connections', () => {
    expect(groupByProgram([])).toEqual([])
  })
})

import { describe, expect, it } from 'vitest'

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

  it('returns nothing for no connections', () => {
    expect(groupByProgram([])).toEqual([])
  })
})

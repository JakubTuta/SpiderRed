import type { About } from '@/api/generated/About'
import type { Connection } from '@/api/generated/Connection'
import type { ConnectionAbout } from '@/api/generated/ConnectionAbout'
import type { RemoteKind } from '@/api/generated/RemoteKind'

/** One group of connections of a program to the same kind of other side. */
export interface Peer {
  kind: RemoteKind
  name: string
  count: number
  /** What the website is, when SpiderRed knows. Then `name` is the service, for example YouTube. */
  about?: About
}

/** All connections of one program. */
export interface ProgramActivity {
  program: string
  /** What the program is, when SpiderRed knows or the program file says. */
  about?: About
  connectionCount: number
  peers: Peer[]
}

const NO_WORDS: ConnectionAbout = { programs: {}, websites: {} }

/**
 * Groups connections by program, then by who is on the other side. Websites of one service are
 * one group: dozens of video servers are "YouTube".
 * Programs keep the order of the input; peers are sorted by name.
 */
export function groupByProgram(
  connections: Connection[],
  about: ConnectionAbout = NO_WORDS,
): ProgramActivity[] {
  const programs = new Map<string, Map<string, Peer>>()
  for (const connection of connections) {
    const peers = programs.get(connection.program) ?? new Map<string, Peer>()
    const site =
      connection.remoteKind === 'website' ? about.websites[connection.remoteName] : undefined
    const name = site?.title ?? connection.remoteName
    const key = `${connection.remoteKind}:${name}`
    const peer = peers.get(key) ?? {
      kind: connection.remoteKind,
      name,
      count: 0,
      ...(site ? { about: site } : {}),
    }
    peer.count += 1
    peers.set(key, peer)
    programs.set(connection.program, peers)
  }

  return [...programs].map(([program, peers]) => {
    const words = about.programs[program]
    return {
      program,
      ...(words ? { about: words } : {}),
      connectionCount: [...peers.values()].reduce((total, peer) => total + peer.count, 0),
      peers: [...peers.values()].sort((a, b) => a.name.localeCompare(b.name)),
    }
  })
}

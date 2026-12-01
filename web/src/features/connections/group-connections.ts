import type { Connection } from '@/api/generated/Connection'
import type { RemoteKind } from '@/api/generated/RemoteKind'

/** One group of connections of a program to the same kind of other side. */
export interface Peer {
  kind: RemoteKind
  name: string
  count: number
}

/** All connections of one program. */
export interface ProgramActivity {
  program: string
  connectionCount: number
  peers: Peer[]
}

/**
 * Groups connections by program, then by who is on the other side.
 * Programs keep the order of the input; peers are sorted by name.
 */
export function groupByProgram(connections: Connection[]): ProgramActivity[] {
  const programs = new Map<string, Map<string, Peer>>()
  for (const connection of connections) {
    const peers = programs.get(connection.program) ?? new Map<string, Peer>()
    const key = `${connection.remoteKind}:${connection.remoteName}`
    const peer = peers.get(key) ?? {
      kind: connection.remoteKind,
      name: connection.remoteName,
      count: 0,
    }
    peer.count += 1
    peers.set(key, peer)
    programs.set(connection.program, peers)
  }

  return [...programs].map(([program, peers]) => ({
    program,
    connectionCount: [...peers.values()].reduce((total, peer) => total + peer.count, 0),
    peers: [...peers.values()].sort((a, b) => a.name.localeCompare(b.name)),
  }))
}

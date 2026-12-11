import type { About } from '@/api/generated/About'
import type { Connection } from '@/api/generated/Connection'
import type { ConnectionAbout } from '@/api/generated/ConnectionAbout'
import type { ProgramTraffic } from '@/api/generated/ProgramTraffic'
import type { RemoteKind } from '@/api/generated/RemoteKind'
import { displayTitle } from '@/features/directory/about-text'

/** One group of connections of a program to the same kind of other side. */
interface Peer {
  kind: RemoteKind
  name: string
  count: number
  /** What the website is, when SpiderRed knows. Then `name` is the service, for example YouTube. */
  about?: About
  /** The first connection of the group: where it goes and what the port is for. */
  example: { address: string; port: number; service: string | null }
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
 * Programs keep the order of the input (see `sortBusiestFirst`); peers are sorted by name.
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
      example: {
        address: connection.remoteAddress,
        port: connection.remotePort,
        service: connection.service,
      },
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

/** Programs moving the most data first. Programs that move none keep their order by name. */
export function sortBusiestFirst(
  activities: ProgramActivity[],
  speeds: ReadonlyMap<string, ProgramTraffic>,
): ProgramActivity[] {
  const rate = (activity: ProgramActivity): number => {
    const speed = speeds.get(activity.program)
    return speed ? speed.downloadBytesPerSec + speed.uploadBytesPerSec : 0
  }
  return [...activities].sort(
    (a, b) =>
      rate(b) - rate(a) ||
      displayTitle(a.program, a.about).localeCompare(displayTitle(b.program, b.about)),
  )
}

/** Whether the words typed in the search box appear in the program's names or in who it talks to. */
export function matchesSearch(activity: ProgramActivity, search: string): boolean {
  const words = search.trim().toLowerCase()
  if (words === '') return true
  const names = [
    activity.program,
    displayTitle(activity.program, activity.about),
    ...activity.peers.map((peer) => peer.name),
  ]
  return names.some((name) => name.toLowerCase().includes(words))
}

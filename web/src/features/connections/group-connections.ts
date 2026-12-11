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
 * Programs keep the order of the input (see `sortPrograms`); peers are sorted by name.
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

/** The columns of the program list that it can be sorted by. */
export type ProgramSortKey = 'program' | 'download' | 'upload' | 'lines'

/** Which column the list is sorted by, and which way. */
export interface ProgramSort {
  key: ProgramSortKey
  /** `desc` is biggest first, or Z to A for names. */
  direction: 'asc' | 'desc'
}

/** The first click on a column: names run A to Z, numbers start with the biggest. */
export function firstDirection(key: ProgramSortKey): ProgramSort['direction'] {
  return key === 'program' ? 'asc' : 'desc'
}

/** What the list is sorted by until the person picks a column: the biggest downloads first. */
export const DEFAULT_PROGRAM_SORT: ProgramSort = { key: 'download', direction: 'desc' }

/**
 * Sorts programs by one column. Programs that tie keep their order by shown name, whichever way
 * the list runs, so the rows do not jump around when speeds are equal.
 */
export function sortPrograms(
  activities: ProgramActivity[],
  speeds: ReadonlyMap<string, ProgramTraffic>,
  sort: ProgramSort,
): ProgramActivity[] {
  const title = (activity: ProgramActivity) => displayTitle(activity.program, activity.about)
  const number = (activity: ProgramActivity): number => {
    const speed = speeds.get(activity.program)
    switch (sort.key) {
      case 'download':
        return speed?.downloadBytesPerSec ?? 0
      case 'upload':
        return speed?.uploadBytesPerSec ?? 0
      case 'lines':
        return activity.connectionCount
      case 'program':
        return 0
    }
  }
  const sign = sort.direction === 'asc' ? 1 : -1
  return [...activities].sort((a, b) => {
    const order =
      sort.key === 'program'
        ? sign * title(a).localeCompare(title(b))
        : sign * (number(a) - number(b))
    return order || title(a).localeCompare(title(b))
  })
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

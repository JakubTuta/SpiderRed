import type { DnsSensorProblem } from '@/api/generated/DnsSensorProblem'
import type { DnsSensorStatus } from '@/api/generated/DnsSensorStatus'

/** Why the home name server is not working, in a sentence for people. */
export function problemSentence(problem: DnsSensorProblem | null): string {
  switch (problem) {
    case 'portInUse':
      return 'Another program on this PC already uses the place where name lookups arrive.'
    case 'noNetwork':
      return 'This PC is not connected to a home network.'
    case 'firewall':
      return 'Windows would not let SpiderRed open the way in for other devices.'
    case 'cannotListen':
      return 'SpiderRed could not start listening.'
    case 'noUpstream':
      return 'This PC has no name server of its own to pass questions on to.'
    case 'upstreamFailing':
      return 'This PC cannot reach the name server it passes questions on to.'
    case null:
      return 'SpiderRed will try again.'
  }
}

/** One plain sentence about what the home name server is doing right now. */
export function statusSentence(status: DnsSensorStatus): string {
  switch (status.state) {
    case 'off':
      return 'Off. Devices ask their own name server.'
    case 'needsService':
      return 'Waiting for the background helper. The home name server only works while it runs.'
    case 'starting':
      return 'Starting…'
    case 'stopped':
      return `Not working. ${problemSentence(status.problem)} Devices use their backup name server.`
    case 'running':
      if (status.problem === 'upstreamFailing') {
        return 'On, but this PC cannot reach its own name server. Devices use their backup.'
      }
      if (status.answering === false) {
        return 'On, but it did not answer its own test. SpiderRed tries again soon.'
      }
      return 'Working. Devices at home can ask this PC for names.'
  }
}

/** One thing worth knowing about how the home name server will behave. */
export interface Tip {
  id: string
  text: string
}

/**
 * What the checks say, as sentences. A check that SpiderRed cannot tell says nothing, so nobody
 * is told about a problem that may not exist.
 */
export function tipsFor(status: DnsSensorStatus): Tip[] {
  const { checks } = status
  const tips: Tip[] = []
  if (checks.pcUsesItself === false) {
    tips.push({
      id: 'router',
      text: 'Your router does not tell devices to use this PC yet. The setup steps show how.',
    })
  }
  if (checks.backupNameServer === false) {
    tips.push({
      id: 'backup',
      text: 'There is no backup name server in the list. If this PC sleeps, devices cannot look up names. Add your router as the backup.',
    })
  }
  if (checks.addressFromRouter === true) {
    tips.push({
      id: 'address',
      text: 'Your router gives this PC its address, so the address can change. Ask the router to always give this PC the same one.',
    })
  }
  if (checks.networkIsPublic === true) {
    tips.push({
      id: 'public',
      text: 'Windows treats this network as public. Its firewall may keep other devices out. Marking your home network as private fixes that.',
    })
  }
  if (checks.hasBattery === true) {
    tips.push({
      id: 'battery',
      text: 'This PC runs on a battery. When the battery runs out, devices use their backup.',
    })
  }
  const sleeps = checks.sleepsAfterMinutes
  if (sleeps !== null && sleeps > 0) {
    tips.push({
      id: 'sleep',
      text: `This PC goes to sleep after ${String(sleeps)} minutes without use. While it sleeps, devices use their backup, and their lookups are not counted.`,
    })
  }
  if (checks.ipv6NameServer === true) {
    tips.push({
      id: 'ipv6',
      text: 'Your network also has an IPv6 name server. Devices may ask that one and skip this PC.',
    })
  }
  return tips
}

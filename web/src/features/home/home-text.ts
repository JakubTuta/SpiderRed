import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { NetworkSummary } from '@/api/generated/NetworkSummary'
import type { Quality } from '@/api/generated/Quality'
import type { OverallLevel } from '@/features/quality/overall-level'
import { plural } from '@/lib/format'

/** The big line on Home and the sentence under it. */
export interface Headline {
  title: string
  sub: string
}

interface HeadlineInput {
  network: NetworkSummary | undefined
  blocking: BlockingStatus | undefined
  quality: Quality | undefined
  level: OverallLevel
  /** The background helper stopped. */
  helperStopped: boolean
  /** Devices that joined lately and were not named. */
  newCount: number
}

function onlineText(network: NetworkSummary): string {
  return `${plural(network.onlineDeviceCount, 'device')} ${network.onlineDeviceCount === 1 ? 'is' : 'are'} online`
}

function connectionText(level: OverallLevel): string {
  switch (level.word) {
    case 'Good':
      return 'your connection is good'
    case 'Poor':
      return 'your connection is a bit shaky'
    case 'Bad':
      return 'your connection is struggling'
    default:
      return ''
  }
}

/**
 * What Home says first. The most important thing wins: no network, a helper that stopped,
 * blocking that is paused or not working, a connection that is not good, and then calm.
 * Nothing here is red or scary: it says what is so and what it means.
 */
export function homeHeadline(input: HeadlineInput): Headline {
  const { network, blocking, quality, level, helperStopped, newCount } = input
  if (network && !network.connected) {
    return {
      title: 'This PC is not connected.',
      sub: 'Connect to your router with a cable or Wi-Fi and this page will fill in by itself.',
    }
  }
  if (helperStopped) {
    return {
      title: 'The background helper is not running.',
      sub: 'What you see may be old. Windows usually starts it again within a minute, and this page updates by itself when it is back.',
    }
  }
  const facts = [
    network ? onlineText(network) : null,
    connectionText(level) === '' ? null : connectionText(level),
  ].filter((part): part is string => part !== null)
  const summary = facts.length > 0 ? `${facts.join(' and ')}.` : ''
  const joined =
    newCount > 0
      ? ` ${newCount === 1 ? 'One device joined' : `${String(newCount)} devices joined`} your network for the first time lately.`
      : ''
  const capital = summary.charAt(0).toUpperCase() + summary.slice(1)

  if (blocking?.state === 'paused') {
    return {
      title: 'Blocking is paused.',
      sub: `All rules are kept and come back when you switch blocking on. ${capital}${joined}`.trim(),
    }
  }
  if (blocking?.state === 'notWorking') {
    return {
      title: 'Blocking is not working.',
      sub: `SpiderRed could not keep blocking going. Nothing is blocked now. ${capital}`.trim(),
    }
  }
  if (level.tone === 'warn') {
    return {
      title:
        level.word === 'Bad' ? 'Your connection is struggling.' : 'Your connection is a bit shaky.',
      sub: `${quality?.summary ?? ''}${joined}`.trim(),
    }
  }
  return { title: 'All calm at home.', sub: `${capital}${joined}`.trim() }
}

/** The word for blocking on Home and in the status bar. */
export function blockingWord(blocking: BlockingStatus | undefined): string {
  switch (blocking?.state) {
    case 'on':
      return 'On'
    case 'paused':
      return 'Paused'
    case 'notWorking':
      return 'Not working'
    case 'needsService':
      return 'Needs the helper'
    default:
      return '–'
  }
}

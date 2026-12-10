import type { BlockList } from '@/api/generated/BlockList'
import { timeAgo } from '@/lib/format'

/** A number of websites as people read it: "80,000 websites". */
export function websitesCount(count: number): string {
  return `${count.toLocaleString('en-US')} website${count === 1 ? '' : 's'}`
}

/** What a list is doing now, in a word or two. */
export function listBadge(list: BlockList): string {
  if (!list.enabled) return 'Off'
  if (list.state === 'waitingForDownload') return 'Waiting for a copy'
  return list.watchOnly ? 'Only watching' : 'Blocking now'
}

/** How the copy of a list is doing, in words. */
export function listCopyText(list: BlockList, now: Date = new Date()): string {
  if (list.updatedAt === null) {
    return list.enabled
      ? 'No copy yet. SpiderRed downloads it, and that can take a few minutes.'
      : 'Not downloaded. SpiderRed downloads it when you switch it on.'
  }
  const count = websitesCount(list.nameCount)
  const age = timeAgo(list.updatedAt, now)
  return list.state === 'old'
    ? `${count}. This copy is from ${age}. It is still used. Press Update now to get a new one.`
    : `${count}. Updated ${age}.`
}

/** What a list did so far. Empty when there is nothing to say. */
export function listHitsText(list: BlockList): string {
  if (!list.enabled) return ''
  if (list.watchOnly) {
    return list.wouldBlockLookups === 0
      ? 'Nothing it would block has been asked for yet.'
      : `It would have blocked a website ${list.wouldBlockLookups.toLocaleString('en-US')} time${list.wouldBlockLookups === 1 ? '' : 's'} so far.`
  }
  return list.blockedLookups === 0
    ? 'It has not blocked anything yet.'
    : `A website was blocked ${list.blockedLookups.toLocaleString('en-US')} time${list.blockedLookups === 1 ? '' : 's'} so far.`
}

/** The license of a list, with what to know about it. */
export function licenseText(list: BlockList): string {
  const note = list.licenseNote === '' ? '' : ` ${list.licenseNote}`
  return `License: ${list.license}.${note}`
}

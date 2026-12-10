import type { RouterStatus } from '@/api/generated/RouterStatus'
import { plural, timeAgo } from '@/lib/format'

/**
 * Whether the router card is worth showing at once: SpiderRed knows how to read this router, or
 * a router is connected already (or was and needs a look). Otherwise it sits under "More".
 */
export function routerIsRelevant(status: RouterStatus): boolean {
  return status.suggested !== null || status.connector !== null || status.state !== 'notConnected'
}

/** One plain sentence about how reading the router is going. */
export function routerSentence(status: RouterStatus, now: Date = new Date()): string {
  switch (status.state) {
    case 'notConnected':
      return 'Not connected.'
    case 'working':
      return status.lastReadAt === null
        ? 'Working.'
        : `Working. The router listed ${plural(status.deviceCount, 'device')} ${timeAgo(status.lastReadAt, now)}.`
    case 'unreachable':
      return 'The router does not answer right now. SpiderRed tries again every minute, and rests for ten minutes after three tries in a row that failed.'
    case 'wrongPassword':
      return 'The router did not accept the password. SpiderRed stopped asking, so the router does not lock you out. Connect again with the right one.'
    case 'secretUnreadable':
      return 'SpiderRed cannot open the password it saved, and the router did not say no. Connect again to save it anew.'
    case 'otherRouter':
      return 'The router here is not the one you connected, so SpiderRed sends nothing to it. It starts again when you are back on your own network.'
    case 'notWorking':
      return 'The router answered, but SpiderRed could not read the answer.'
    case 'needsService':
      return "Needs SpiderRed's background helper, and it is not running right now."
  }
}

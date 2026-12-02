/**
 * The one thing SpiderRed keeps in browser storage: that this Windows user has seen the welcome.
 * It is a flag for the screen, not data about the person. Never put server data, the API token
 * or personal data in browser storage (CLAUDE.md, section 8).
 */
export const WELCOME_KEY = 'spiderred.welcome.v1'

/** Whether the welcome was shown before. If storage cannot be read, it counts as shown. */
export function welcomeSeen(): boolean {
  try {
    return window.localStorage.getItem(WELCOME_KEY) !== null
  } catch {
    // Storage is blocked. Asking again at every start would only be annoying.
    return true
  }
}

/** Remembers that the welcome was shown. Does nothing if storage cannot be written. */
export function rememberWelcomeSeen(): void {
  try {
    window.localStorage.setItem(WELCOME_KEY, '1')
  } catch {
    // Storage is blocked: the welcome may come back, and that is all.
  }
}

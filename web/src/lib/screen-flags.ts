/**
 * Flags about the screen, kept in browser storage: that this Windows user has seen the welcome,
 * which theme they chose, whether the side menu is narrow, and whether speeds are shown in bits or bytes. They are not data about the person.
 * Never put server data, the API token or personal data in browser storage (CLAUDE.md, section 8).
 * Every function survives blocked storage.
 */
export const WELCOME_KEY = 'spiderred.welcome.v1'
export const THEME_KEY = 'spiderred.theme.v1'
export const SLIM_KEY = 'spiderred.menu-slim.v1'
export const RATE_UNIT_KEY = 'spiderred.rate-unit.v1'

export type ThemeChoice = 'system' | 'light' | 'dark'

/** Whether speeds are shown in bytes per second (MB/s) or bits per second (Mbit/s). */
export type RateUnit = 'bytes' | 'bits'

function read(key: string): string | null | undefined {
  try {
    return window.localStorage.getItem(key)
  } catch {
    // Storage is blocked.
    return undefined
  }
}

function write(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value)
  } catch {
    // Storage is blocked: the choice lasts until the window closes, and that is all.
  }
}

/** Whether the welcome was shown before. If storage cannot be read, it counts as shown. */
export function welcomeSeen(): boolean {
  const value = read(WELCOME_KEY)
  // Asking again at every start would only be annoying when storage is blocked.
  return value === undefined ? true : value !== null
}

/** Remembers that the welcome was shown. Does nothing if storage cannot be written. */
export function rememberWelcomeSeen(): void {
  write(WELCOME_KEY, '1')
}

/** The chosen theme. "system" until the person picks one. */
export function savedTheme(): ThemeChoice {
  const value = read(THEME_KEY)
  return value === 'light' || value === 'dark' ? value : 'system'
}

/** Remembers the chosen theme. */
export function rememberTheme(choice: ThemeChoice): void {
  write(THEME_KEY, choice)
}

/** Whether the person made the side menu narrow. `null` means they never chose. */
export function savedSlimMenu(): boolean | null {
  const value = read(SLIM_KEY)
  if (value === '1') return true
  if (value === '0') return false
  return null
}

/** Remembers whether the side menu is narrow. */
export function rememberSlimMenu(slim: boolean): void {
  write(SLIM_KEY, slim ? '1' : '0')
}

/** How speeds are shown. Bytes until the person picks bits. */
export function savedRateUnit(): RateUnit {
  return read(RATE_UNIT_KEY) === 'bits' ? 'bits' : 'bytes'
}

/** Remembers how speeds are shown. */
export function rememberRateUnit(unit: RateUnit): void {
  write(RATE_UNIT_KEY, unit)
}

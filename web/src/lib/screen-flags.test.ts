import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  rememberRateUnit,
  rememberSlimMenu,
  rememberTheme,
  rememberWelcomeSeen,
  RATE_UNIT_KEY,
  savedRateUnit,
  savedSlimMenu,
  savedTheme,
  THEME_KEY,
  WELCOME_KEY,
  welcomeSeen,
} from './screen-flags'

describe('the welcome flag', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('is not set for a person who has not seen the welcome', () => {
    window.localStorage.clear()
    expect(welcomeSeen()).toBe(false)
  })

  it('is set once the welcome was shown, and under a name that says which welcome it was', () => {
    window.localStorage.clear()
    rememberWelcomeSeen()
    expect(welcomeSeen()).toBe(true)
    expect(WELCOME_KEY).toBe('spiderred.welcome.v1')
    expect(window.localStorage.length).toBe(1)
  })

  it('counts as seen when the browser will not say, so nobody is asked at every start', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('storage is blocked')
    })
    expect(welcomeSeen()).toBe(true)
  })

  it('does not fail when the browser will not save it', () => {
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('storage is full')
    })
    expect(() => {
      rememberWelcomeSeen()
    }).not.toThrow()
  })
})

describe('the theme and menu flags', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('follows the system until a theme was chosen', () => {
    window.localStorage.clear()
    expect(savedTheme()).toBe('system')
    rememberTheme('dark')
    expect(savedTheme()).toBe('dark')
    rememberTheme('system')
    expect(savedTheme()).toBe('system')
  })

  it('ignores a stored theme it does not know', () => {
    window.localStorage.setItem(THEME_KEY, 'purple')
    expect(savedTheme()).toBe('system')
  })

  it('tells "never chose" apart from a chosen menu width', () => {
    window.localStorage.clear()
    expect(savedSlimMenu()).toBeNull()
    rememberSlimMenu(true)
    expect(savedSlimMenu()).toBe(true)
    rememberSlimMenu(false)
    expect(savedSlimMenu()).toBe(false)
  })

  it('shows speeds in bytes until bits were chosen, and ignores anything else', () => {
    window.localStorage.clear()
    expect(savedRateUnit()).toBe('bytes')
    rememberRateUnit('bits')
    expect(savedRateUnit()).toBe('bits')
    rememberRateUnit('bytes')
    expect(savedRateUnit()).toBe('bytes')
    window.localStorage.setItem(RATE_UNIT_KEY, 'furlongs')
    expect(savedRateUnit()).toBe('bytes')
  })

  it('falls back to the defaults when storage is blocked', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('storage is blocked')
    })
    expect(savedRateUnit()).toBe('bytes')
    expect(savedTheme()).toBe('system')
    expect(savedSlimMenu()).toBeNull()
  })
})

import { afterEach, describe, expect, it, vi } from 'vitest'

import { rememberWelcomeSeen, WELCOME_KEY, welcomeSeen } from './welcome'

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

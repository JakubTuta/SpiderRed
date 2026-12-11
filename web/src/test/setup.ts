import * as matchers from '@testing-library/jest-dom/matchers'
import { cleanup, configure } from '@testing-library/react'
import { afterAll, afterEach, beforeAll, beforeEach, expect, vi } from 'vitest'

import { rememberWelcomeSeen } from '@/lib/screen-flags'

import { resetFake } from './handlers'
import { server } from './server'

// `@testing-library/jest-dom/vitest` does the same, but it imports `vitest` itself, and the
// package store holds several copies of `vitest`. A test file then sometimes had an `expect`
// without the matchers ("Invalid Chai property: toBeInTheDocument"). The types are in
// `jest-dom.d.ts`.
expect.extend(matchers)

/** Adds a browser feature that jsdom lacks. Does nothing if it already exists. */
function polyfill(target: object, name: string, value: unknown): void {
  if ((target as Record<string, unknown>)[name] === undefined) {
    Object.defineProperty(target, name, { value, configurable: true, writable: true })
  }
}

// jsdom lacks a few browser features that Radix UI relies on.
class ResizeObserverStub {
  observe = vi.fn()
  unobserve = vi.fn()
  disconnect = vi.fn()
}
vi.stubGlobal('ResizeObserver', ResizeObserverStub)
polyfill(window, 'matchMedia', (query: string) => ({
  matches: false,
  media: query,
  addEventListener: vi.fn(),
  removeEventListener: vi.fn(),
}))
polyfill(Element.prototype, 'hasPointerCapture', () => false)
polyfill(Element.prototype, 'setPointerCapture', vi.fn())
polyfill(Element.prototype, 'releasePointerCapture', vi.fn())
polyfill(Element.prototype, 'scrollIntoView', vi.fn())
polyfill(Element.prototype, 'scrollTo', vi.fn())
vi.stubGlobal('scrollTo', vi.fn())

configure({ asyncUtilTimeout: 4000 })

beforeAll(() => {
  server.listen({ onUnhandledFrame: 'error' })
})

beforeEach(() => {
  // Most tests are not about the welcome, and it would sit on top of everything they look at.
  rememberWelcomeSeen()
})

afterEach(() => {
  cleanup()
  window.localStorage.clear()
  server.resetHandlers()
  resetFake()
})

afterAll(() => {
  server.close()
})

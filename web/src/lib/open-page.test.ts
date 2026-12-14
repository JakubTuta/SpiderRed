import { describe, expect, it, vi } from 'vitest'

import { listenForOpenPage, OPEN_PAGE_EVENT } from './open-page'

function send(detail: unknown) {
  window.dispatchEvent(new CustomEvent(OPEN_PAGE_EVENT, { detail }))
}

describe('listenForOpenPage', () => {
  it('opens the pages a notification may lead to', () => {
    const open = vi.fn()
    const stop = listenForOpenPage(open)
    for (const path of ['/devices/7', '/devices', '/blocking', '/past']) send(path)
    stop()
    expect(open.mock.calls.flat()).toEqual(['/devices/7', '/devices', '/blocking', '/past'])
  })

  it('ignores anything else', () => {
    const open = vi.fn()
    const stop = listenForOpenPage(open)
    for (const detail of [
      '/settings',
      '/devices/abc',
      '/devices/7/extra',
      '/devices/7?rename=1',
      '//example.org',
      'https://example.org',
      '/devices/7\n',
      42,
      null,
      { path: '/devices' },
    ]) {
      send(detail)
    }
    window.dispatchEvent(new Event(OPEN_PAGE_EVENT))
    stop()
    expect(open).not.toHaveBeenCalled()
  })

  it('stops listening when told to', () => {
    const open = vi.fn()
    listenForOpenPage(open)()
    send('/devices')
    expect(open).not.toHaveBeenCalled()
  })
})

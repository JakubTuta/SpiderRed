import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { OPEN_PAGE_EVENT } from '@/lib/open-page'
import { fake } from '@/test/handlers'
import { renderApp } from '@/test/render'

function aDeviceNamedNothing(id: number, firstSeen: string) {
  return {
    id,
    mac: `aa:bb:cc:00:00:${String(id).padStart(2, '0')}`,
    otherMacs: [],
    name: 'Unnamed device',
    userName: null,
    discoveredName: null,
    model: null,
    vendor: null,
    kind: 'unknown' as const,
    isRouter: false,
    isThisPc: false,
    usesPrivateAddress: false,
    online: true,
    ips: ['192.168.18.99'],
    firstSeen,
    lastSeen: firstSeen,
    link: null,
  }
}

describe('the page frame', () => {
  it('has a main menu with every page, and marks the one that is open', async () => {
    await renderApp('/')
    const menu = await screen.findByRole('navigation', { name: 'Main' })
    for (const name of [
      'Home',
      'Devices',
      'Programs',
      'Speed and quality',
      'Live feed',
      'The past',
      'Blocking',
      'Learn',
      'Settings',
    ]) {
      expect(within(menu).getByRole('link', { name })).toBeInTheDocument()
    }
    expect(within(menu).getByRole('link', { name: 'Home' })).toHaveAttribute('aria-current', 'page')
  })

  it('says how many devices are new, in words, on the Devices link', async () => {
    fake.devices = [...fake.devices, aDeviceNamedNothing(9, new Date().toISOString())]
    await renderApp('/')
    expect(await screen.findByRole('link', { name: 'Devices, 1 new' })).toBeInTheDocument()
  })

  it('says Now before the speed in the bottom bar, and that it is not the top speed', async () => {
    await renderApp('/')
    const bar = await screen.findByRole('contentinfo', { name: 'Status' })
    const link = within(bar).getByRole('link', { name: /^Now/ })
    expect(link).toHaveAccessibleDescription(/not your top speed.*speed test/)
  })

  it('says Paused on the Blocking link while blocking is paused', async () => {
    fake.blocking = { ...fake.blocking, state: 'paused', pausedUntil: null, pauseReason: 'user' }
    await renderApp('/')
    expect(await screen.findByRole('link', { name: 'Blocking, paused' })).toBeInTheDocument()
  })

  it('makes the menu narrow and wide again, and remembers it', async () => {
    const user = userEvent.setup()
    await renderApp('/')
    const menu = await screen.findByRole('navigation', { name: 'Main' })
    expect(within(menu).getByText('Speed and quality')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Collapse the menu' }))
    expect(within(menu).queryByText('Speed and quality')).not.toBeInTheDocument()
    // Icons only, so the links keep their names.
    expect(within(menu).getByRole('link', { name: 'Speed and quality' })).toBeInTheDocument()
    expect(window.localStorage.getItem('spiderred.menu-slim.v1')).toBe('1')

    await user.click(screen.getByRole('button', { name: 'Expand the menu' }))
    expect(within(menu).getByText('Speed and quality')).toBeInTheDocument()
  })

  it('shows the status bar with the numbers of the network', async () => {
    await renderApp('/')
    const bar = await screen.findByRole('contentinfo', { name: 'Status' })
    expect(await within(bar).findByRole('link', { name: /2 online/ })).toHaveAttribute(
      'href',
      '/devices',
    )
    expect(within(bar).getByRole('link', { name: /Blocking/ })).toHaveAttribute('href', '/blocking')
    expect(within(bar).getByRole('link', { name: /Connection/ })).toHaveAttribute('href', '/speed')
  })

  it('switches the theme from the status bar and remembers it', async () => {
    const user = userEvent.setup()
    await renderApp('/')
    const bar = await screen.findByRole('contentinfo', { name: 'Status' })

    await user.click(within(bar).getByRole('button', { name: 'Switch to the dark theme' }))
    expect(document.documentElement).toHaveClass('dark')
    expect(window.localStorage.getItem('spiderred.theme.v1')).toBe('dark')

    await user.click(within(bar).getByRole('button', { name: 'Switch to the light theme' }))
    expect(document.documentElement).not.toHaveClass('dark')
    expect(window.localStorage.getItem('spiderred.theme.v1')).toBe('light')
  })
})

describe('a request from the desktop app to open a page', () => {
  it('opens the page of a device, and ignores a page it does not know', async () => {
    await renderApp('/')
    await screen.findByRole('navigation', { name: 'Main' })

    window.dispatchEvent(new CustomEvent(OPEN_PAGE_EVENT, { detail: '/settings' }))
    expect(screen.queryByRole('heading', { level: 1, name: 'Settings' })).not.toBeInTheDocument()

    const device = fake.devices[0]
    if (!device) throw new Error('the fake network has no device')
    window.dispatchEvent(new CustomEvent(OPEN_PAGE_EVENT, { detail: `/devices/${device.id}` }))
    expect(await screen.findByRole('heading', { level: 1, name: device.name })).toBeInTheDocument()
  })
})

describe('the alerts button', () => {
  it('counts what was not opened yet, lists it newest first, and counts down once opened', async () => {
    fake.alerts = [
      {
        id: 1,
        title: 'A new device joined',
        body: 'Unnamed device is on your network.',
        createdAt: new Date().toISOString(),
        link: { page: 'device', id: 9 },
      },
      {
        id: 2,
        title: 'Weekly summary',
        body: 'Your week is ready.',
        createdAt: new Date().toISOString(),
        link: null,
      },
    ]
    const user = userEvent.setup()
    await renderApp('/')
    const bar = await screen.findByRole('contentinfo', { name: 'Status' })
    const button = await within(bar).findByRole('button', { name: /2 alerts/ })

    await user.click(button)
    const popover = await screen.findByRole('dialog', { name: 'Alerts' })
    const titles = within(popover)
      .getAllByRole('listitem')
      .map((item) => within(item).getAllByText(/./)[0]?.textContent)
    expect(titles).toEqual(['Weekly summary', 'A new device joined'])

    await user.click(within(popover).getByRole('button', { name: 'Close alerts' }))
    await waitFor(() => {
      expect(within(bar).getByRole('button', { name: /0 alerts/ })).toBeInTheDocument()
    })
  })

  it('says nothing is new when there are no alerts', async () => {
    const user = userEvent.setup()
    await renderApp('/')
    const bar = await screen.findByRole('contentinfo', { name: 'Status' })
    await user.click(within(bar).getByRole('button', { name: /alerts/ }))
    expect(await screen.findByText(/Nothing new/)).toBeInTheDocument()
  })
})

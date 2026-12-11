import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, disconnectedNetwork, fake, problem } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

function newDevice(id: number, minutesAgo: number, overrides: Record<string, unknown> = {}) {
  const at = new Date(Date.now() - minutesAgo * 60_000).toISOString()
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
    firstSeen: at,
    lastSeen: at,
    link: null,
    ...overrides,
  }
}

describe('Home', () => {
  it('says all is calm, and how many devices are online', async () => {
    await renderApp('/')
    expect(
      await screen.findByRole('heading', { level: 1, name: 'All calm at home.' }),
    ).toBeInTheDocument()
    expect(await screen.findByText(/2 devices are online/)).toBeInTheDocument()
  })

  it('has three cards for what is happening right now', async () => {
    await renderApp('/')
    const region = await screen.findByRole('region', { name: 'Right now' })
    expect(await within(region).findByRole('heading', { name: 'At home now' })).toBeInTheDocument()
    expect(within(region).getByRole('heading', { name: 'Connection' })).toBeInTheDocument()
    expect(within(region).getByRole('heading', { name: 'Blocking' })).toBeInTheDocument()
    expect(within(region).getByRole('link', { name: 'Open the device map' })).toHaveAttribute(
      'href',
      '/devices',
    )
    expect(within(region).getByRole('link', { name: 'See speed and quality' })).toHaveAttribute(
      'href',
      '/speed',
    )
    expect(within(region).getByRole('link', { name: 'Open blocking' })).toHaveAttribute(
      'href',
      '/blocking',
    )
  })

  it('shows the newest new device, and offers to name it or find it on the map', async () => {
    fake.devices = [...fake.devices, newDevice(9, 12)]
    await renderApp('/')
    const card = await screen
      .findByRole('article', { hidden: false, name: 'New device' })
      .catch(() => null)
    const region = card ?? (await screen.findByLabelText('New device'))
    expect(within(region).getByText('New')).toBeInTheDocument()
    expect(
      within(region).getByRole('heading', { name: /Unnamed device joined 12 minutes ago/ }),
    ).toBeInTheDocument()
    expect(within(region).getByText(/We can't tell what it is yet/)).toBeInTheDocument()
    expect(within(region).getByRole('link', { name: 'Give it a name' })).toHaveAttribute(
      'href',
      '/devices/9?rename=true',
    )
    expect(within(region).getByRole('link', { name: 'Show on the map' })).toHaveAttribute(
      'href',
      '/devices?sel=9',
    )
  })

  it('shows no new device card when nobody new joined', async () => {
    await renderApp('/')
    await screen.findByRole('heading', { level: 1 })
    expect(screen.queryByLabelText('New device')).not.toBeInTheDocument()
  })

  it('says blocking is paused in the headline and on its card', async () => {
    fake.blocking = { ...fake.blocking, state: 'paused', pauseReason: 'user', pausedUntil: null }
    await renderApp('/')
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Blocking is paused.' }),
    ).toBeInTheDocument()
    const region = screen.getByRole('region', { name: 'Right now' })
    expect(await within(region).findByText('Paused')).toBeInTheDocument()
  })

  it('says so when this PC has no network', async () => {
    fake.network = disconnectedNetwork
    await renderApp('/')
    expect(
      await screen.findByRole('heading', { level: 1, name: 'This PC is not connected.' }),
    ).toBeInTheDocument()
  })

  it('shows what is worth a look, with a link to the weekly summary', async () => {
    await renderApp('/')
    expect(
      await screen.findByRole('heading', { name: 'Worth a look this week' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Read your weekly summary' })).toHaveAttribute(
      'href',
      '/past',
    )
  })

  it('keeps the addresses in details that the person opens', async () => {
    const user = userEvent.setup()
    await renderApp('/')
    const trigger = await screen.findByRole('button', { name: /Network details/ })
    expect(screen.queryByText('192.168.18.110')).not.toBeInTheDocument()
    await user.click(trigger)
    expect(await screen.findByText('192.168.18.110')).toBeVisible()
    expect(screen.getByText('192.168.18.1, 1.1.1.1')).toBeVisible()
    expect(screen.getByRole('button', { name: 'What is a router?' })).toBeInTheDocument()
  })

  it('shows a friendly error with a retry for the card that failed, and keeps the rest', async () => {
    server.use(http.get(api('/api/v1/quality'), () => problem(500, 'SpiderRed hit a problem.')))
    await renderApp('/')
    const region = await screen.findByRole('region', { name: 'Right now' })
    expect(await within(region).findByText('SpiderRed hit a problem.')).toBeInTheDocument()
    expect(within(region).getByRole('heading', { name: 'At home now' })).toBeInTheDocument()
  })
})

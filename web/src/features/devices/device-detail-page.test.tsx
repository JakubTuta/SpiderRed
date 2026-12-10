import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { Device } from '@/api/generated/Device'
import { api, fake, problem } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

/** The unnamed phone of the fake network, with a few more facts. */
function phone(overrides: Partial<Device> = {}): Device {
  const found = fake.devices.find((device) => device.id === 3)
  if (!found) throw new Error('the fake network has no unnamed phone')
  return { ...found, ...overrides }
}

function setPhone(overrides: Partial<Device>): void {
  fake.devices = fake.devices.map((device) => (device.id === 3 ? phone(overrides) : device))
}

describe('DeviceDetailPage', () => {
  it('opens from the list and goes back to it', async () => {
    const user = userEvent.setup()
    await renderApp('/devices')

    await user.click(await screen.findByRole('link', { name: 'Details of Unnamed device' }))
    await user.click(await screen.findByRole('link', { name: 'All devices' }))
    expect(await screen.findByRole('heading', { name: 'Devices' })).toBeInTheDocument()
  })

  it('says who the device is, in plain words', async () => {
    setPhone({
      userName: 'Anna’s phone',
      name: 'Anna’s phone',
      discoveredName: 'iPhone-7',
      model: 'iPhone 15',
      vendor: 'Apple',
      kind: 'phone',
      online: true,
      lastSeen: '2026-12-03T10:00:00Z',
    })
    await renderApp('/devices/3')

    expect(await screen.findByRole('heading', { name: 'Anna’s phone' })).toBeInTheDocument()
    expect(screen.getByText('Online now')).toBeInTheDocument()
    const about = screen.getByRole('region', { name: 'About this device' })
    expect(within(about).getByText('Name you gave')).toBeInTheDocument()
    expect(within(about).getByText('iPhone-7')).toBeInTheDocument()
    expect(within(about).getByText('iPhone 15')).toBeInTheDocument()
    expect(within(about).getByText('Apple')).toBeInTheDocument()
    expect(within(about).getByText('A phone')).toBeInTheDocument()
    expect(within(about).getByText('Right now')).toBeInTheDocument()
  })

  it('says when a device was last seen if it is not online', async () => {
    await renderApp('/devices/3')

    expect(await screen.findByText(/, last seen /)).toBeInTheDocument()
    expect(screen.getByText('Not seen right now')).toBeInTheDocument()
  })

  it('shows every address, and explains a private one', async () => {
    setPhone({ otherMacs: ['02:00:00:00:00:21'], ips: ['192.168.18.105', 'fe80::1'] })
    await renderApp('/devices/3')

    const addresses = await screen.findByRole('region', { name: 'Addresses' })
    expect(within(addresses).getByText('192.168.18.105, fe80::1')).toBeInTheDocument()
    expect(within(addresses).getByText('da:a1:19:00:00:01')).toBeInTheDocument()
    expect(within(addresses).getByText('02:00:00:00:00:21')).toBeInTheDocument()
    expect(within(addresses).getByText(/random hardware address/)).toBeInTheDocument()
  })

  it('says the device has not said anything when nobody did', async () => {
    await renderApp('/devices/3')

    const said = await screen.findByRole('region', { name: 'What the device told SpiderRed' })
    expect(within(said).getByText(/has not said anything about itself yet/)).toBeInTheDocument()
  })

  it('says what each source said and what the device offers', async () => {
    fake.deviceSaid[3] = {
      sources: [
        { source: 'mdns', name: 'Anna’s phone', model: null },
        { source: 'ssdp', name: 'Living room', model: 'Cast 2' },
      ],
      services: ['_airplay._tcp', '_acme-widget._tcp'],
    }
    await renderApp('/devices/3')

    const said = await screen.findByRole('region', { name: 'What the device told SpiderRed' })
    const sources = within(said).getByRole('list', { name: 'What the device said' })
    const [first, second] = within(sources).getAllByRole('listitem')
    expect(first).toHaveTextContent('It announced itself: Anna’s phone')
    expect(second).toHaveTextContent('It described itself: Living room (model Cast 2)')
    const offers = within(said).getByRole('list', { name: 'What the device offers' })
    expect(
      within(offers).getByText('AirPlay video (Apple TV, some TVs and speakers)'),
    ).toBeInTheDocument()
    expect(within(offers).getByText('_acme-widget._tcp')).toBeInTheDocument()
  })

  it('shows when the device was online', async () => {
    fake.history.devices = {
      starts: [
        new Date(Date.UTC(2026, 11, 2, 0)).toISOString(),
        new Date(Date.UTC(2026, 11, 2, 1)).toISOString(),
      ],
      watchedSeconds: [3600, 3600],
      items: [
        {
          deviceId: 3,
          name: 'Unnamed device',
          kind: 'phone',
          onlineSeconds: 5400,
          buckets: [3600, 1800],
        },
      ],
    }
    await renderApp('/devices/3')

    const online = await screen.findByRole('region', { name: 'When it was online' })
    expect(
      await within(online).findByRole('img', {
        name: 'Unnamed device: online for 1 hour 30 minutes',
      }),
    ).toBeInTheDocument()
    expect(within(online).getByRole('list', { name: 'What the shades mean' })).toBeInTheDocument()
  })

  it('says so when the device was not online in that time', async () => {
    await renderApp('/devices/3')

    const online = await screen.findByRole('region', { name: 'When it was online' })
    expect(
      await within(online).findByText('Unnamed device was not seen online in the last 24 hours.'),
    ).toBeInTheDocument()
  })

  it('shows the websites the device asked for, and can block one for this device', async () => {
    fake.lookups.names = {
      3: {
        items: [{ name: 'www.example.com', lookups: 90, blocked: 0, about: null, includes: [] }],
        otherLookups: 0,
      },
    }
    await renderApp('/devices/3')

    const websites = await screen.findByRole('region', { name: 'Websites it asked for' })
    expect(await within(websites).findByText('www.example.com')).toBeInTheDocument()
    expect(
      within(websites).getByRole('button', {
        name: 'Block www.example.com for Unnamed device',
      }),
    ).toBeInTheDocument()
  })

  it('asks for a shorter or longer time for both lists', async () => {
    const user = userEvent.setup()
    await renderApp('/devices/3')
    await screen.findByRole('region', { name: 'Websites it asked for' })

    await user.click(screen.getByRole('radio', { name: 'Week' }))

    expect(fake.history.requestedRanges).toContain('week')
    const websites = screen.getByRole('region', { name: 'Websites it asked for' })
    expect(within(websites).getByText(/in the last 7 days/)).toBeInTheDocument()
    const online = screen.getByRole('region', { name: 'When it was online' })
    expect(await within(online).findByText(/in the last 7 days/)).toBeInTheDocument()
  })

  it('leaves out the history of the router and this PC', async () => {
    await renderApp('/devices/1')

    expect(await screen.findByRole('heading', { name: 'Your router' })).toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'When it was online' })).not.toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'Websites it asked for' })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /^Block internet/ })).not.toBeInTheDocument()
  })

  it('renames the device from its page', async () => {
    const user = userEvent.setup()
    await renderApp('/devices/3')

    await user.click(await screen.findByRole('button', { name: /^Rename/ }))
    const dialog = await screen.findByRole('dialog')
    await user.type(within(dialog).getByRole('textbox'), 'Anna’s phone')
    await user.click(within(dialog).getByRole('button', { name: 'Save' }))

    expect(await screen.findByRole('heading', { name: 'Anna’s phone' })).toBeInTheDocument()
  })

  it('shows the rule of the device and offers to edit it', async () => {
    fake.rules.rules = [
      {
        id: 1,
        subject: { kind: 'device', deviceId: 3 },
        action: 'block',
        mode: 'enforce',
        timing: { kind: 'always' },
        enabled: true,
        inEffect: true,
        createdAt: '2026-12-03T10:00:00Z',
        blockedLookups: 0,
        wouldBlockLookups: 0,
      },
    ]
    await renderApp('/devices/3')

    expect(await screen.findByRole('link', { name: 'Edit rule for Unnamed device' })).toBeVisible()
    expect(screen.queryByRole('button', { name: /^Block internet/ })).not.toBeInTheDocument()
  })

  it('says it cannot find a device that is gone, or one that is not a number', async () => {
    await renderApp('/devices/999')
    expect(await screen.findByText('We cannot find this device')).toBeInTheDocument()
  })

  it('does not ask for a device whose id is not a number', async () => {
    let asked = false
    server.use(
      http.get(api('/api/v1/devices/:id'), () => {
        asked = true
        return problem(404, 'There is no device with this id.')
      }),
    )
    await renderApp('/devices/abc')

    expect(await screen.findByText('We cannot find this device')).toBeInTheDocument()
    expect(asked).toBe(false)
  })

  it('says it could not load the device, and tries again when asked', async () => {
    const user = userEvent.setup()
    server.use(http.get(api('/api/v1/devices/:id'), () => problem(500, 'The backend is down.')))
    await renderApp('/devices/3')

    expect(await screen.findByText('We could not load this')).toBeInTheDocument()

    server.resetHandlers()
    await user.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByRole('heading', { name: 'Unnamed device' })).toBeInTheDocument()
  })
})

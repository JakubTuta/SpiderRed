import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { Device } from '@/api/generated/Device'
import { api, fake, problem, runningLookupSensor } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

/** The unnamed phone of the fake network. */
function unnamedPhone(): Device {
  const found = fake.devices.find((d) => d.id === 3)
  if (!found) throw new Error('the fake network has no unnamed phone')
  return found
}

function setPhone(overrides: Partial<Device>): void {
  fake.devices = fake.devices.map((device) =>
    device.id === 3 ? { ...device, ...overrides } : device,
  )
}

describe('DevicePage', () => {
  it('opens from the device list and goes back to it', async () => {
    const user = userEvent.setup()
    await renderApp('/devices?sel=3')

    await user.click(await screen.findByRole('link', { name: /Open the device page/ }))
    expect(await screen.findByRole('heading', { name: 'Unnamed device', level: 1 })).toBeVisible()
    await user.click(within(screen.getByRole('main')).getByRole('link', { name: 'Devices' }))
    expect(await screen.findByRole('heading', { name: 'Devices', level: 1 })).toBeInTheDocument()
  })

  it('says who the device is, in plain words, and where each fact comes from', async () => {
    setPhone({
      userName: 'Anna’s phone',
      name: 'Anna’s phone',
      discoveredName: 'iPhone-7',
      model: 'iPhone 15',
      vendor: 'Apple',
      kind: 'phone',
      online: true,
      lastSeen: new Date().toISOString(),
      link: { kind: 'wifi', band: 'ghz5', signalDbm: -50 },
    })
    fake.deviceSaid[3] = {
      sources: [{ source: 'mdns', name: 'iPhone-7', model: 'iPhone 15' }],
      services: [],
    }
    await renderApp('/devices/3')

    expect(await screen.findByRole('heading', { name: 'Anna’s phone', level: 1 })).toBeVisible()
    expect(screen.getByText('Online · seen just now')).toBeInTheDocument()
    const about = screen.getByRole('region', { name: 'About this device' })
    expect(within(about).getByText('Probably a phone')).toBeInTheDocument()
    expect(within(about).getByText('From how it introduced itself')).toBeInTheDocument()
    expect(within(about).getByText('Apple')).toBeInTheDocument()
    expect(within(about).getByText('Wi-Fi 5 GHz, strong signal')).toBeInTheDocument()
    expect(within(about).getByText('Last seen just now')).toBeInTheDocument()
  })

  it('says when a device was last seen if it is not online', async () => {
    await renderApp('/devices/3')

    expect(await screen.findByText(/^Away · seen /)).toBeInTheDocument()
  })

  it('says it cannot tell what it does not know', async () => {
    await renderApp('/devices/3')

    const about = await screen.findByRole('region', { name: 'About this device' })
    expect(within(about).getByText("We can't tell yet")).toBeInTheDocument()
    expect(within(about).getByText('Unknown: it uses a private address')).toBeInTheDocument()
    expect(within(about).getByText("Your router doesn't say")).toBeInTheDocument()
  })

  it('keeps the technical details closed until they are asked for', async () => {
    setPhone({ otherMacs: ['02:00:00:00:00:21'], ips: ['192.168.18.105', 'fe80::1'] })
    fake.deviceSaid[3] = {
      sources: [
        { source: 'mdns', name: 'Anna’s phone', model: null },
        { source: 'ssdp', name: 'Living room', model: 'Cast 2' },
      ],
      services: ['_airplay._tcp', '_acme-widget._tcp'],
    }
    const user = userEvent.setup()
    await renderApp('/devices/3')

    expect(screen.queryByText('192.168.18.105, fe80::1')).not.toBeInTheDocument()
    await user.click(await screen.findByRole('button', { name: /Technical details/ }))

    expect(await screen.findByText('192.168.18.105, fe80::1')).toBeInTheDocument()
    expect(screen.getByText('da:a1:19:00:00:01')).toBeInTheDocument()
    expect(screen.getByText('02:00:00:00:00:21')).toBeInTheDocument()
    expect(screen.getByText(/random hardware address/)).toBeInTheDocument()
    const sources = screen.getByRole('list', { name: 'What the device said' })
    const [first, second] = within(sources).getAllByRole('listitem')
    expect(first).toHaveTextContent('It announced itself: Anna’s phone')
    expect(second).toHaveTextContent('It described itself: Living room (model Cast 2)')
    const offers = screen.getByRole('list', { name: 'What the device offers' })
    expect(
      within(offers).getByText('AirPlay video (Apple TV, some TVs and speakers)'),
    ).toBeInTheDocument()
    expect(within(offers).getByText('_acme-widget._tcp')).toBeInTheDocument()
  })

  it('says the device has not said anything when nobody did', async () => {
    const user = userEvent.setup()
    await renderApp('/devices/3')

    await user.click(await screen.findByRole('button', { name: /Technical details/ }))
    expect(await screen.findByText(/has not said anything about itself yet/)).toBeInTheDocument()
  })

  it('shows a track for each of the last seven days', async () => {
    const now = new Date()
    const starts = Array.from({ length: 168 }, (_, index) => {
      const at = new Date(now)
      at.setMinutes(0, 0, 0)
      at.setHours(at.getHours() - (167 - index))
      return at.toISOString()
    })
    fake.history.devices = {
      starts,
      watchedSeconds: starts.map(() => 3600),
      items: [
        {
          deviceId: 3,
          name: 'Unnamed device',
          kind: 'phone',
          onlineSeconds: 3600,
          buckets: starts.map((_, index) => (index === 100 ? 3600 : 0)),
        },
      ],
    }
    await renderApp('/devices/3')

    const week = await screen.findByRole('region', { name: 'When it was home this week' })
    expect(await within(week).findByText('Today')).toBeInTheDocument()
    expect(within(week).getAllByRole('img')).toHaveLength(7)
    expect(within(week).getByText(/Home for about 1 hour in the last 7 days/)).toBeInTheDocument()
    expect(within(week).getByText(/Not measured: SpiderRed wasn.t running/)).toBeInTheDocument()
  })

  it('says so when the device is not among those that were home', async () => {
    await renderApp('/devices/3')

    const week = await screen.findByRole('region', { name: 'When it was home this week' })
    expect(
      await within(week).findByText(/Unnamed device was not seen at home this week/),
    ).toBeInTheDocument()
  })

  it('shows the websites the device asked for, and how many were blocked', async () => {
    fake.lookups.names = {
      3: {
        items: [
          {
            name: 'doubleclick.net',
            lookups: 96,
            blocked: 96,
            about: null,
            includes: [],
          },
          { name: 'www.example.com', lookups: 90, blocked: 0, about: null, includes: [] },
        ],
        otherLookups: 14,
      },
    }
    fake.lookups.status = runningLookupSensor()
    await renderApp('/devices/3')

    const lookups = await screen.findByRole('region', { name: 'What it looked up most' })
    expect(await within(lookups).findByText('doubleclick.net')).toBeInTheDocument()
    expect(within(lookups).getByText('All blocked')).toBeInTheDocument()
    expect(within(lookups).getByText('90 times')).toBeInTheDocument()
    expect(within(lookups).getByText(/and 14 other lookups/)).toBeInTheDocument()
  })

  it('says the home name server is off when it has never counted names', async () => {
    fake.lookups.names = { 3: { items: [], otherLookups: 0 } }
    await renderApp('/devices/3')

    const lookups = await screen.findByRole('region', { name: 'What it looked up most' })
    expect(await within(lookups).findByText('The home name server is off')).toBeInTheDocument()
    expect(within(lookups).getByRole('link', { name: 'Blocking' })).toHaveAttribute(
      'href',
      '/blocking',
    )
  })

  it('leaves out the history of the router and this PC, and the buttons that do not fit', async () => {
    await renderApp('/devices/1')

    expect(await screen.findByRole('heading', { name: 'Your router', level: 1 })).toBeVisible()
    expect(
      screen.queryByRole('region', { name: 'When it was home this week' }),
    ).not.toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'What it looked up most' })).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Same device as/ })).toBeDisabled()
    expect(screen.getByRole('button', { name: /Stop its internet/ })).toBeDisabled()
  })

  it('shows what this PC is doing: its speed, busiest programs and data this week', async () => {
    fake.live = {
      intervalMs: 2000,
      points: [
        {
          at: '2026-12-10T10:00:00Z',
          thisPc: { downloadBytesPerSec: 2_300_000, uploadBytesPerSec: 120_000 },
          wholeHome: null,
        },
        {
          at: '2026-12-10T10:00:02Z',
          thisPc: { downloadBytesPerSec: 2_400_000, uploadBytesPerSec: 130_000 },
          wholeHome: null,
        },
      ],
    }
    fake.traffic = {
      available: true,
      items: [{ program: 'vivaldi', downloadBytesPerSec: 1_500_000, uploadBytesPerSec: 30_000 }],
    }
    fake.history.usage = [
      {
        start: '2026-12-09T00:00:00Z',
        watchedSeconds: 86_400,
        thisPcReceivedBytes: 5_000_000_000,
        thisPcSentBytes: 200_000_000,
        thisPcMeasuredSeconds: 86_400,
        homeReceivedBytes: 0,
        homeSentBytes: 0,
        homeMeasuredSeconds: 0,
      },
    ]
    fake.history.programs = {
      items: [
        {
          name: 'vivaldi',
          receivedBytes: 3_000_000_000,
          sentBytes: 50_000_000,
          about: null,
          includes: [],
        },
      ],
      otherReceivedBytes: 0,
      otherSentBytes: 0,
      kinds: [],
    }
    await renderApp('/devices/2')

    expect(await screen.findByRole('heading', { name: 'This PC', level: 1 })).toBeVisible()
    const speed = await screen.findByRole('region', { name: 'Traffic right now' })
    expect(await within(speed).findByRole('group', { name: 'Download 2.4 MB/s' })).toBeVisible()
    const now = screen.getByRole('region', { name: 'Programs using the network now' })
    expect(await within(now).findByText('vivaldi')).toBeVisible()
    expect(within(now).getByText('Down 1.5 MB/s · Up 30.0 KB/s')).toBeVisible()
    expect(within(now).getByRole('link', { name: /Open the Programs page/ })).toHaveAttribute(
      'href',
      '/programs',
    )
    const used = await screen.findByRole('region', { name: 'Data used' })
    expect(within(used).getByText(/This PC downloaded 5\.0 GB and uploaded 200 MB/)).toBeVisible()
    expect(within(used).queryByRole('button', { name: 'Whole home' })).not.toBeInTheDocument()
    const top = await screen.findByRole('region', {
      name: 'Programs that used the most data this week',
    })
    expect(within(top).getByText('vivaldi')).toBeVisible()
    // What other devices have, and a PC cannot: lookups come from the name server of the home.
    expect(screen.queryByRole('region', { name: 'What it looked up most' })).not.toBeInTheDocument()
  })

  it('keeps the cards of this PC off the page of every other device', async () => {
    await renderApp('/devices/3')

    expect(await screen.findByRole('heading', { name: 'Unnamed device', level: 1 })).toBeVisible()
    expect(screen.queryByRole('region', { name: 'Traffic right now' })).not.toBeInTheDocument()
    expect(
      screen.queryByRole('region', { name: 'Programs using the network now' }),
    ).not.toBeInTheDocument()
  })

  it('renames the device from its page, and takes the name back', async () => {
    const user = userEvent.setup()
    await renderApp('/devices/3')

    await user.click(await screen.findByRole('button', { name: /^Rename/ }))
    const field = await screen.findByLabelText('Device name')
    expect(field).toHaveFocus()
    await user.type(field, '  Anna’s phone ')
    await user.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByRole('heading', { name: 'Anna’s phone', level: 1 })).toBeVisible()
    expect(fake.devices.find((d) => d.id === 3)?.userName).toBe('Anna’s phone')

    await user.click(screen.getByRole('button', { name: /^Rename/ }))
    await user.click(await screen.findByRole('button', { name: "Use the device's own name" }))
    expect(await screen.findByRole('heading', { name: 'Unnamed device', level: 1 })).toBeVisible()
  })

  it('opens ready to be named when asked from the home page', async () => {
    await renderApp('/devices/3?rename=true')

    expect(await screen.findByLabelText('Device name')).toHaveFocus()
  })

  it('explains why a name was refused', async () => {
    fake.lookups.names = { 3: { items: [], otherLookups: 0 } }
    server.use(
      http.patch(api('/api/v1/devices/:id'), () =>
        problem(422, 'Please use 64 characters or fewer.'),
      ),
    )
    const user = userEvent.setup()
    await renderApp('/devices/3?rename=true')

    await user.type(await screen.findByLabelText('Device name'), 'x')
    await user.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByRole('alert')).toHaveTextContent('Please use 64 characters or fewer.')
  })

  it('combines two entries that are the same device, after showing both', async () => {
    fake.devices = [
      ...fake.devices,
      {
        ...unnamedPhone(),
        id: 4,
        mac: 'da:a1:19:00:00:02',
        ips: ['192.168.18.106'],
        online: true,
      },
    ]
    const user = userEvent.setup()
    await renderApp('/devices/3')

    await user.click(await screen.findByRole('button', { name: /Same device as/ }))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).queryByText('Your router')).not.toBeInTheDocument()
    expect(within(dialog).queryByText('This PC')).not.toBeInTheDocument()
    const combine = within(dialog).getByRole('button', { name: 'Combine…' })
    expect(combine).toBeDisabled()
    await user.click(within(dialog).getByRole('radio', { name: /192\.168\.18\.106/ }))
    await user.click(combine)
    expect(fake.devices).toHaveLength(4)
    expect(within(dialog).getByText('Combine these two?')).toBeInTheDocument()
    await user.click(within(dialog).getByRole('button', { name: 'Back' }))
    expect(within(dialog).getByRole('radio', { name: /192\.168\.18\.106/ })).toBeChecked()
    await user.click(within(dialog).getByRole('button', { name: 'Combine…' }))
    await user.click(within(dialog).getByRole('button', { name: 'Yes, combine' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(fake.devices.map((d) => d.id)).toEqual([1, 2, 3])
  })

  it('says so when there is nothing to combine a device with', async () => {
    const user = userEvent.setup()
    await renderApp('/devices/3')

    await user.click(await screen.findByRole('button', { name: /Same device as/ }))
    expect(
      await screen.findByText('There are no other devices to combine this one with.'),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Combine…' })).toBeDisabled()
  })

  it('explains when two entries could not be combined', async () => {
    fake.devices = [...fake.devices, { ...unnamedPhone(), id: 4, mac: 'da:a1:19:00:00:02' }]
    server.use(
      http.post(api('/api/v1/devices/:id/merge'), () =>
        problem(422, 'Pick a different device. These two are the same entry.'),
      ),
    )
    const user = userEvent.setup()
    await renderApp('/devices/3')

    await user.click(await screen.findByRole('button', { name: /Same device as/ }))
    const dialog = await screen.findByRole('dialog')
    await user.click(within(dialog).getByRole('radio'))
    await user.click(within(dialog).getByRole('button', { name: 'Combine…' }))
    await user.click(within(dialog).getByRole('button', { name: 'Yes, combine' }))

    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Pick a different device')
  })

  it('offers to stop the internet of a device, or to edit the rule that already does', async () => {
    await renderApp('/devices/3')
    expect(
      await screen.findByRole('button', { name: 'Block internet for Unnamed device' }),
    ).toBeInTheDocument()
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
    expect(await screen.findByText('Internet blocked')).toBeInTheDocument()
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
    expect(await screen.findByRole('heading', { name: 'Unnamed device', level: 1 })).toBeVisible()
  })
})

import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { Device } from '@/api/generated/Device'
import { api, fake, problem } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

/** The unnamed phone of the fake network. */
function unnamedPhone(): Device {
  const found = fake.devices.find((d) => d.id === 3)
  if (!found) throw new Error('the fake network has no unnamed phone')
  return found
}

function setPhone(change: Partial<Device>): void {
  fake.devices = fake.devices.map((d) => (d.id === 3 ? { ...d, ...change } : d))
}

describe('DevicesPage map', () => {
  it('counts the devices and draws one dot for each, in words', async () => {
    await renderApp('/devices')

    expect(await screen.findByText(/3 known · 2 online\./)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Your router, router, online' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'This PC, computer, online' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Unnamed device, device, away' })).toBeInTheDocument()
  })

  it('says what a missing line means', async () => {
    await renderApp('/devices')

    expect(await screen.findByText(/No line: we can.t tell how it connects/)).toBeInTheDocument()
  })

  it('shows the device and two things to do when a dot is picked, and closes again', async () => {
    const user = userEvent.setup()
    setPhone({ name: 'Anna phone', userName: 'Anna phone', vendor: 'Apple', kind: 'phone' })
    await renderApp('/devices')

    const dot = await screen.findByRole('button', { name: 'Anna phone, phone, away' })
    expect(dot).toHaveAttribute('aria-pressed', 'false')
    await user.click(dot)

    const panel = screen.getByRole('complementary', { name: 'About the picked device' })
    expect(await within(panel).findByRole('heading', { name: 'Anna phone' })).toBeInTheDocument()
    expect(within(panel).getByText('Probably a phone')).toBeInTheDocument()
    expect(within(panel).getByText('Apple')).toBeInTheDocument()
    expect(within(panel).getByRole('link', { name: /Open the device page/ })).toHaveAttribute(
      'href',
      '/devices/3',
    )
    expect(dot).toHaveAttribute('aria-pressed', 'true')

    await user.click(within(panel).getByRole('button', { name: 'Close details' }))
    expect(within(panel).queryByRole('heading', { name: 'Anna phone' })).not.toBeInTheDocument()
    expect(dot).toHaveAttribute('aria-pressed', 'false')
  })

  it('opens with the device picked when the address says so', async () => {
    await renderApp('/devices?sel=3')

    const panel = await screen.findByRole('complementary', { name: 'About the picked device' })
    expect(
      await within(panel).findByRole('heading', { name: 'Unnamed device' }),
    ).toBeInTheDocument()
    expect(within(panel).getByText('Unknown: it uses a private address')).toBeInTheDocument()
  })

  it('says a device that could not be told apart is not known by kind or maker', async () => {
    await renderApp('/devices?sel=3')

    const panel = await screen.findByRole('complementary', { name: 'About the picked device' })
    expect(await within(panel).findByText("We can't tell yet")).toBeInTheDocument()
    expect(within(panel).getByText("We can't tell")).toBeInTheDocument()
  })

  it('names a device from the panel', async () => {
    const user = userEvent.setup()
    await renderApp('/devices?sel=3')

    const panel = await screen.findByRole('complementary', { name: 'About the picked device' })
    await user.click(await within(panel).findByRole('button', { name: 'Rename' }))
    const dialog = await screen.findByRole('dialog')
    await user.type(within(dialog).getByLabelText('Device name'), '  Anna phone  ')
    await user.click(within(dialog).getByRole('button', { name: 'Save' }))

    expect(await within(panel).findByRole('heading', { name: 'Anna phone' })).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(fake.devices.find((d) => d.id === 3)?.userName).toBe('Anna phone')
  })

  it('explains why a name was refused and keeps the window open', async () => {
    server.use(
      http.patch(api('/api/v1/devices/:id'), () =>
        problem(422, 'Please use 64 characters or fewer.'),
      ),
    )
    const user = userEvent.setup()
    await renderApp('/devices?sel=3')

    await user.click(await screen.findByRole('button', { name: 'Rename' }))
    await user.type(await screen.findByLabelText('Device name'), 'x')
    await user.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByRole('alert')).toHaveTextContent('Please use 64 characters or fewer.')
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })

  it('removes a name again', async () => {
    setPhone({ userName: 'Old name', name: 'Old name' })
    const user = userEvent.setup()
    await renderApp('/devices?sel=3')

    await user.click(await screen.findByRole('button', { name: 'Rename' }))
    await user.click(await screen.findByRole('button', { name: "Use the device's own name" }))

    const panel = screen.getByRole('complementary', { name: 'About the picked device' })
    expect(
      await within(panel).findByRole('heading', { name: 'Unnamed device' }),
    ).toBeInTheDocument()
  })

  it('folds many alike devices into one dot and lists them when it is picked', async () => {
    fake.devices = [
      ...fake.devices,
      ...[10, 11, 12].map((id): Device => ({
        ...unnamedPhone(),
        id,
        mac: `aa:00:00:00:00:${String(id)}`,
        name: `Bulb ${String(id)}`,
        vendor: 'Philips',
        kind: 'smartHome',
        usesPrivateAddress: false,
        online: true,
      })),
    ]
    const user = userEvent.setup()
    await renderApp('/devices')

    const dot = await screen.findByRole('button', {
      name: 'Smart-home gadgets, 3 devices, 3 online',
    })
    expect(screen.queryByRole('button', { name: /^Bulb 10/ })).not.toBeInTheDocument()
    await user.click(dot)

    const panel = screen.getByRole('complementary', { name: 'About the picked device' })
    expect(within(panel).getByRole('heading', { name: 'Smart-home gadgets' })).toBeInTheDocument()
    await user.click(within(panel).getByRole('button', { name: /Bulb 11/ }))
    expect(await within(panel).findByRole('heading', { name: 'Bulb 11' })).toBeInTheDocument()
  })

  it('shows an empty state when nothing is known yet', async () => {
    fake.devices = []
    await renderApp('/devices')
    expect(await screen.findByText('No devices yet')).toBeInTheDocument()
  })

  it('shows an error when the service does not answer', async () => {
    server.use(http.get(api('/api/v1/devices'), () => problem(500, 'SpiderRed hit a problem.')))
    await renderApp('/devices')
    expect(await screen.findByText('SpiderRed hit a problem.')).toBeInTheDocument()
  })

  it('says how many are online, away and new when nothing is picked', async () => {
    setPhone({ firstSeen: new Date(Date.now() - 3600_000).toISOString() })
    await renderApp('/devices')

    const panel = await screen.findByRole('complementary', { name: 'About the picked device' })
    expect(await within(panel).findByText('New this week', { selector: 'div' })).toBeInTheDocument()
    expect(within(panel).getByRole('heading', { name: 'At a glance' })).toBeInTheDocument()
    expect(within(panel).getByRole('button', { name: /Unnamed device/ })).toBeInTheDocument()
  })
})

describe('DevicesPage list', () => {
  it('lists every device with its status in words', async () => {
    await renderApp('/devices?view=list')

    expect(await screen.findByRole('button', { name: 'Your router, online' })).toBeInTheDocument()
    const unnamed = screen.getByRole('button', { name: 'Unnamed device, away' })
    expect(within(unnamed).getByText(/Away, /)).toBeInTheDocument()
    expect(within(unnamed).getByText('Unknown kind · maker unknown')).toBeInTheDocument()
    expect(within(unnamed).getByText("We can't tell")).toBeInTheDocument()
  })

  it('says how the router has a device connected', async () => {
    setPhone({ link: { kind: 'wifi', band: 'ghz5', signalDbm: -48 } })
    await renderApp('/devices?view=list')

    const phone = await screen.findByRole('button', { name: 'Unnamed device, away' })
    expect(within(phone).getByText('Wi-Fi 5 GHz, strong signal')).toBeInTheDocument()
  })

  it('switches between the map and the list', async () => {
    const user = userEvent.setup()
    await renderApp('/devices')

    await user.click(await screen.findByRole('button', { name: 'List' }))
    expect(await screen.findByRole('searchbox', { name: 'Search devices' })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Map' }))
    expect(await screen.findByText(/No line:/)).toBeInTheDocument()
  })

  it('finds a device by what the person types, and says when nothing matches', async () => {
    const user = userEvent.setup()
    await renderApp('/devices?view=list')

    await screen.findByRole('button', { name: 'This PC, online' })
    await user.type(screen.getByRole('searchbox', { name: 'Search devices' }), 'router')
    expect(screen.getByRole('button', { name: 'Your router, online' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'This PC, online' })).not.toBeInTheDocument()

    await user.clear(screen.getByRole('searchbox', { name: 'Search devices' }))
    await user.type(screen.getByRole('searchbox', { name: 'Search devices' }), 'zzzz')
    expect(screen.getByText('No device matches')).toBeInTheDocument()
  })

  it('shows only the devices that are online, or only those that are away', async () => {
    const user = userEvent.setup()
    await renderApp('/devices?view=list')

    await screen.findByRole('button', { name: 'Unnamed device, away' })
    await user.click(screen.getByRole('button', { name: 'Online' }))
    expect(screen.queryByRole('button', { name: 'Unnamed device, away' })).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'This PC, online' })).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Away' }))
    expect(screen.getByRole('button', { name: 'Unnamed device, away' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'This PC, online' })).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'All' }))
    expect(screen.getByRole('button', { name: 'This PC, online' })).toBeInTheDocument()
  })

  it('shows only new devices when asked, and marks them', async () => {
    setPhone({ firstSeen: new Date(Date.now() - 3600_000).toISOString() })
    const user = userEvent.setup()
    await renderApp('/devices?view=list&filter=new')

    const row = await screen.findByRole('button', { name: 'Unnamed device, away' })
    expect(within(row).getByText('New')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'This PC, online' })).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'All' }))
    expect(screen.getByRole('button', { name: 'This PC, online' })).toBeInTheDocument()
  })

  it('picks a row and shows it in the panel', async () => {
    const user = userEvent.setup()
    await renderApp('/devices?view=list')

    const row = await screen.findByRole('button', { name: 'Unnamed device, away' })
    await user.click(row)

    expect(row).toHaveAttribute('aria-pressed', 'true')
    const panel = screen.getByRole('complementary', { name: 'About the picked device' })
    expect(await within(panel).findByRole('link', { name: /Open the device page/ })).toBeVisible()
  })

  it('shows that a device is blocked', async () => {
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
    await renderApp('/devices?view=list')

    const row = await screen.findByRole('button', { name: 'Unnamed device, away' })
    expect(await within(row).findByText('Internet blocked')).toBeInTheDocument()
  })

  it('does not say blocked for a rule that is switched off or paused', async () => {
    fake.rules.rules = [
      {
        id: 1,
        subject: { kind: 'device', deviceId: 3 },
        action: 'block',
        mode: 'enforce',
        timing: { kind: 'always' },
        enabled: false,
        inEffect: true,
        createdAt: '2026-12-03T10:00:00Z',
        blockedLookups: 0,
        wouldBlockLookups: 0,
      },
    ]
    await renderApp('/devices?view=list')

    const row = await screen.findByRole('button', { name: 'Unnamed device, away' })
    expect(await within(row).findByText('Block rule is off')).toBeInTheDocument()
    expect(within(row).queryByText('Internet blocked')).not.toBeInTheDocument()
  })
})

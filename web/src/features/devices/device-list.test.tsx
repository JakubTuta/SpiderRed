import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { Device } from '@/api/generated/Device'
import { api, fake, problem } from '@/test/handlers'
import { renderApp, renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { DeviceList } from './device-list'

/** The unnamed phone of the fake network. */
function unnamedPhone(): Device {
  const found = fake.devices.find((d) => d.id === 3)
  if (!found) throw new Error('the fake network has no unnamed phone')
  return found
}

describe('DeviceList', () => {
  it('lists devices with plain-language status and badges', async () => {
    renderWithProviders(<DeviceList />)

    const router = (await screen.findByRole('heading', { name: 'Your router' })).closest('li')
    expect(router).not.toBeNull()
    expect(within(router as HTMLElement).getByText('Router')).toBeInTheDocument()
    expect(within(router as HTMLElement).getByText('Online')).toBeInTheDocument()

    const thisPc = screen.getByRole('heading', { name: 'This PC' }).closest('li') as HTMLElement
    expect(
      within(thisPc).getByText('This PC', { selector: '[data-slot="badge"]' }),
    ).toBeInTheDocument()

    const unnamed = screen
      .getByRole('heading', { name: 'Unnamed device' })
      .closest('li') as HTMLElement
    expect(within(unnamed).getByText('Private address')).toBeInTheDocument()
    expect(within(unnamed).getByText('Not seen right now')).toBeInTheDocument()
    expect(within(unnamed).getByText(/last seen/)).toBeInTheDocument()
  })

  it('says how the router has a device connected, and nothing when it does not say', async () => {
    fake.devices = fake.devices.map((d) =>
      d.id === 3 ? { ...d, link: { kind: 'wifi', band: 'ghz5', signalDbm: -48 } } : d,
    )
    renderWithProviders(<DeviceList />)

    const phone = (await screen.findByRole('heading', { name: 'Unnamed device' })).closest(
      'li',
    ) as HTMLElement
    expect(within(phone).getByText(/Wi-Fi 5 GHz, strong signal/)).toBeInTheDocument()
    const router = screen.getByRole('heading', { name: 'Your router' }).closest('li') as HTMLElement
    expect(within(router).queryByText(/Wi-Fi|By cable/)).not.toBeInTheDocument()
  })

  it('shows the name and model a device gave itself', async () => {
    fake.devices = fake.devices.map((d) =>
      d.id === 3
        ? { ...d, name: 'Living Room TV', discoveredName: 'Living Room TV', model: 'Chromecast' }
        : d,
    )
    renderWithProviders(<DeviceList />)

    const tv = (await screen.findByRole('heading', { name: 'Living Room TV' })).closest(
      'li',
    ) as HTMLElement
    expect(within(tv).getByText('Model: Chromecast')).toBeInTheDocument()

    const help = within(tv).getByRole('button', { name: 'Where does this name come from?' })
    act(() => {
      help.focus()
    })
    expect(await screen.findByRole('tooltip')).toHaveTextContent(/told SpiderRed its own name/)
  })

  it('does not explain a name the person chose', async () => {
    fake.devices = fake.devices.map((d) =>
      d.id === 3
        ? { ...d, name: 'Anna phone', userName: 'Anna phone', discoveredName: 'Galaxy S23' }
        : d,
    )
    renderWithProviders(<DeviceList />)

    const phone = (await screen.findByRole('heading', { name: 'Anna phone' })).closest(
      'li',
    ) as HTMLElement
    expect(
      within(phone).queryByRole('button', { name: 'Where does this name come from?' }),
    ).not.toBeInTheDocument()
  })

  it('says who made a device and what it looks like', async () => {
    fake.devices = fake.devices.map((d) =>
      d.id === 3 ? { ...d, name: 'Galaxy S23', vendor: 'Samsung', kind: 'phone' } : d,
    )
    renderWithProviders(<DeviceList />)

    const phone = (await screen.findByRole('heading', { name: 'Galaxy S23' })).closest(
      'li',
    ) as HTMLElement
    expect(within(phone).getByText(/Made by Samsung/)).toBeInTheDocument()
    expect(within(phone).getByText(/Looks like a phone/)).toBeInTheDocument()
  })

  it('says when it cannot tell what a device is', async () => {
    renderWithProviders(<DeviceList />)

    const unnamed = (await screen.findByRole('heading', { name: 'Unnamed device' })).closest(
      'li',
    ) as HTMLElement
    expect(within(unnamed).getByText('Type unknown')).toBeInTheDocument()

    const help = within(unnamed).getByRole('button', { name: 'How does SpiderRed guess?' })
    act(() => {
      help.focus()
    })
    expect(await screen.findByRole('tooltip')).toHaveTextContent(/It can be wrong/)
  })

  it('does not say a router or this PC looks like something', async () => {
    renderWithProviders(<DeviceList />)

    const router = (await screen.findByRole('heading', { name: 'Your router' })).closest(
      'li',
    ) as HTMLElement
    expect(within(router).queryByText(/Looks like/)).not.toBeInTheDocument()
    expect(within(router).queryByText('Type unknown')).not.toBeInTheDocument()
  })

  it('combines two entries that are the same device', async () => {
    fake.devices = [
      ...fake.devices,
      {
        ...unnamedPhone(),
        id: 4,
        mac: 'da:a1:19:00:00:02',
        name: 'Unnamed device',
        ips: ['192.168.18.106'],
        online: true,
      },
    ]
    const user = userEvent.setup()
    renderWithProviders(<DeviceList />)

    // Both entries are called "Unnamed device"; the first one in the list is the offline one.
    const [first] = await screen.findAllByRole('button', {
      name: 'Same device as… (Unnamed device)',
    })
    if (!first) throw new Error('no merge button')
    await user.click(first)
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).queryByText('Your router')).not.toBeInTheDocument()
    expect(within(dialog).queryByText('This PC')).not.toBeInTheDocument()

    const combine = within(dialog).getByRole('button', { name: 'Combine…' })
    expect(combine).toBeDisabled()
    await user.click(within(dialog).getByRole('radio', { name: /192\.168\.18\.106/ }))
    await user.click(combine)
    // Nothing is combined until the person has seen both entries and agrees.
    expect(fake.devices).toHaveLength(4)
    expect(within(dialog).getByText(/Combine these two\?/)).toBeInTheDocument()
    await user.click(within(dialog).getByRole('button', { name: 'Yes, combine' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(await screen.findByText(/Also seen as: da:a1:19:00:00:02/)).toBeInTheDocument()
    expect(screen.getAllByRole('heading', { name: 'Unnamed device' })).toHaveLength(1)
    expect(fake.devices.map((d) => d.id)).toEqual([1, 2, 3])
  })

  it('says so when there is nothing to combine a device with', async () => {
    const user = userEvent.setup()
    renderWithProviders(<DeviceList />)

    await user.click(
      await screen.findByRole('button', { name: 'Same device as… (Unnamed device)' }),
    )
    expect(
      await screen.findByText('There are no other devices to combine this one with.'),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Combine…' })).toBeDisabled()
  })

  it('shows enough of each entry to tell the devices apart, and lets the person go back', async () => {
    fake.devices = [
      ...fake.devices,
      {
        ...unnamedPhone(),
        id: 4,
        mac: 'da:a1:19:00:00:02',
        vendor: 'Samsung',
        ips: ['192.168.18.106'],
      },
    ]
    const user = userEvent.setup()
    renderWithProviders(<DeviceList />)

    const [first] = await screen.findAllByRole('button', {
      name: /Same device as… \(Unnamed device\)/,
    })
    if (!first) throw new Error('no merge button')
    await user.click(first)
    const dialog = await screen.findByRole('dialog')
    const choice = within(dialog).getByRole('radio', { name: /192\.168\.18\.106/ })

    expect(choice).toHaveAccessibleName(/da:a1:19:00:00:02/)
    expect(choice).toHaveAccessibleName(/Samsung/)
    await user.click(choice)
    await user.click(within(dialog).getByRole('button', { name: 'Combine…' }))
    await user.click(within(dialog).getByRole('button', { name: 'Back' }))

    expect(within(dialog).getByRole('radio', { name: /192\.168\.18\.106/ })).toBeChecked()
    expect(fake.devices).toHaveLength(4)
  })

  it('explains when two entries could not be combined', async () => {
    fake.devices = [...fake.devices, { ...unnamedPhone(), id: 4, mac: 'da:a1:19:00:00:02' }]
    server.use(
      http.post(api('/api/v1/devices/:id/merge'), () =>
        problem(422, 'Pick a different device. These two are the same entry.'),
      ),
    )
    const user = userEvent.setup()
    renderWithProviders(<DeviceList />)

    const [first] = await screen.findAllByRole('button', {
      name: /Same device as… \(Unnamed device\)/,
    })
    if (!first) throw new Error('no merge button')
    await user.click(first)
    const dialog = await screen.findByRole('dialog')
    const [choice] = within(dialog).getAllByRole('radio')
    if (!choice) throw new Error('no choice')
    await user.click(choice)
    await user.click(within(dialog).getByRole('button', { name: 'Combine…' }))
    await user.click(within(dialog).getByRole('button', { name: 'Yes, combine' }))

    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Pick a different device')
  })

  it('has no merge button for the router or this PC', async () => {
    renderWithProviders(<DeviceList />)

    const router = (await screen.findByRole('heading', { name: 'Your router' })).closest('li')
    expect(
      within(router as HTMLElement).queryByRole('button', { name: /Same device as/ }),
    ).not.toBeInTheDocument()
  })

  it('explains what online means', async () => {
    renderWithProviders(<DeviceList />)

    const router = (await screen.findByRole('heading', { name: 'Your router' })).closest('li')
    const help = within(router as HTMLElement).getByRole('button', {
      name: 'What does online mean?',
    })
    // Keyboard focus opens the tip without a delay.
    act(() => {
      help.focus()
    })

    expect(await screen.findByRole('tooltip')).toHaveTextContent(/in the last 10 minutes/)
  })

  it('shows an empty state when nothing is known yet', async () => {
    fake.devices = []
    renderWithProviders(<DeviceList />)
    expect(await screen.findByText('No devices yet')).toBeInTheDocument()
  })

  it('shows an error when the service does not answer', async () => {
    server.use(http.get(api('/api/v1/devices'), () => problem(500, 'SpiderRed hit a problem.')))
    renderWithProviders(<DeviceList />)
    expect(await screen.findByText('SpiderRed hit a problem.')).toBeInTheDocument()
  })

  it('renames a device and shows the new name', async () => {
    const user = userEvent.setup()
    renderWithProviders(<DeviceList />)

    await user.click(await screen.findByRole('button', { name: 'Rename Unnamed device' }))
    const input = await screen.findByLabelText('Device name')
    await user.type(input, 'Anna phone')
    await user.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByRole('heading', { name: 'Anna phone' })).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(fake.devices.find((d) => d.id === 3)?.userName).toBe('Anna phone')
  })

  it('does not save the spaces around a name', async () => {
    const user = userEvent.setup()
    renderWithProviders(<DeviceList />)

    await user.click(await screen.findByRole('button', { name: 'Rename Unnamed device' }))
    await user.type(await screen.findByLabelText('Device name'), '  Anna phone  ')
    await user.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => {
      expect(fake.devices.find((d) => d.id === 3)?.userName).toBe('Anna phone')
    })
  })

  it('removes a name again', async () => {
    fake.devices = fake.devices.map((d) =>
      d.id === 3 ? { ...d, userName: 'Old name', name: 'Old name' } : d,
    )
    const user = userEvent.setup()
    renderWithProviders(<DeviceList />)

    await user.click(await screen.findByRole('button', { name: 'Rename Old name' }))
    await user.click(await screen.findByRole('button', { name: 'Remove name' }))

    expect(await screen.findByRole('heading', { name: 'Unnamed device' })).toBeInTheDocument()
  })

  it('explains why a name was refused', async () => {
    server.use(
      http.patch(api('/api/v1/devices/:id'), () =>
        problem(422, 'Please use 64 characters or fewer.'),
      ),
    )
    const user = userEvent.setup()
    renderWithProviders(<DeviceList />)

    await user.click(await screen.findByRole('button', { name: 'Rename Unnamed device' }))
    await user.type(await screen.findByLabelText('Device name'), 'x')
    await user.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByRole('alert')).toHaveTextContent('Please use 64 characters or fewer.')
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })

  it('offers to block the internet of a device, but not of the router or this PC', async () => {
    renderWithProviders(<DeviceList />)

    const router = (await screen.findByRole('heading', { name: 'Your router' })).closest(
      'li',
    ) as HTMLElement
    const thisPc = screen.getByRole('heading', { name: 'This PC' }).closest('li') as HTMLElement
    const unnamed = screen
      .getByRole('heading', { name: 'Unnamed device' })
      .closest('li') as HTMLElement
    expect(within(router).queryByRole('button', { name: /Block internet/ })).not.toBeInTheDocument()
    expect(within(thisPc).queryByRole('button', { name: /Block internet/ })).not.toBeInTheDocument()
    expect(
      within(unnamed).getByRole('button', { name: 'Block internet for Unnamed device' }),
    ).toBeInTheDocument()
  })

  it('shows that a device is blocked, and offers to edit its rule instead of a second block', async () => {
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
    await renderApp('/devices')

    const unnamed = (await screen.findByRole('heading', { name: 'Unnamed device' })).closest(
      'li',
    ) as HTMLElement
    expect(await within(unnamed).findByText('Internet blocked')).toBeInTheDocument()
    expect(
      within(unnamed).queryByRole('button', { name: /Block internet/ }),
    ).not.toBeInTheDocument()
    expect(
      within(unnamed).getByRole('link', { name: 'Edit rule for Unnamed device' }),
    ).toHaveAttribute('href', '/protection')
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
    await renderApp('/devices')

    const unnamed = (await screen.findByRole('heading', { name: 'Unnamed device' })).closest(
      'li',
    ) as HTMLElement
    expect(await within(unnamed).findByText('Block rule is off')).toBeInTheDocument()
    expect(within(unnamed).queryByText('Internet blocked')).not.toBeInTheDocument()
  })

  it('says the block is paused while blocking is paused', async () => {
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
    fake.blocking = { ...fake.blocking, state: 'paused', pauseReason: 'user' }
    await renderApp('/devices')

    const unnamed = (await screen.findByRole('heading', { name: 'Unnamed device' })).closest(
      'li',
    ) as HTMLElement
    expect(await within(unnamed).findByText('Block is paused')).toBeInTheDocument()
    expect(within(unnamed).queryByText('Internet blocked')).not.toBeInTheDocument()
  })

  it('finds a device by what the person types, and says when nothing matches', async () => {
    const user = userEvent.setup()
    renderWithProviders(<DeviceList />)

    await screen.findByRole('heading', { name: 'This PC' })
    await user.type(screen.getByRole('searchbox', { name: 'Search devices' }), 'router')
    expect(screen.getByRole('heading', { name: 'Your router' })).toBeInTheDocument()
    expect(screen.queryByRole('heading', { name: 'This PC' })).not.toBeInTheDocument()

    await user.clear(screen.getByRole('searchbox', { name: 'Search devices' }))
    await user.type(screen.getByRole('searchbox', { name: 'Search devices' }), 'zzzz')
    expect(screen.getByText('No device matches')).toBeInTheDocument()
  })

  it('shows only the devices that are online, or only those that are not', async () => {
    const user = userEvent.setup()
    renderWithProviders(<DeviceList />)

    await screen.findByRole('heading', { name: 'Unnamed device' })
    await user.click(screen.getByRole('radio', { name: 'Online' }))
    expect(screen.queryByRole('heading', { name: 'Unnamed device' })).not.toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'This PC' })).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'Not online' }))
    expect(screen.getByRole('heading', { name: 'Unnamed device' })).toBeInTheDocument()
    expect(screen.queryByRole('heading', { name: 'This PC' })).not.toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'All' }))
    expect(screen.getByRole('heading', { name: 'This PC' })).toBeInTheDocument()
  })

  it('sorts devices by name when asked', async () => {
    const user = userEvent.setup()
    renderWithProviders(<DeviceList />)

    await screen.findByRole('heading', { name: 'This PC' })
    await user.click(screen.getByRole('radio', { name: 'Name' }))

    const names = screen.getAllByRole('heading', { level: 3 }).map((heading) => heading.textContent)
    expect(names).toEqual([...names].sort((a, b) => a.localeCompare(b)))
  })
})

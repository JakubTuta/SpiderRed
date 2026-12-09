import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, connectedNetwork, fake, problem } from '@/test/handlers'
import { renderApp, renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { SettingsPage } from './settings-page'

/** A new install searches the network. These tests start from a person who turned it off. */
function searchOff(): void {
  fake.settings = { ...fake.settings, discoveryEnabled: false }
}

describe('SettingsPage', () => {
  it('searches the network on a new install', async () => {
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByRole('switch', { name: 'Search my network' })).toBeChecked()
  })

  it('shows that searching is off until the person turns it on', async () => {
    searchOff()
    renderWithProviders(<SettingsPage />)

    const search = await screen.findByRole('switch', { name: 'Search my network' })
    expect(search).not.toBeChecked()
    expect(
      screen.getByText('Off. Only devices this PC has talked to are listed.'),
    ).toBeInTheDocument()
  })

  it('saves the choice when the switch is turned on', async () => {
    searchOff()
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('switch', { name: 'Search my network' }))

    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Search my network' })).toBeChecked()
    })
    expect(fake.settings.discoveryEnabled).toBe(true)
    expect(screen.getByText('On. The first search starts in a moment.')).toBeInTheDocument()
  })

  it('turns searching off again', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    const search = await screen.findByRole('switch', { name: 'Search my network' })
    expect(search).toBeChecked()
    await user.click(search)

    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Search my network' })).not.toBeChecked()
    })
    expect(fake.settings.discoveryEnabled).toBe(false)
  })

  it('tells about new devices unless the person turns it off', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    const alerts = await screen.findByRole('switch', { name: 'Tell me about new devices' })
    expect(alerts).toBeChecked()
    await user.click(alerts)

    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Tell me about new devices' })).not.toBeChecked()
    })
    expect(fake.settings.notifyNewDevices).toBe(false)
    expect(fake.settings.discoveryEnabled).toBe(true)
  })

  it('keeps the two switches apart', async () => {
    searchOff()
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('switch', { name: 'Search my network' }))
    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Search my network' })).toBeChecked()
    })
    expect(screen.getByRole('switch', { name: 'Tell me about new devices' })).toBeChecked()
  })

  it('says new devices are only noticed partly while searching is off', async () => {
    searchOff()
    renderWithProviders(<SettingsPage />)
    expect(
      await screen.findByText(/only notices devices that this PC talks to/),
    ).toBeInTheDocument()
  })

  it('does not say that once searching is on', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    renderWithProviders(<SettingsPage />)
    await screen.findByRole('switch', { name: 'Tell me about new devices' })
    expect(screen.queryByText(/only notices devices that this PC talks to/)).not.toBeInTheDocument()
  })

  it('explains when the alert choice could not be saved', async () => {
    server.use(
      http.patch(api('/api/v1/settings'), () =>
        problem(500, 'SpiderRed hit a problem. Try again.'),
      ),
    )
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('switch', { name: 'Tell me about new devices' }))

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'SpiderRed hit a problem. Try again.',
    )
    expect(screen.getByRole('switch', { name: 'Tell me about new devices' })).toBeChecked()
  })

  it('says when a search is running', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    fake.network = { ...connectedNetwork, searching: true }
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByText('Searching your network now…')).toBeInTheDocument()
  })

  it('says when the network is bigger than a search covers', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    fake.network = { ...connectedNetwork, subnet: '10.20.0.0/16', searchLimited: true }
    renderWithProviders(<SettingsPage />)

    expect(
      await screen.findByText(/Your network is very big\. A search asks only the 254 addresses/),
    ).toBeInTheDocument()
  })

  it('says the search is paused on a network that is not the home network', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    fake.network = { ...connectedNetwork, otherNetwork: true }
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByText('Paused. This is not your home network.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'This is my network' })).toBeInTheDocument()
  })

  it('says nothing about the size of the network when a search covers it all', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    renderWithProviders(<SettingsPage />)

    await screen.findByText('On. The first search starts in a moment.')
    expect(screen.queryByText(/Your network is very big/)).not.toBeInTheDocument()
  })

  it('says how long ago the last search finished', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    fake.network = {
      ...connectedNetwork,
      lastSearchAt: new Date(Date.now() - 2 * 60 * 1000).toISOString(),
    }
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByText('Last search finished 2 minutes ago.')).toBeInTheDocument()
  })

  it('explains what searching sends', async () => {
    renderWithProviders(<SettingsPage />)

    const help = await screen.findByRole('button', { name: 'What does searching send?' })
    // Keyboard focus opens the tip without a delay.
    act(() => {
      help.focus()
    })

    expect(await screen.findByRole('tooltip')).toHaveTextContent(/one tiny message/)
  })

  it('does not send a weekly summary until the person turns it on', async () => {
    renderWithProviders(<SettingsPage />)

    const digest = await screen.findByRole('switch', { name: 'Send me a weekly summary' })
    expect(digest).not.toBeChecked()
    expect(fake.settings.weeklyDigest).toBe(false)
    expect(
      screen.getByText(/The same summary is always at the top of the Overview/),
    ).toBeInTheDocument()
  })

  it('saves the weekly summary choice and leaves the other switches alone', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('switch', { name: 'Send me a weekly summary' }))

    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Send me a weekly summary' })).toBeChecked()
    })
    expect(fake.settings.weeklyDigest).toBe(true)
    expect(fake.settings.notifyNewDevices).toBe(true)
    expect(fake.settings.discoveryEnabled).toBe(true)

    await user.click(screen.getByRole('switch', { name: 'Send me a weekly summary' }))
    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Send me a weekly summary' })).not.toBeChecked()
    })
    expect(fake.settings.weeklyDigest).toBe(false)
  })

  it('says when the weekly summary choice could not be saved', async () => {
    server.use(
      http.patch(api('/api/v1/settings'), () =>
        problem(500, 'SpiderRed hit a problem. Try again.'),
      ),
    )
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('switch', { name: 'Send me a weekly summary' }))

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'SpiderRed hit a problem. Try again.',
    )
    expect(screen.getByRole('switch', { name: 'Send me a weekly summary' })).not.toBeChecked()
  })

  it('explains when the weekly summary comes', async () => {
    renderWithProviders(<SettingsPage />)

    const help = await screen.findByRole('button', { name: 'When does it come?' })
    act(() => {
      help.focus()
    })

    expect(await screen.findByRole('tooltip')).toHaveTextContent(/the first note comes next week/)
  })

  it('keeps history for a month unless the person picks another time', async () => {
    renderWithProviders(<SettingsPage />)

    const group = await screen.findByRole('radiogroup', { name: 'Keep history for' })
    expect(within(group).getByRole('radio', { name: '1 month' })).toBeChecked()
    expect(within(group).getAllByRole('radio')).toHaveLength(4)
  })

  it('saves a new time to keep history', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('radio', { name: '3 months' }))

    await waitFor(() => {
      expect(screen.getByRole('radio', { name: '3 months' })).toBeChecked()
    })
    expect(fake.settings.historyDays).toBe(90)
    expect(fake.settings.discoveryEnabled).toBe(true)
  })

  it('asks before a shorter time deletes the older history, and saves it when the person agrees', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('radio', { name: '1 week' }))
    const dialog = await screen.findByRole('dialog', { name: 'Keep only 1 week?' })
    expect(fake.settings.historyDays).toBe(30)
    // The dialog hides the page behind it from the accessibility tree.
    expect(screen.getByRole('radio', { name: '1 month', hidden: true })).toBeChecked()
    await user.click(within(dialog).getByRole('button', { name: 'Delete older history' }))

    await waitFor(() => {
      expect(fake.settings.historyDays).toBe(7)
    })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('keeps the history when the person changes their mind about a shorter time', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('radio', { name: '1 week' }))
    const dialog = await screen.findByRole('dialog', { name: 'Keep only 1 week?' })
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(fake.settings.historyDays).toBe(30)
    expect(screen.getByRole('radio', { name: '1 month' })).toBeChecked()
  })

  it('explains when the time to keep history could not be saved', async () => {
    server.use(
      http.patch(api('/api/v1/settings'), () =>
        problem(422, 'SpiderRed can keep history for 7, 30, 90 or 365 days.'),
      ),
    )
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('radio', { name: '1 year' }))

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'SpiderRed can keep history for 7, 30, 90 or 365 days.',
    )
    expect(screen.getByRole('radio', { name: '1 month' })).toBeChecked()
  })

  it('asks before it deletes the history, and deletes it when the person says yes', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('button', { name: 'Delete history…' }))
    const dialog = await screen.findByRole('dialog', { name: 'Delete all history?' })
    expect(fake.history.deletions).toBe(0)
    await user.click(within(dialog).getByRole('button', { name: 'Delete all history' }))

    expect(await screen.findByText('History deleted.')).toBeInTheDocument()
    expect(fake.history.deletions).toBe(1)
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('does not delete the history when the person changes their mind', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('button', { name: 'Delete history…' }))
    const dialog = await screen.findByRole('dialog', { name: 'Delete all history?' })
    await user.click(within(dialog).getByRole('button', { name: 'Keep history' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(fake.history.deletions).toBe(0)
  })

  it('says when the history could not be deleted', async () => {
    server.use(
      http.delete(api('/api/v1/history'), () =>
        problem(500, 'SpiderRed hit a problem. Try again.'),
      ),
    )
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('button', { name: 'Delete history…' }))
    const dialog = await screen.findByRole('dialog', { name: 'Delete all history?' })
    await user.click(within(dialog).getByRole('button', { name: 'Delete all history' }))

    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'SpiderRed hit a problem. Try again.',
    )
    expect(screen.queryByText('History deleted.')).not.toBeInTheDocument()
  })

  it('keeps the home name server off until it is set up', async () => {
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByText('Home name server')).toBeInTheDocument()
    // Two advanced cards: this one and "Read my router".
    expect(screen.getAllByText('Advanced')).toHaveLength(2)
    expect(screen.getByText('Off. Devices ask their own name server.')).toBeInTheDocument()
    expect(screen.queryByRole('switch', { name: /Home name server/ })).not.toBeInTheDocument()
  })

  it('opens the setup steps instead of switching the home name server on by itself', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('button', { name: 'Set up…' }))

    expect(await screen.findByRole('dialog', { name: 'Before you start' })).toBeInTheDocument()
    expect(fake.settings.dnsSensor).toBe(false)
  })

  it('shows how the home name server is doing and switches it off again', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = {
      ...fake.lookups.status,
      state: 'running',
      answering: true,
      address: '192.168.18.110',
      backup: '192.168.18.1',
    }
    const user = userEvent.setup()
    await renderApp('/settings')

    const home = await screen.findByRole('switch', { name: 'Home name server' })
    expect(home).toBeChecked()
    expect(
      await screen.findByText('Working. Devices at home can ask this PC for names.'),
    ).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Open name lookups' })).toHaveAttribute(
      'href',
      '/lookups',
    )
    expect(screen.getByText(/change your router back too/)).toBeInTheDocument()

    await user.click(home)

    await waitFor(() => {
      expect(screen.queryByRole('switch', { name: 'Home name server' })).not.toBeInTheDocument()
    })
    expect(fake.settings.dnsSensor).toBe(false)
    expect(screen.getByRole('button', { name: 'Set up…' })).toBeInTheDocument()
  })

  it('leaves the home name server to an administrator', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.blocking = { ...fake.blocking, canChange: false }
    await renderApp('/settings')

    const home = await screen.findByRole('switch', { name: 'Home name server' })
    await waitFor(() => {
      expect(home).toBeDisabled()
    })
    expect(screen.getByText(/Only a Windows administrator can change this/)).toBeInTheDocument()
  })

  it('shows an error when the settings cannot be loaded', async () => {
    server.use(http.get(api('/api/v1/settings'), () => problem(500, 'SpiderRed hit a problem.')))
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByText('SpiderRed hit a problem.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })

  it('explains when the choice could not be saved', async () => {
    server.use(
      http.patch(api('/api/v1/settings'), () =>
        problem(500, 'SpiderRed hit a problem. Try again.'),
      ),
    )
    searchOff()
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('switch', { name: 'Search my network' }))

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'SpiderRed hit a problem. Try again.',
    )
    expect(screen.getByRole('switch', { name: 'Search my network' })).not.toBeChecked()
  })
})

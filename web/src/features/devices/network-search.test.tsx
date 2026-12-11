import { act, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { queryKeys } from '@/api/query-keys'
import { api, connectedNetwork, fake, problem } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { NetworkSearch } from './network-search'

/** A new install searches the network. These tests start from a person who turned it off. */
function searchOff(): void {
  fake.settings = { ...fake.settings, discoveryEnabled: false }
}

describe('NetworkSearch', () => {
  it('searches the network on a new install', async () => {
    renderWithProviders(<NetworkSearch />)

    expect(await screen.findByRole('switch', { name: 'Search my network' })).toBeChecked()
  })

  it('shows that searching is off until the person turns it on', async () => {
    searchOff()
    renderWithProviders(<NetworkSearch />)

    expect(await screen.findByRole('switch', { name: 'Search my network' })).not.toBeChecked()
    expect(
      screen.getByText('Off. Only devices this PC has talked to are listed.'),
    ).toBeInTheDocument()
  })

  it('saves the choice when the switch is turned on', async () => {
    searchOff()
    const user = userEvent.setup()
    renderWithProviders(<NetworkSearch />)

    await user.click(await screen.findByRole('switch', { name: 'Search my network' }))

    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Search my network' })).toBeChecked()
    })
    expect(fake.settings.discoveryEnabled).toBe(true)
    expect(screen.getByText('On. The first search starts in a moment.')).toBeInTheDocument()
  })

  it('turns searching off again and leaves the other choices alone', async () => {
    const user = userEvent.setup()
    renderWithProviders(<NetworkSearch />)

    await user.click(await screen.findByRole('switch', { name: 'Search my network' }))

    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Search my network' })).not.toBeChecked()
    })
    expect(fake.settings.discoveryEnabled).toBe(false)
    expect(fake.settings.notifyNewDevices).toBe(true)
  })

  it('says why it could not save the choice and keeps the old one', async () => {
    searchOff()
    server.use(http.patch(api('/api/v1/settings'), () => problem(500, 'The database is busy.')))
    const user = userEvent.setup()
    renderWithProviders(<NetworkSearch />)

    await user.click(await screen.findByRole('switch', { name: 'Search my network' }))

    expect(await screen.findByRole('alert')).toHaveTextContent('The database is busy.')
    expect(screen.getByRole('switch', { name: 'Search my network' })).not.toBeChecked()
  })

  it('says when a search is running', async () => {
    fake.network = { ...connectedNetwork, searching: true }
    renderWithProviders(<NetworkSearch />)

    expect(await screen.findByText('Searching your network now…')).toBeInTheDocument()
  })

  it('says how long ago the last search finished', async () => {
    fake.network = {
      ...connectedNetwork,
      lastSearchAt: new Date(Date.now() - 2 * 60 * 1000).toISOString(),
    }
    renderWithProviders(<NetworkSearch />)

    expect(await screen.findByText('Last search finished 2 minutes ago.')).toBeInTheDocument()
  })

  it('says when the network is bigger than a search covers', async () => {
    fake.network = { ...connectedNetwork, subnet: '10.20.0.0/16', searchLimited: true }
    renderWithProviders(<NetworkSearch />)

    expect(
      await screen.findByText(/Your network is very big\. A search asks only the 254 addresses/),
    ).toBeInTheDocument()
  })

  it('says nothing about the size of the network when a search covers it all', async () => {
    renderWithProviders(<NetworkSearch />)

    await screen.findByText('On. The first search starts in a moment.')
    expect(screen.queryByText(/Your network is very big/)).not.toBeInTheDocument()
  })

  it('says the search is paused on a network that is not the home network', async () => {
    fake.network = { ...connectedNetwork, otherNetwork: true }
    renderWithProviders(<NetworkSearch />)

    expect(await screen.findByText('Paused. This is not your home network.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'This is my network' })).toBeInTheDocument()
  })

  it('starts a search at once when the person asks for one', async () => {
    const user = userEvent.setup()
    renderWithProviders(<NetworkSearch />)

    await user.click(await screen.findByRole('button', { name: 'Search now' }))

    await waitFor(() => {
      expect(fake.searchesStarted).toBe(1)
    })
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
  })

  it('shows the search that follows when the network says it is running', async () => {
    const user = userEvent.setup()
    const { client } = renderWithProviders(<NetworkSearch />)
    await user.click(await screen.findByRole('button', { name: 'Search now' }))
    await waitFor(() => {
      expect(fake.searchesStarted).toBe(1)
    })

    // What the server's `network.changed` event makes the app do.
    fake.network = { ...connectedNetwork, searching: true }
    await act(() => client.invalidateQueries({ queryKey: queryKeys.network }))

    expect(await screen.findByText('Searching your network now…')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Searching…' })).toBeDisabled()
  })

  it('does not offer a search while a search is running', async () => {
    fake.network = { ...connectedNetwork, searching: true }
    renderWithProviders(<NetworkSearch />)

    await screen.findByText('Searching your network now…')
    expect(screen.getByRole('button', { name: 'Searching…' })).toBeDisabled()
  })

  it('does not offer a search while searching is off or on another network', async () => {
    searchOff()
    renderWithProviders(<NetworkSearch />)

    await screen.findByText('Off. Only devices this PC has talked to are listed.')
    expect(screen.queryByRole('button', { name: 'Search now' })).not.toBeInTheDocument()
  })

  it('does not offer a search on a network that is not the home network', async () => {
    fake.network = { ...connectedNetwork, otherNetwork: true }
    renderWithProviders(<NetworkSearch />)

    await screen.findByText('Paused. This is not your home network.')
    expect(screen.queryByRole('button', { name: 'Search now' })).not.toBeInTheDocument()
  })

  it('says why a search could not start', async () => {
    server.use(
      http.post(api('/api/v1/discovery/scan'), () =>
        problem(
          429,
          'A search was started a moment ago. You can search again in 40 seconds.',
          'urn:spiderred:problem:too-soon',
        ),
      ),
    )
    const user = userEvent.setup()
    renderWithProviders(<NetworkSearch />)

    await user.click(await screen.findByRole('button', { name: 'Search now' }))

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'You can search again in 40 seconds.',
    )
  })

  it('explains what searching sends', async () => {
    renderWithProviders(<NetworkSearch />)

    const help = await screen.findByRole('button', { name: 'What does searching send?' })
    // Keyboard focus opens the tip without a delay.
    act(() => {
      help.focus()
    })

    expect(await screen.findByRole('tooltip')).toHaveTextContent(/one tiny message/)
  })

  it('shows an error when the settings cannot be loaded', async () => {
    server.use(http.get(api('/api/v1/settings'), () => problem(500, 'SpiderRed hit a problem.')))
    renderWithProviders(<NetworkSearch />)

    expect(await screen.findByText('SpiderRed hit a problem.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })
})

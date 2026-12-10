import { act, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, connectedNetwork, fake, problem } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { SearchCard } from './search-card'

/** A new install searches the network. These tests start from a person who turned it off. */
function searchOff(): void {
  fake.settings = { ...fake.settings, discoveryEnabled: false }
}

describe('SearchCard', () => {
  it('searches the network on a new install', async () => {
    renderWithProviders(<SearchCard />)

    expect(await screen.findByRole('switch', { name: 'Search my network' })).toBeChecked()
  })

  it('shows that searching is off until the person turns it on', async () => {
    searchOff()
    renderWithProviders(<SearchCard />)

    expect(await screen.findByRole('switch', { name: 'Search my network' })).not.toBeChecked()
    expect(
      screen.getByText('Off. Only devices this PC has talked to are listed.'),
    ).toBeInTheDocument()
  })

  it('saves the choice when the switch is turned on', async () => {
    searchOff()
    const user = userEvent.setup()
    renderWithProviders(<SearchCard />)

    await user.click(await screen.findByRole('switch', { name: 'Search my network' }))

    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Search my network' })).toBeChecked()
    })
    expect(fake.settings.discoveryEnabled).toBe(true)
    expect(screen.getByText('On. The first search starts in a moment.')).toBeInTheDocument()
  })

  it('turns searching off again and leaves the other choices alone', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SearchCard />)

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
    renderWithProviders(<SearchCard />)

    await user.click(await screen.findByRole('switch', { name: 'Search my network' }))

    expect(await screen.findByRole('alert')).toHaveTextContent('The database is busy.')
    expect(screen.getByRole('switch', { name: 'Search my network' })).not.toBeChecked()
  })

  it('says when a search is running', async () => {
    fake.network = { ...connectedNetwork, searching: true }
    renderWithProviders(<SearchCard />)

    expect(await screen.findByText('Searching your network now…')).toBeInTheDocument()
  })

  it('says how long ago the last search finished', async () => {
    fake.network = {
      ...connectedNetwork,
      lastSearchAt: new Date(Date.now() - 2 * 60 * 1000).toISOString(),
    }
    renderWithProviders(<SearchCard />)

    expect(await screen.findByText('Last search finished 2 minutes ago.')).toBeInTheDocument()
  })

  it('says when the network is bigger than a search covers', async () => {
    fake.network = { ...connectedNetwork, subnet: '10.20.0.0/16', searchLimited: true }
    renderWithProviders(<SearchCard />)

    expect(
      await screen.findByText(/Your network is very big\. A search asks only the 254 addresses/),
    ).toBeInTheDocument()
  })

  it('says nothing about the size of the network when a search covers it all', async () => {
    renderWithProviders(<SearchCard />)

    await screen.findByText('On. The first search starts in a moment.')
    expect(screen.queryByText(/Your network is very big/)).not.toBeInTheDocument()
  })

  it('says the search is paused on a network that is not the home network', async () => {
    fake.network = { ...connectedNetwork, otherNetwork: true }
    renderWithProviders(<SearchCard />)

    expect(await screen.findByText('Paused. This is not your home network.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'This is my network' })).toBeInTheDocument()
  })

  it('explains what searching sends', async () => {
    renderWithProviders(<SearchCard />)

    const help = await screen.findByRole('button', { name: 'What does searching send?' })
    // Keyboard focus opens the tip without a delay.
    act(() => {
      help.focus()
    })

    expect(await screen.findByRole('tooltip')).toHaveTextContent(/one tiny message/)
  })

  it('shows an error when the settings cannot be loaded', async () => {
    server.use(http.get(api('/api/v1/settings'), () => problem(500, 'SpiderRed hit a problem.')))
    renderWithProviders(<SearchCard />)

    expect(await screen.findByText('SpiderRed hit a problem.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })
})

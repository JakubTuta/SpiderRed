import { screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, connectedNetwork, disconnectedNetwork, fake, problem } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { NetworkOverview } from './network-overview'

describe('NetworkOverview', () => {
  it('shows how this PC is connected, in plain words', async () => {
    renderWithProviders(<NetworkOverview />)

    expect(await screen.findByText('Connected by cable')).toBeInTheDocument()
    expect(screen.getByText('2 devices online, 3 known.')).toBeInTheDocument()
  })

  it('keeps addresses in details that the person opens, and leaves out the adapter and range', async () => {
    const user = userEvent.setup()
    renderWithProviders(<NetworkOverview />)

    const details = (await screen.findByText('Network details')).closest('details')
    expect(details).not.toHaveAttribute('open')
    await user.click(screen.getByText('Network details'))

    expect(details).toHaveAttribute('open')
    expect(screen.getByText('192.168.18.110')).toBeVisible()
    expect(screen.getByText('192.168.18.1')).toBeVisible()
    expect(screen.getByText('192.168.18.1, 1.1.1.1')).toBeVisible()
    expect(screen.queryByText('Realtek Gaming 2.5GbE Family Controller')).not.toBeInTheDocument()
    expect(screen.queryByText('Network range')).not.toBeInTheDocument()
  })

  it('asks the person to turn on searching before showing home internet use', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: false }
    renderWithProviders(<NetworkOverview />)

    expect(await screen.findByText('Whole home internet use')).toBeInTheDocument()
    expect(await screen.findByText(/on the Devices page to see this/)).toBeInTheDocument()
  })

  it('shows how fast the whole home uses the internet', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    fake.network = {
      ...connectedNetwork,
      routerSharesTraffic: true,
      homeTraffic: {
        downloadBytesPerSec: 2_300_000,
        uploadBytesPerSec: 120_000,
        measuredAt: '2026-12-01T10:00:00Z',
      },
    }
    renderWithProviders(<NetworkOverview />)

    expect(await screen.findByText('Downloading 2.3 MB/s')).toBeInTheDocument()
    expect(screen.getByText('Uploading 120 KB/s')).toBeInTheDocument()
  })

  it('says it is measuring while the first speed is not ready', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    fake.network = { ...connectedNetwork, routerSharesTraffic: true }
    renderWithProviders(<NetworkOverview />)
    expect(await screen.findByText('Measuring…')).toBeInTheDocument()
  })

  it('says it is asking the router before it knows whether it shares', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    renderWithProviders(<NetworkOverview />)
    expect(await screen.findByText('Asking your router…')).toBeInTheDocument()
  })

  it('says calmly when the router does not share its counters', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    fake.network = { ...connectedNetwork, routerSharesTraffic: false }
    renderWithProviders(<NetworkOverview />)
    expect(
      await screen.findByText(
        'Your router does not share this. That is common, and nothing is wrong.',
      ),
    ).toBeInTheDocument()
  })

  it('explains jargon through labelled help buttons', async () => {
    renderWithProviders(<NetworkOverview />)
    await screen.findByText('Connected by cable')
    expect(screen.getByRole('button', { name: 'What is a router?' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'What is an IP address?' })).toBeInTheDocument()
  })

  it('says so when the PC is offline', async () => {
    fake.network = disconnectedNetwork
    renderWithProviders(<NetworkOverview />)
    expect(await screen.findByText('This PC is not connected to a network')).toBeInTheDocument()
  })

  it('shows a friendly error with a way to retry', async () => {
    server.use(http.get(api('/api/v1/network'), () => problem(500, 'SpiderRed hit a problem.')))
    renderWithProviders(<NetworkOverview />)

    expect(await screen.findByText('We could not load this')).toBeInTheDocument()
    expect(screen.getByText('SpiderRed hit a problem.')).toBeInTheDocument()

    server.use(http.get(api('/api/v1/network'), () => HttpResponse.json(fake.network)))
    screen.getByRole('button', { name: 'Try again' }).click()
    expect(await screen.findByText('Connected by cable')).toBeInTheDocument()
  })
})

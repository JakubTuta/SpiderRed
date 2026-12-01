import { screen } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, disconnectedNetwork, fake, problem } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { NetworkOverview } from './network-overview'

describe('NetworkOverview', () => {
  it('shows how this PC is connected, in plain words', async () => {
    renderWithProviders(<NetworkOverview />)

    expect(await screen.findByText('Connected by cable')).toBeInTheDocument()
    expect(screen.getByText('Realtek Gaming 2.5GbE Family Controller')).toBeInTheDocument()
    expect(screen.getByText('192.168.18.110')).toBeInTheDocument()
    expect(screen.getByText('192.168.18.1')).toBeInTheDocument()
    expect(screen.getByText('192.168.18.1, 1.1.1.1')).toBeInTheDocument()
    expect(screen.getByText('2 devices online, 3 known')).toBeInTheDocument()
  })

  it('always reminds the user to use it on their own network', async () => {
    renderWithProviders(<NetworkOverview />)
    expect(await screen.findByText('Use SpiderRed on your own network only')).toBeInTheDocument()
  })

  it('explains jargon through labelled help buttons', async () => {
    renderWithProviders(<NetworkOverview />)
    await screen.findByText('Connected by cable')
    expect(screen.getByRole('button', { name: 'What is a router?' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'What is an address?' })).toBeInTheDocument()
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

import { screen } from '@testing-library/react'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, fake, problem, sampleConnections } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { ActivityList } from './activity-list'

describe('ActivityList', () => {
  it('groups connections by program and says who is on the other side', async () => {
    renderWithProviders(<ActivityList />)

    expect(await screen.findByRole('heading', { name: 'vivaldi' })).toBeInTheDocument()
    expect(screen.getByText('3 connections')).toBeInTheDocument()
    expect(screen.getByText('Talking to: Internet (2), Your router (1)')).toBeInTheDocument()
  })

  it('shows website names and says honestly that they are a guess', async () => {
    fake.connections = sampleConnections.map((connection, index) =>
      index === 0
        ? { ...connection, remoteKind: 'website', remoteName: 'www.youtube.com' }
        : connection,
    )
    renderWithProviders(<ActivityList />)

    expect(await screen.findByText(/www\.youtube\.com \(1\)/)).toBeInTheDocument()
    expect(screen.getByText(/Website names are a guess/)).toBeInTheDocument()
  })

  it('does not talk about guessed names when there are none', async () => {
    renderWithProviders(<ActivityList />)
    expect(await screen.findByRole('heading', { name: 'vivaldi' })).toBeInTheDocument()
    expect(screen.queryByText(/Website names are a guess/)).not.toBeInTheDocument()
  })

  it('shows how fast each program goes when the helper can measure it', async () => {
    fake.connections = [
      ...sampleConnections,
      ...sampleConnections.map((connection) => ({ ...connection, program: 'steam' })),
    ]
    fake.traffic = {
      available: true,
      items: [{ program: 'vivaldi', downloadBytesPerSec: 2_300_000, uploadBytesPerSec: 45_200 }],
    }
    renderWithProviders(<ActivityList />)

    expect(await screen.findByText('Downloading 2.3 MB/s')).toBeInTheDocument()
    expect(screen.getByText('Uploading 45.2 KB/s')).toBeInTheDocument()
    expect(screen.queryByText(/background helper/)).not.toBeInTheDocument()
    // Programs that are not in the list are quiet.
    expect(screen.getByText('No data is moving right now.')).toBeInTheDocument()
  })

  it('says calmly that speeds need the background helper when they cannot be measured', async () => {
    renderWithProviders(<ActivityList />)

    expect(await screen.findByRole('heading', { name: 'vivaldi' })).toBeInTheDocument()
    expect(await screen.findByText(/background helper has to be running/)).toBeInTheDocument()
    expect(screen.queryByText(/Downloading/)).not.toBeInTheDocument()
    expect(screen.queryByText('No data is moving right now.')).not.toBeInTheDocument()
  })

  it('still lists connections when the speeds cannot be loaded', async () => {
    server.use(http.get(api('/api/v1/traffic'), () => problem(500, 'No speeds today.')))
    renderWithProviders(<ActivityList />)

    expect(await screen.findByRole('heading', { name: 'vivaldi' })).toBeInTheDocument()
    expect(screen.queryByText('No speeds today.')).not.toBeInTheDocument()
  })

  it('shows an empty state when nothing is connected', async () => {
    fake.connections = []
    renderWithProviders(<ActivityList />)
    expect(await screen.findByText('Nothing is using the network right now')).toBeInTheDocument()
  })

  it('shows an error when the service does not answer', async () => {
    server.use(http.get(api('/api/v1/connections'), () => problem(500, 'SpiderRed hit a problem.')))
    renderWithProviders(<ActivityList />)
    expect(await screen.findByText('SpiderRed hit a problem.')).toBeInTheDocument()
  })
})

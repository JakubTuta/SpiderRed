import { screen } from '@testing-library/react'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, fake, problem } from '@/test/handlers'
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

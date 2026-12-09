import { screen } from '@testing-library/react'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, connectedNetwork, problem } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { HomeTrafficCard } from './home-traffic-card'

describe('HomeTrafficCard', () => {
  it('says it is loading while the settings are not here yet', () => {
    renderWithProviders(<HomeTrafficCard network={connectedNetwork} />)

    expect(screen.getByRole('status', { name: 'Loading' })).toBeInTheDocument()
  })

  it('says so when the settings could not be loaded, and can try again', async () => {
    server.use(
      http.get(api('/api/v1/settings'), () => problem(500, 'The settings are not available.')),
    )
    renderWithProviders(<HomeTrafficCard network={connectedNetwork} />)

    expect(await screen.findByText('The settings are not available.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })
})

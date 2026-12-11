import { screen, within } from '@testing-library/react'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { LinkQuality } from '@/api/generated/LinkQuality'
import { api, fake, problem } from '@/test/handlers'
import { renderApp, renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { QualityCard } from './quality-card'

function link(overrides: Partial<LinkQuality> = {}): LinkQuality {
  return {
    address: '192.168.1.1',
    level: 'good',
    silent: false,
    samples: 20,
    lossPercent: 0,
    averageMs: 2,
    slowestMs: 3,
    jitterMs: 0.5,
    recentMs: [2, 2, 3, 2],
    ...overrides,
  }
}

describe('QualityCard', () => {
  it('says it is loading while the answer is not here yet', () => {
    renderWithProviders(<QualityCard />)

    expect(screen.getByRole('status', { name: 'Loading' })).toBeInTheDocument()
  })

  it('says so when the answer could not be loaded, and can try again', async () => {
    server.use(http.get(api('/api/v1/quality'), () => problem(500, 'The check is not available.')))
    renderWithProviders(<QualityCard />)

    expect(await screen.findByText('The check is not available.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })

  it('says what it means first, and then how each way is doing', async () => {
    fake.quality = {
      enabled: true,
      home: link(),
      internet: link({
        address: '1.1.1.1',
        level: 'poor',
        averageMs: 150,
        lossPercent: 3.5,
        recentMs: [150, null, 150],
      }),
      summary: 'Your home network is fine. The slowness is beyond your router.',
      everySeconds: 5,
    }
    renderWithProviders(<QualityCard />)

    expect(
      await screen.findByText('Your home network is fine. The slowness is beyond your router.'),
    ).toBeInTheDocument()
    const rows = screen.getAllByRole('listitem')
    expect(rows[0]).toHaveTextContent('Your router: Good · answers in 2 ms · 0 % lost')
    expect(rows[1]).toHaveTextContent(
      'The internet (name server): Poor · answers in 150 ms · 3.5 % lost',
    )
  })

  it('leaves out the internet when this PC asks its router for names', async () => {
    fake.quality = {
      enabled: true,
      home: link(),
      internet: null,
      summary: 'Your home network is working well.',
      everySeconds: 5,
    }
    renderWithProviders(<QualityCard />)

    await screen.findByText('Your home network is working well.')
    expect(screen.getAllByRole('listitem')).toHaveLength(1)
  })

  it('says an address that ignores pings is not the connection’s fault', async () => {
    fake.quality = {
      enabled: true,
      home: link(),
      internet: link({
        level: null,
        silent: true,
        averageMs: null,
        lossPercent: 100,
        recentMs: [null, null],
      }),
      summary: 'Your home network is working well.',
      everySeconds: 5,
    }
    renderWithProviders(<QualityCard />)

    expect(await screen.findByText('Does not answer pings')).toBeInTheDocument()
    expect(screen.getByText('· 100 % lost')).toBeInTheDocument()
  })

  it('says it is switched off and links to Settings', async () => {
    fake.quality = {
      enabled: false,
      home: null,
      internet: null,
      summary: 'The connection check is switched off.',
      everySeconds: 5,
    }
    await renderApp('/speed')

    expect(await screen.findByText(/The connection check is switched off/)).toBeInTheDocument()
    const card = within(screen.getByRole('region', { name: 'Connection quality' }))
    expect(card.getByRole('link', { name: 'Settings' })).toHaveAttribute('href', '/settings')
  })

  it('shows the card on the Speed and quality page', async () => {
    await renderApp('/speed')

    expect(await screen.findByRole('region', { name: 'Connection quality' })).toBeInTheDocument()
  })
})

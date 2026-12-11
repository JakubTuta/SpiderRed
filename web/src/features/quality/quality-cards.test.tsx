import { screen, within } from '@testing-library/react'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { LinkQuality } from '@/api/generated/LinkQuality'
import { api, fake, problem } from '@/test/handlers'
import { renderApp, renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { QualityCards } from './quality-cards'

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

describe('QualityCards', () => {
  it('says it is loading while the answer is not here yet', () => {
    renderWithProviders(<QualityCards />)

    expect(screen.getByRole('status', { name: 'Loading' })).toBeInTheDocument()
  })

  it('says so when the answer could not be loaded, and can try again', async () => {
    server.use(http.get(api('/api/v1/quality'), () => problem(500, 'The check is not available.')))
    renderWithProviders(<QualityCards />)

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
    renderWithProviders(<QualityCards />)

    expect(
      await screen.findByText('Your home network is fine. The slowness is beyond your router.'),
    ).toBeInTheDocument()
    const home = within(screen.getByRole('group', { name: 'Inside your home' }))
    expect(home.getByText('Good')).toBeInTheDocument()
    expect(home.getByText('Your router · 192.168.1.1')).toBeInTheDocument()
    expect(home.getByText('0 %')).toBeInTheDocument()
    expect(home.getByText('2 ms')).toBeInTheDocument()
    const internet = within(screen.getByRole('group', { name: 'Out to the internet' }))
    expect(internet.getByText('Poor')).toBeInTheDocument()
    expect(internet.getByText('Name server this PC uses · 1.1.1.1')).toBeInTheDocument()
    expect(internet.getByText('3.5 %')).toBeInTheDocument()
    expect(internet.getByText('150 ms')).toBeInTheDocument()
    expect(internet.getByRole('img', { name: /3 pings, 1 with no answer/ })).toBeInTheDocument()
  })

  it('leaves out the internet when this PC asks its router for names', async () => {
    fake.quality = {
      enabled: true,
      home: link(),
      internet: null,
      summary: 'Your home network is working well.',
      everySeconds: 5,
    }
    renderWithProviders(<QualityCards />)

    await screen.findByText('Your home network is working well.')
    const internet = within(screen.getByRole('group', { name: 'Out to the internet' }))
    expect(internet.getByText(/asks your router for names/)).toBeInTheDocument()
    expect(internet.queryByText('Good')).not.toBeInTheDocument()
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
    renderWithProviders(<QualityCards />)

    expect(await screen.findByText('Does not answer pings')).toBeInTheDocument()
    expect(screen.getByText(/That is not the connection.s fault/)).toBeInTheDocument()
    expect(screen.getByText('100 %')).toBeInTheDocument()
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

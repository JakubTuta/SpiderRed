import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { LivePoint } from '@/api/generated/LivePoint'
import { connectEvents } from '@/api/events'
import { api, connectedNetwork, emitEvent, eventStream, fake, problem } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { LiveSpeedCard } from './live-speed-card'

function point(second: number, thisPc: [number, number], wholeHome?: [number, number]): LivePoint {
  const at = `2026-12-10T10:00:${String(second).padStart(2, '0')}Z`
  return {
    at,
    thisPc: { downloadBytesPerSec: thisPc[0], uploadBytesPerSec: thisPc[1] },
    wholeHome: wholeHome
      ? { downloadBytesPerSec: wholeHome[0], uploadBytesPerSec: wholeHome[1] }
      : null,
  }
}

function render() {
  return renderWithProviders(<LiveSpeedCard network={connectedNetwork} />)
}

describe('LiveSpeedCard', () => {
  it('says it is loading while the points are not here yet', () => {
    render()

    expect(screen.getByRole('status', { name: 'Loading' })).toBeInTheDocument()
  })

  it('says so when the points could not be loaded, and can try again', async () => {
    server.use(http.get(api('/api/v1/live'), () => problem(500, 'The speed is not available.')))
    render()

    expect(await screen.findByText('The speed is not available.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })

  it('says it is measuring before the first two readings are in', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: false }
    render()

    expect(
      await screen.findByText(/Measuring… The first speed shows in a few seconds/),
    ).toBeVisible()
  })

  it('shows how fast this PC moves data now, and what the last minutes were', async () => {
    fake.live = {
      intervalMs: 2000,
      points: [point(0, [500_000, 20_000]), point(2, [2_300_000, 120_000])],
    }
    render()

    expect(await screen.findByRole('group', { name: 'Download 2.3 MB/s' })).toBeInTheDocument()
    expect(screen.getByRole('group', { name: 'Upload 120 KB/s' })).toBeInTheDocument()
    expect(
      screen.getByText(
        'In the last under a minute, This PC downloaded at most 2.3 MB/s and uploaded at most 120 KB/s.',
      ),
    ).toBeInTheDocument()
  })

  it('is called traffic, and says it is not the top speed that the speed test measures', async () => {
    fake.live = {
      intervalMs: 2000,
      points: [point(0, [500_000, 20_000]), point(2, [800_000, 21_000])],
    }
    render()

    expect(await screen.findByRole('region', { name: 'Traffic right now' })).toBeInTheDocument()
    expect(
      await screen.findByText(/What is moving now, not your top speed\. Read from this PC/),
    ).toBeInTheDocument()
    expect(screen.queryByText('Speed right now')).not.toBeInTheDocument()
  })

  it('starts with the whole home when the router shares its counts, and can switch to this PC', async () => {
    const user = userEvent.setup()
    fake.live = {
      intervalMs: 2000,
      points: [
        point(0, [1_000, 100], [8_000_000, 400_000]),
        point(2, [2_000, 200], [9_000_000, 500_000]),
      ],
    }
    render()

    expect(await screen.findByRole('group', { name: 'Download 9.0 MB/s' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Whole home' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )

    await user.click(screen.getByRole('button', { name: 'This PC' }))

    expect(screen.getByRole('group', { name: 'Download 2.0 KB/s' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'This PC' })).toHaveAttribute('aria-pressed', 'true')
  })

  it('keeps the choice when the same button is pressed again', async () => {
    const user = userEvent.setup()
    render()
    await screen.findByRole('button', { name: 'This PC' })

    await user.click(screen.getByRole('button', { name: 'This PC' }))

    expect(screen.getByRole('button', { name: 'This PC' })).toHaveAttribute('aria-pressed', 'true')
  })

  it('asks the person to turn on searching before showing the whole home', async () => {
    const user = userEvent.setup()
    fake.settings = { ...fake.settings, discoveryEnabled: false }
    render()

    await user.click(await screen.findByRole('button', { name: 'Whole home' }))

    expect(await screen.findByText(/on the Devices page to see this/)).toBeInTheDocument()
  })

  it('says it is asking the router before it knows whether it shares', async () => {
    const user = userEvent.setup()
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    render()

    await user.click(await screen.findByRole('button', { name: 'Whole home' }))

    expect(await screen.findByText('Asking your router…')).toBeInTheDocument()
  })

  it('says calmly when the router does not share its counters', async () => {
    const user = userEvent.setup()
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    renderWithProviders(
      <LiveSpeedCard network={{ ...connectedNetwork, routerSharesTraffic: false }} />,
    )

    await user.click(await screen.findByRole('button', { name: 'Whole home' }))

    expect(
      await screen.findByText(
        'Your router does not share this. That is common, and nothing is wrong.',
      ),
    ).toBeInTheDocument()
  })

  it('says it is measuring while the router has not given the first speed yet', async () => {
    const user = userEvent.setup()
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    renderWithProviders(
      <LiveSpeedCard network={{ ...connectedNetwork, routerSharesTraffic: true }} />,
    )

    await user.click(await screen.findByRole('button', { name: 'Whole home' }))

    expect(await screen.findByText('Measuring…')).toBeInTheDocument()
  })

  it('adds each point that arrives on the event stream', async () => {
    const client = renderWithProviders(<LiveSpeedCard network={connectedNetwork} />).client
    fake.live = { intervalMs: 2000, points: [point(0, [1_000, 100]), point(2, [1_500, 100])] }
    await screen.findByRole('group', { name: 'Download 1.5 KB/s' })
    const stop = connectEvents(client, { shortestMs: 5, longestMs: 20 })
    try {
      await waitFor(() => {
        expect(eventStream.controllers).toHaveLength(1)
      })

      emitEvent('live.changed', JSON.stringify(point(4, [4_200_000, 90_000])))

      expect(await screen.findByRole('group', { name: 'Download 4.2 MB/s' })).toBeInTheDocument()
      expect(screen.getByRole('group', { name: 'Upload 90.0 KB/s' })).toBeInTheDocument()
    } finally {
      stop()
    }
  })
})

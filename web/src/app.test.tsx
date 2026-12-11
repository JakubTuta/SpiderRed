import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, eventStream, emitEvent, endEventStreams, fake, problem } from '@/test/handlers'
import { server } from '@/test/server'
import { renderApp } from '@/test/render'

/**
 * The Past view's code loads the first time it opens. In a full test run, with
 * every test file competing for the CPU, that can take longer than the default second, and the
 * tests that open it longer than the default five seconds.
 */
const SLOW_CHUNK = { timeout: 20_000 }

describe('the app', () => {
  it(
    'opens on Home and moves between pages with the menu',
    async () => {
      const user = userEvent.setup()
      await renderApp('/')

      expect(
        await screen.findByRole('heading', { level: 1, name: 'All calm at home.' }),
      ).toBeInTheDocument()
      expect(screen.getByRole('link', { name: 'Home' })).toHaveAttribute('aria-current', 'page')

      await user.click(screen.getByRole('link', { name: 'Devices' }))
      expect(await screen.findByRole('heading', { name: 'Devices' })).toBeInTheDocument()

      await user.click(screen.getByRole('link', { name: 'Programs' }))
      expect(
        await screen.findByRole('heading', { name: 'Programs on this PC', level: 1 }),
      ).toBeInTheDocument()
      expect(screen.getByRole('link', { name: 'Programs' })).toHaveAttribute('aria-current', 'page')

      await user.click(screen.getByRole('link', { name: 'The past' }))
      expect(await screen.findByRole('button', { name: 'Day' }, SLOW_CHUNK)).toHaveAttribute(
        'aria-pressed',
        'true',
      )
      expect(screen.getByRole('link', { name: 'The past' })).toHaveAttribute('aria-current', 'page')

      await user.click(screen.getByRole('link', { name: 'Speed and quality' }))
      expect(await screen.findByRole('heading', { name: 'Speed and quality' })).toBeInTheDocument()

      await user.click(screen.getByRole('link', { name: 'Blocking' }))
      expect(await screen.findByRole('heading', { level: 1, name: 'Blocking' })).toBeInTheDocument()

      await user.click(screen.getByRole('link', { name: 'Settings' }))
      expect(await screen.findByRole('heading', { name: 'Settings' })).toBeInTheDocument()

      await user.click(screen.getByRole('link', { name: 'Learn' }))
      expect(await screen.findByRole('heading', { level: 1, name: 'Learn' })).toBeInTheDocument()
      expect(screen.getByRole('link', { name: 'Learn' })).toHaveAttribute('aria-current', 'page')
    },
    SLOW_CHUNK.timeout,
  )

  it('keeps the menu when the settings cannot be read', async () => {
    server.use(http.get(api('/api/v1/settings'), () => problem(500, 'Something went wrong.')))
    await renderApp('/')

    expect(
      await screen.findByRole('heading', { level: 1, name: 'All calm at home.' }),
    ).toBeInTheDocument()
    for (const name of [
      'Home',
      'Devices',
      'Programs',
      'Speed and quality',
      'Live feed',
      'The past',
      'Blocking',
      'Learn',
      'Settings',
    ]) {
      expect(screen.getByRole('link', { name })).toBeInTheDocument()
    }
  })

  it('sends the old addresses to the pages that took over', async () => {
    await renderApp('/activity')
    expect(
      await screen.findByRole('heading', { name: 'Programs on this PC', level: 1 }),
    ).toBeInTheDocument()
  })

  it('sends /protection and /lookups to Blocking', async () => {
    const { unmount } = await renderApp('/protection')
    expect(await screen.findByRole('heading', { level: 1, name: 'Blocking' })).toBeInTheDocument()
    unmount()

    await renderApp('/lookups')
    expect(await screen.findByRole('heading', { level: 1, name: 'Blocking' })).toBeInTheDocument()
  })

  it('keeps the range when it sends /history to the Past view', async () => {
    await renderApp('/history?range=week')
    expect(await screen.findByRole('button', { name: 'Week' }, SLOW_CHUNK)).toHaveAttribute(
      'aria-pressed',
      'true',
    )
  })

  it('shows a rule that was made somewhere else when the server announces it', async () => {
    await renderApp('/blocking')
    await screen.findByRole('heading', { name: 'Blocking is on' })
    await waitFor(() => {
      expect(eventStream.controllers).toHaveLength(1)
    })

    fake.rules.rules = [
      {
        id: 9,
        subject: { kind: 'program', program: 'chrome' },
        action: 'block',
        mode: 'enforce',
        timing: { kind: 'always' },
        enabled: true,
        inEffect: true,
        createdAt: '2026-12-03T10:00:00Z',
        blockedLookups: 0,
        wouldBlockLookups: 0,
      },
    ]
    emitEvent('blocking.changed')

    expect(
      await screen.findByRole('heading', { name: 'Stop chrome from using the network' }),
    ).toBeInTheDocument()
  })

  it('opens Learn at the word that the old Help address names', async () => {
    await renderApp('/help#word-cdn')
    const heading = await screen.findByRole('heading', { name: 'Delivery network (CDN)' })
    await waitFor(() => {
      expect(heading).toHaveFocus()
    })
  })

  it(
    'reads the range of the history from the address and writes it back',
    async () => {
      const user = userEvent.setup()
      const { client } = await renderApp('/usage/past?range=week')
      expect(await screen.findByRole('button', { name: 'Week' }, SLOW_CHUNK)).toHaveAttribute(
        'aria-pressed',
        'true',
      )

      await user.click(screen.getByRole('button', { name: 'Month' }))
      await waitFor(() => {
        expect(screen.getByRole('button', { name: 'Month' })).toHaveAttribute(
          'aria-pressed',
          'true',
        )
      }, SLOW_CHUNK)
      expect(fake.history.requestedRanges).toContain('month')
      expect(client.getQueryData(['history', 'usage', 'month'])).toBeDefined()
    },
    SLOW_CHUNK.timeout,
  )

  it('shows a day of history when the address asks for a range that does not exist', async () => {
    await renderApp('/usage/past?range=decade')
    expect(await screen.findByRole('button', { name: 'Day' }, SLOW_CHUNK)).toHaveAttribute(
      'aria-pressed',
      'true',
    )
  })

  it('listens for live updates while open', async () => {
    await renderApp('/devices')
    await waitFor(() => {
      expect(eventStream.authorizations).toEqual(['Bearer test-token'])
    })
  })

  it('refetches the device list when the server announces a change', async () => {
    await renderApp('/devices')
    await screen.findByRole('button', { name: 'This PC, computer, online' })
    await waitFor(() => {
      expect(eventStream.controllers).toHaveLength(1)
    })

    fake.devices = fake.devices.map((d) => (d.id === 3 ? { ...d, name: 'Fresh name' } : d))
    emitEvent('devices.changed')

    expect(
      await screen.findByRole('button', { name: 'Fresh name, device, away' }),
    ).toBeInTheDocument()
  })

  it('shows a friendly page for unknown addresses', async () => {
    await renderApp('/nowhere')
    expect(await screen.findByText('We could not find that page')).toBeInTheDocument()
  })

  it('says live updates are paused while the event stream is down, then goes quiet', async () => {
    await renderApp('/')
    await waitFor(() => {
      expect(eventStream.controllers).toHaveLength(1)
    })
    expect(screen.queryByText('Reconnecting…')).not.toBeInTheDocument()

    endEventStreams()

    expect(await screen.findByText('Reconnecting…')).toBeInTheDocument()
    await waitFor(
      () => {
        expect(screen.queryByText('Reconnecting…')).not.toBeInTheDocument()
      },
      { timeout: 4000 },
    )
  })
})

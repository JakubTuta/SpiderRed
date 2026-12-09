import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, eventStream, emitEvent, endEventStreams, fake, problem } from '@/test/handlers'
import { server } from '@/test/server'
import { renderApp } from '@/test/render'

/**
 * The History page loads the chart library the first time it opens. In a full test run, with
 * every test file competing for the CPU, that can take longer than the default second, and the
 * tests that open it longer than the default five seconds.
 */
const SLOW_CHUNK = { timeout: 20_000 }

describe('the app', () => {
  it(
    'opens on the overview and moves between pages with the menu',
    async () => {
      const user = userEvent.setup()
      await renderApp('/')

      expect(await screen.findByRole('heading', { name: 'Your network' })).toBeInTheDocument()
      expect(screen.getByRole('link', { name: 'Overview' })).toHaveAttribute('aria-current', 'page')

      await user.click(screen.getByRole('link', { name: 'Devices' }))
      expect(await screen.findByRole('heading', { name: 'Devices' })).toBeInTheDocument()

      await user.click(screen.getByRole('link', { name: 'Activity' }))
      expect(
        await screen.findByRole('heading', { name: 'Programs using the network now' }),
      ).toBeInTheDocument()

      await user.click(screen.getByRole('link', { name: 'History' }))
      expect(
        await screen.findByRole('heading', { name: 'History' }, SLOW_CHUNK),
      ).toBeInTheDocument()
      expect(screen.getByRole('link', { name: 'History' })).toHaveAttribute('aria-current', 'page')

      await user.click(screen.getByRole('link', { name: 'Settings' }))
      expect(await screen.findByRole('heading', { name: 'Settings' })).toBeInTheDocument()

      await user.click(screen.getByRole('link', { name: 'Help' }))
      expect(await screen.findByRole('heading', { name: 'Help' })).toBeInTheDocument()
      expect(screen.getByRole('link', { name: 'Help' })).toHaveAttribute('aria-current', 'page')
    },
    SLOW_CHUNK.timeout,
  )

  it('shows the name lookups page in the menu only while the home name server is on', async () => {
    const user = userEvent.setup()
    await renderApp('/')
    await screen.findByRole('heading', { name: 'Your network' })
    expect(screen.queryByRole('link', { name: 'Lookups' })).not.toBeInTheDocument()

    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = { ...fake.lookups.status, state: 'running', answering: true }
    await user.click(screen.getByRole('link', { name: 'Settings' }))
    // The settings are read again when the page opens.
    await screen.findByRole('heading', { name: 'Settings' })
    await user.click(await screen.findByRole('link', { name: 'Lookups' }))

    expect(await screen.findByRole('heading', { name: 'Name lookups' })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Lookups' })).toHaveAttribute('aria-current', 'page')
  })

  it('keeps the menu and leaves out Lookups when the settings cannot be read', async () => {
    server.use(http.get(api('/api/v1/settings'), () => problem(500, 'Something went wrong.')))
    await renderApp('/')

    expect(await screen.findByRole('heading', { name: 'Your network' })).toBeInTheDocument()
    for (const name of [
      'Overview',
      'Devices',
      'Activity',
      'History',
      'Blocking',
      'Settings',
      'Help',
    ]) {
      expect(screen.getByRole('link', { name })).toBeInTheDocument()
    }
    expect(screen.queryByRole('link', { name: 'Lookups' })).not.toBeInTheDocument()
  })

  it('opens the Blocking page from the menu', async () => {
    const user = userEvent.setup()
    await renderApp('/')
    await screen.findByRole('heading', { name: 'Your network' })

    await user.click(screen.getByRole('link', { name: 'Blocking' }))

    expect(await screen.findByRole('heading', { name: 'Blocking' })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Blocking' })).toHaveAttribute('aria-current', 'page')
  })

  it('shows a rule that was made somewhere else when the server announces it', async () => {
    await renderApp('/blocking')
    await screen.findByText('Blocking is on. Nothing is blocked right now.')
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

    expect(await screen.findByRole('heading', { name: 'chrome' })).toBeInTheDocument()
  })

  it('opens Help at the word that the address names', async () => {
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
      const { client } = await renderApp('/history?range=week')
      expect(await screen.findByRole('radio', { name: 'Week' }, SLOW_CHUNK)).toBeChecked()

      await user.click(screen.getByRole('radio', { name: 'Month' }))
      await waitFor(() => {
        expect(screen.getByRole('radio', { name: 'Month' })).toBeChecked()
      }, SLOW_CHUNK)
      expect(fake.history.requestedRanges).toContain('month')
      expect(client.getQueryData(['history', 'usage', 'month'])).toBeDefined()
    },
    SLOW_CHUNK.timeout,
  )

  it('shows a day of history when the address asks for a range that does not exist', async () => {
    await renderApp('/history?range=decade')
    expect(await screen.findByRole('radio', { name: 'Day' }, SLOW_CHUNK)).toBeChecked()
  })

  it('listens for live updates while open', async () => {
    await renderApp('/devices')
    await waitFor(() => {
      expect(eventStream.authorizations).toEqual(['Bearer test-token'])
    })
  })

  it('refetches the device list when the server announces a change', async () => {
    await renderApp('/devices')
    await screen.findByRole('heading', { name: 'This PC' })
    await waitFor(() => {
      expect(eventStream.controllers).toHaveLength(1)
    })

    fake.devices = fake.devices.map((d) => (d.id === 3 ? { ...d, name: 'Fresh name' } : d))
    emitEvent('devices.changed')

    expect(await screen.findByRole('heading', { name: 'Fresh name' })).toBeInTheDocument()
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
    expect(screen.queryByText('Live updates paused. Reconnecting…')).not.toBeInTheDocument()

    endEventStreams()

    expect(await screen.findByText('Live updates paused. Reconnecting…')).toBeInTheDocument()
    await waitFor(
      () => {
        expect(screen.queryByText('Live updates paused. Reconnecting…')).not.toBeInTheDocument()
      },
      { timeout: 4000 },
    )
  })
})

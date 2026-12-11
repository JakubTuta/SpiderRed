import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { FeedEntry } from '@/api/generated/FeedEntry'
import { emitEvent, api, fake, problem } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

function line(id: number, patch: Partial<FeedEntry> = {}): FeedEntry {
  return {
    id,
    at: '2026-12-10T10:00:00Z',
    kind: 'connection',
    who: 'chrome',
    text: `chrome connected to site-${id}.example.`,
    program: 'chrome',
    website: `site-${id}.example`,
    address: '93.184.216.34',
    port: 443,
    service: 'secure web pages',
    bytes: null,
    ...patch,
  }
}

function setFeed(items: FeedEntry[]) {
  fake.feed = { ...fake.feed, items, latestId: items.at(-1)?.id ?? 0 }
}

/** The lines of the feed, not the links of the menu. */
function lines(): HTMLElement[] {
  return within(screen.getByRole('list', { name: 'Lines of the live feed' })).getAllByRole(
    'listitem',
  )
}

async function findLines(): Promise<HTMLElement[]> {
  await screen.findByRole('list', { name: 'Lines of the live feed' })
  return lines()
}

describe('FeedPage', () => {
  it('says nothing has happened yet', async () => {
    await renderApp('/live')

    expect(await screen.findByText('Nothing has happened yet')).toBeInTheDocument()
  })

  it('lists the newest line first, with its time and what kind of line it is', async () => {
    setFeed([
      line(1, { text: 'chrome looked up old.example.', kind: 'lookup' }),
      line(2, { text: 'chrome connected to new.example.' }),
    ])
    await renderApp('/live')

    const rows = await findLines()
    expect(rows).toHaveLength(2)
    expect(rows[0]).toHaveTextContent('chrome connected to new.example.')
    expect(rows[0]).toHaveTextContent('Connection')
    expect(rows[1]).toHaveTextContent('Lookup')
    expect(screen.getAllByText(/^\d\d:\d\d:\d\d$/)).toHaveLength(2)
  })

  it('shows the address and the port in the details of a line', async () => {
    const user = userEvent.setup()
    setFeed([line(1)])
    await renderApp('/live')

    await user.click(await screen.findByText('Details'))

    expect(screen.getByText('Other side')).toBeInTheDocument()
    expect(screen.getByText('93.184.216.34')).toBeVisible()
    expect(screen.getByText('443')).toBeVisible()
    expect(screen.getByText('secure web pages')).toBeVisible()
  })

  it('has no details for a device that joined', async () => {
    setFeed([
      line(1, {
        kind: 'device',
        text: 'Anna’s phone joined the network.',
        program: null,
        website: null,
        address: null,
        port: null,
        service: null,
      }),
    ])
    await renderApp('/live')

    expect(await screen.findByText('Anna’s phone joined the network.')).toBeInTheDocument()
    expect(screen.queryByText('Details')).not.toBeInTheDocument()
  })

  it('says what a program is, from the words that came with the lines', async () => {
    const user = userEvent.setup()
    setFeed([line(1)])
    fake.feed.about = {
      programs: {
        chrome: {
          title: 'Google Chrome',
          explanation: 'A web browser.',
          madeBy: 'Google',
          category: 'browser',
          source: 'directory',
        },
      },
      websites: {},
    }
    await renderApp('/live')

    await user.click(await screen.findByRole('button', { name: 'What is Google Chrome?' }))

    expect(await screen.findByText('A web browser.')).toBeInTheDocument()
  })

  it('shows one kind of line when asked', async () => {
    const user = userEvent.setup()
    setFeed([
      line(1, { kind: 'lookup', text: 'chrome looked up a.example.' }),
      line(2, { kind: 'blocked', text: 'ads.example was blocked for Anna’s phone.' }),
    ])
    await renderApp('/live')
    await findLines()

    await user.click(screen.getByRole('radio', { name: 'Blocked' }))

    const rows = lines()
    expect(rows).toHaveLength(1)
    expect(rows[0]).toHaveTextContent('ads.example was blocked for Anna’s phone.')
  })

  it('finds lines with the search box, and says when none match', async () => {
    const user = userEvent.setup()
    setFeed([line(1), line(2)])
    await renderApp('/live')
    await findLines()

    await user.type(screen.getByRole('searchbox', { name: 'Search the live feed' }), 'site-2')
    expect(lines()).toHaveLength(1)

    await user.type(screen.getByRole('searchbox', { name: 'Search the live feed' }), 'x')
    expect(await screen.findByText('No line matches')).toBeInTheDocument()
  })

  it('takes new lines in by itself when the backend says there are some', async () => {
    setFeed([line(1)])
    await renderApp('/live')
    await findLines()

    setFeed([line(1), line(2)])
    act(() => {
      emitEvent('feed.changed')
    })

    await waitFor(() => {
      expect(lines()).toHaveLength(2)
    })
  })

  it('stops following the feed when paused, and says how many lines are waiting', async () => {
    const user = userEvent.setup()
    setFeed([line(1)])
    await renderApp('/live')
    await findLines()

    await user.click(screen.getByRole('button', { name: 'Pause' }))
    setFeed([line(1), line(2), line(3)])
    act(() => {
      emitEvent('feed.changed')
    })

    expect(await screen.findByText('Paused. 2 new lines are waiting.')).toBeInTheDocument()
    expect(lines()).toHaveLength(1)

    await user.click(screen.getByRole('button', { name: 'Resume' }))
    expect(lines()).toHaveLength(3)
    expect(screen.queryByText(/Paused\./)).not.toBeInTheDocument()
  })

  it('says nothing new when paused and nothing came', async () => {
    const user = userEvent.setup()
    setFeed([line(1)])
    await renderApp('/live')
    await findLines()

    await user.click(screen.getByRole('button', { name: 'Pause' }))

    expect(screen.getByText('Paused. Nothing new has happened since.')).toBeInTheDocument()
  })

  it('says it could not load the lines, and tries again when asked', async () => {
    const user = userEvent.setup()
    server.use(http.get(api('/api/v1/feed'), () => problem(500, 'The backend is not answering.')))
    await renderApp('/live')

    expect(await screen.findByText('We could not load this')).toBeInTheDocument()

    server.resetHandlers()
    await user.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByText('Nothing has happened yet')).toBeInTheDocument()
  })

  it('is one of the pages of the main menu', async () => {
    const user = userEvent.setup()
    await renderApp('/')

    await user.click(await screen.findByRole('link', { name: 'Live feed' }))

    expect(await screen.findByRole('heading', { name: 'Live' })).toBeInTheDocument()
  })
})

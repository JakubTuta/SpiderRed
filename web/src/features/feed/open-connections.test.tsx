import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { OpenConnection } from '@/api/generated/OpenConnection'
import { api, emitEvent, fake, problem } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

function row(patch: Partial<OpenConnection> = {}): OpenConnection {
  return {
    program: 'chrome',
    remoteKind: 'website',
    remoteName: 'example.com',
    address: '93.184.216.34',
    port: 443,
    service: 'secure web pages',
    connections: 1,
    openedAt: new Date(Date.now() - 12 * 60_000).toISOString(),
    openedBeforeStart: false,
    receivedBytes: 3_200_000,
    sentBytes: 120_000,
    ...patch,
  }
}

function setOpen(items: OpenConnection[], usageMeasured = true) {
  fake.openConnections = { ...fake.openConnections, items, usageMeasured }
}

async function table() {
  return await screen.findByRole('table', { name: 'Open connections' })
}

describe('Open now', () => {
  it('says nothing is connected when nothing is open', async () => {
    await renderApp('/live')

    expect(await screen.findByText('Nothing is connected right now')).toBeInTheDocument()
  })

  it('lists each program and place with when it opened, how long and what it moved', async () => {
    setOpen([row({ connections: 3 })])
    await renderApp('/live')

    const open = within(await table())
    const cells = open.getAllByRole('row')[1]
    expect(cells).toBeDefined()
    expect(open.getByRole('rowheader', { name: /chrome/ })).toBeInTheDocument()
    expect(open.getByText('3 connections')).toBeInTheDocument()
    expect(open.getByText('example.com')).toBeInTheDocument()
    expect(open.getByText('93.184.216.34 : 443 · secure web pages')).toBeInTheDocument()
    expect(open.getByText('12 minutes')).toBeInTheDocument()
    expect(open.getByLabelText('3.2 MB down, 120 KB up')).toBeInTheDocument()
  })

  it('shows the address and says the name is unknown for a place with no name', async () => {
    setOpen([row({ remoteKind: 'internet', remoteName: 'Internet', address: '142.250.1.1' })])
    await renderApp('/live')

    const open = within(await table())
    expect(open.getByText('142.250.1.1')).toBeInTheDocument()
    expect(open.getByText('Port 443 · secure web pages · name unknown')).toBeInTheDocument()
  })

  it('says "Before" and "At least" for a connection that was open when SpiderRed started', async () => {
    setOpen([row({ openedBeforeStart: true })])
    await renderApp('/live')

    const open = within(await table())
    expect(open.getByText(/^Before \d\d:\d\d:\d\d$/)).toBeInTheDocument()
    expect(open.getByText('At least 12 minutes')).toBeInTheDocument()
  })

  it('says data per program needs the helper, and shows no numbers, when it is not measured', async () => {
    setOpen([row({ receivedBytes: null, sentBytes: null })], false)
    await renderApp('/live')

    const open = within(await table())
    expect(open.getByLabelText('Not measured')).toBeInTheDocument()
    expect(screen.getByText(/Data per program needs the background helper/)).toBeInTheDocument()
  })

  it('finds a row by program, website or address', async () => {
    const user = userEvent.setup()
    setOpen([
      row(),
      row({ program: 'onedrive', remoteName: 'files.example.net', address: '20.1.1.1' }),
    ])
    await renderApp('/live')
    await table()

    await user.type(screen.getByRole('searchbox', { name: 'Search open connections' }), 'onedrive')

    const open = within(await table())
    expect(open.getByRole('rowheader', { name: /onedrive/ })).toBeInTheDocument()
    expect(open.queryByRole('rowheader', { name: /chrome/ })).not.toBeInTheDocument()

    await user.clear(screen.getByRole('searchbox', { name: 'Search open connections' }))
    await user.type(screen.getByRole('searchbox', { name: 'Search open connections' }), 'zzz')
    expect(await screen.findByText('No open connection matches')).toBeInTheDocument()
  })

  it('shows twelve rows and the rest when the person asks', async () => {
    const user = userEvent.setup()
    setOpen(
      Array.from({ length: 15 }, (_, n) =>
        row({ program: `program-${String(n).padStart(2, '0')}`, address: `10.0.0.${String(n)}` }),
      ),
    )
    await renderApp('/live')

    const open = within(await table())
    // The header row, and twelve rows of programs.
    expect(open.getAllByRole('row')).toHaveLength(13)
    await user.click(screen.getByRole('button', { name: 'Show all 15' }))
    expect(within(await table()).getAllByRole('row')).toHaveLength(16)
  })

  it('says why some websites have no name, when a program looks names up in its own way', async () => {
    setOpen(
      [1, 2, 3].map((n) =>
        row({
          program: 'vivaldi',
          remoteKind: 'internet',
          remoteName: 'Internet',
          address: `1.2.3.${String(n)}`,
        }),
      ),
    )
    await renderApp('/live')

    expect(await screen.findByText('Some websites have no name here')).toBeInTheDocument()
    expect(screen.getByText(/vivaldi looks up website names in its own way/)).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Why is that?' })).toHaveAttribute(
      'href',
      '/learn#question-no-website-name',
    )
  })

  it('says nothing about names when every new connection has one', async () => {
    setOpen([row(), row({ address: '93.184.216.35', remoteName: 'static.example.com' })])
    await renderApp('/live')
    await table()

    expect(screen.queryByText('Some websites have no name here')).not.toBeInTheDocument()
  })

  it('follows the connections as they open and close, with the next event', async () => {
    setOpen([row()])
    await renderApp('/live')
    expect(within(await table()).getByText('example.com')).toBeInTheDocument()

    setOpen([row({ remoteName: 'later.example.org', address: '10.1.1.1' })])
    act(() => {
      emitEvent('feed.changed')
    })

    expect(await screen.findByText('later.example.org')).toBeInTheDocument()
    expect(screen.queryByText('example.com')).not.toBeInTheDocument()
  })

  it('stops the rows while the page is paused, and goes on when it is resumed', async () => {
    const user = userEvent.setup()
    setOpen([row()])
    await renderApp('/live')
    expect(within(await table()).getByText('example.com')).toBeInTheDocument()

    await user.click(await screen.findByRole('button', { name: 'Pause' }))
    setOpen([row({ remoteName: 'later.example.org', address: '10.1.1.1' })])
    act(() => {
      emitEvent('feed.changed')
    })
    // Give the new answer time to arrive; the rows must not move meanwhile.
    await waitFor(() => {
      expect(fake.openConnections.items[0]?.remoteName).toBe('later.example.org')
    })
    expect(screen.getByText('example.com')).toBeInTheDocument()
    expect(screen.queryByText('later.example.org')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Resume' }))
    expect(await screen.findByText('later.example.org')).toBeInTheDocument()
  })

  it('says so when the open connections could not be loaded, and can try again', async () => {
    server.use(http.get(api('/api/v1/feed/open'), () => problem(500, 'Not available.')))
    await renderApp('/live')

    expect(await screen.findByText('Not available.')).toBeInTheDocument()
    expect(screen.getAllByRole('button', { name: 'Try again' }).length).toBeGreaterThan(0)
  })
})

import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { About } from '@/api/generated/About'
import { api, fake, problem, sampleConnections } from '@/test/handlers'
import { renderApp, renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { ActivityList } from './activity-list'

describe('ActivityList', () => {
  it('offers to block a program, and shows its rule once there is one', async () => {
    const user = userEvent.setup()
    renderWithProviders(<ActivityList />)

    await user.click(await screen.findByRole('button', { name: 'Block vivaldi' }))
    const dialog = await screen.findByRole('dialog', { name: 'Block vivaldi?' })
    await user.click(within(dialog).getByRole('button', { name: 'Block it' }))
    await user.click(await within(dialog).findByRole('button', { name: 'Close' }))

    expect(await screen.findByText('Blocking now')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Block vivaldi' })).not.toBeInTheDocument()
  })

  it('says Paused, not Blocking now, for a rule while blocking is paused', async () => {
    fake.rules.rules = [
      {
        id: 1,
        subject: { kind: 'program', program: 'vivaldi' },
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
    fake.blocking = { ...fake.blocking, state: 'paused', pauseReason: 'user' }
    renderWithProviders(<ActivityList />)

    expect(await screen.findByText('Paused')).toBeInTheDocument()
    expect(screen.queryByText('Blocking now')).not.toBeInTheDocument()
  })

  it('does not offer to block traffic that has no program name', async () => {
    fake.connections = sampleConnections.map((connection) => ({
      ...connection,
      program: 'Unknown program',
    }))
    renderWithProviders(<ActivityList />)

    expect(await screen.findByRole('heading', { name: 'Unknown program' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /^Block / })).not.toBeInTheDocument()
  })
  it('groups connections by program and says who is on the other side', async () => {
    renderWithProviders(<ActivityList />)

    expect(await screen.findByRole('heading', { name: 'vivaldi' })).toBeInTheDocument()
    expect(screen.getByText('3 connections')).toBeInTheDocument()
    const peers = screen.getByRole('list', { name: 'Talking to:' })
    expect(
      within(peers)
        .getAllByRole('listitem')
        .map((item) => item.textContent),
    ).toEqual(['Internet (2)', 'Your router (1)'])
  })

  it('shows website names and says honestly that they are a guess', async () => {
    fake.connections = sampleConnections.map((connection, index) =>
      index === 0
        ? { ...connection, remoteKind: 'website', remoteName: 'www.youtube.com' }
        : connection,
    )
    renderWithProviders(<ActivityList />)

    const peers = await screen.findByRole('list', { name: 'Talking to:' })
    expect(within(peers).getByText('www.youtube.com')).toBeInTheDocument()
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

  it('lists the program that moves the most data first and adds up this PC', async () => {
    fake.connections = [
      ...sampleConnections,
      ...sampleConnections.map((connection) => ({ ...connection, program: 'steam' })),
    ]
    fake.traffic = {
      available: true,
      items: [
        { program: 'vivaldi', downloadBytesPerSec: 1_000, uploadBytesPerSec: 0 },
        { program: 'steam', downloadBytesPerSec: 5_000_000, uploadBytesPerSec: 20_000 },
      ],
    }
    renderWithProviders(<ActivityList />)

    expect(
      await screen.findByText('This PC now: downloading 5.0 MB/s, uploading 20.0 KB/s.'),
    ).toBeInTheDocument()
    const names = screen.getAllByRole('heading', { level: 3 }).map((heading) => heading.textContent)
    expect(names.slice(1)).toEqual(['steam', 'vivaldi'])
  })

  it('narrows the list to what the person types, and says when nothing matches', async () => {
    fake.connections = [
      ...sampleConnections,
      ...sampleConnections.map((connection) => ({ ...connection, program: 'steam' })),
    ]
    const user = userEvent.setup()
    renderWithProviders(<ActivityList />)

    await user.type(await screen.findByRole('searchbox', { name: 'Search programs' }), 'ste')
    expect(screen.getByRole('heading', { name: 'steam' })).toBeInTheDocument()
    expect(screen.queryByRole('heading', { name: 'vivaldi' })).not.toBeInTheDocument()

    await user.clear(screen.getByRole('searchbox', { name: 'Search programs' }))
    await user.type(screen.getByRole('searchbox', { name: 'Search programs' }), 'zzz')
    expect(screen.getByText('No program matches “zzz”')).toBeInTheDocument()
    expect(screen.queryByRole('heading', { name: 'steam' })).not.toBeInTheDocument()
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

  describe('plain words', () => {
    const vivaldi: About = {
      title: 'Vivaldi Browser',
      category: 'browser',
      explanation: 'A web browser. You use it to open web pages.',
      madeBy: 'Vivaldi Technologies',
      source: 'directory',
    }
    const youtube: About = {
      title: 'YouTube',
      category: 'streaming',
      explanation: 'A site for watching and sharing videos.',
      madeBy: 'Google',
      source: 'directory',
    }

    it('names a program that SpiderRed knows and keeps its file name next to it', async () => {
      fake.connectionAbout = { programs: { vivaldi }, websites: {} }
      renderWithProviders(<ActivityList />)

      expect(await screen.findByRole('heading', { name: 'Vivaldi Browser' })).toBeInTheDocument()
      expect(screen.getByText('vivaldi')).toBeInTheDocument()
    })

    it('says what a program is and how SpiderRed knows', async () => {
      fake.connectionAbout = { programs: { vivaldi }, websites: {} }
      const user = userEvent.setup()
      await renderApp('/activity')

      await user.click(await screen.findByRole('button', { name: 'What is Vivaldi Browser?' }))

      const box = await screen.findByRole('dialog', { name: 'About Vivaldi Browser' })
      expect(within(box).getByText('A web browser. You use it to open web pages.')).toBeVisible()
      expect(within(box).getByText('Web browser')).toBeVisible()
      expect(within(box).getByText('Made by Vivaldi Technologies.')).toBeVisible()
      expect(within(box).getByText(/knows this program by its file name, “vivaldi”/)).toBeVisible()
    })

    it('keeps the file name as the heading for a program that only describes itself', async () => {
      fake.connectionAbout = {
        programs: {
          vivaldi: {
            title: 'Hello Greeter',
            category: null,
            explanation: null,
            madeBy: 'Example Ltd',
            source: 'programFile',
          },
        },
        websites: {},
      }
      const user = userEvent.setup()
      await renderApp('/activity')

      expect(await screen.findByRole('heading', { name: 'vivaldi' })).toBeInTheDocument()
      await user.click(screen.getByRole('button', { name: 'What is vivaldi?' }))

      const box = await screen.findByRole('dialog', { name: 'About vivaldi' })
      expect(
        within(box).getByText(
          'This program describes itself as “Hello Greeter”, from Example Ltd. SpiderRed has not checked this.',
        ),
      ).toBeVisible()
      expect(within(box).queryByText('Made by Example Ltd.')).not.toBeInTheDocument()
    })

    it('counts the websites of one service as one', async () => {
      fake.connections = sampleConnections.map((connection, index) =>
        index < 2
          ? {
              ...connection,
              remoteKind: 'website' as const,
              remoteName: index === 0 ? 'www.youtube.com' : 'rr3---sn-abc.googlevideo.com',
            }
          : connection,
      )
      fake.connectionAbout = {
        programs: {},
        websites: { 'www.youtube.com': youtube, 'rr3---sn-abc.googlevideo.com': youtube },
      }
      renderWithProviders(<ActivityList />)

      const peers = await screen.findByRole('list', { name: 'Talking to:' })
      expect(
        within(peers)
          .getAllByRole('listitem')
          .map((item) => item.textContent),
      ).toEqual(['Your router (1)', 'YouTube (2)'])
      expect(screen.getByRole('button', { name: 'What is YouTube?' })).toBeInTheDocument()
    })

    it('links to the Help page for a kind of service that has a word there', async () => {
      fake.connections = sampleConnections.map((connection, index) =>
        index === 0
          ? { ...connection, remoteKind: 'website' as const, remoteName: 'a248.e.akamai.net' }
          : connection,
      )
      fake.connectionAbout = {
        programs: {},
        websites: {
          'a248.e.akamai.net': {
            title: 'Akamai',
            category: 'cdn',
            explanation: 'A delivery network. Many big websites use it to reach you faster.',
            madeBy: 'Akamai',
            source: 'directory',
          },
        },
      }
      const user = userEvent.setup()
      await renderApp('/activity')

      await user.click(await screen.findByRole('button', { name: 'What is Akamai?' }))

      const link = await screen.findByRole('link', { name: 'What is a delivery network?' })
      expect(link).toHaveAttribute('href', '/learn#word-cdn')
    })

    it('shows no "What is this?" button for a name nobody knows', async () => {
      renderWithProviders(<ActivityList />)
      expect(await screen.findByRole('heading', { name: 'vivaldi' })).toBeInTheDocument()
      expect(screen.queryByRole('button', { name: /^What is/ })).not.toBeInTheDocument()
    })
  })
})

import { screen, within, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { About } from '@/api/generated/About'
import { api, fake, problem, sampleConnections } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

/** The button that opens one program. The name starts with the title the list shows. */
async function programRow(title: string): Promise<HTMLElement> {
  return screen.findByRole('button', { name: new RegExp(`^${title}\\b`) })
}

describe('ProgramsPage', () => {
  it('lists a program with its lines, and opens it to say who it talks to', async () => {
    const user = userEvent.setup()
    await renderApp('/programs')

    const row = await programRow('vivaldi')
    expect(row).toHaveAccessibleName(/3 lines/)
    expect(row).toHaveAttribute('aria-expanded', 'false')
    await user.click(row)

    expect(row).toHaveAttribute('aria-expanded', 'true')
    const peers = screen.getByRole('region', { name: 'Who vivaldi talks to' })
    expect(within(peers).getByText('Internet')).toBeInTheDocument()
    expect(
      within(peers).getByText(/44\.255\.220\.134 : 443 · secure web pages · 2 lines/),
    ).toBeInTheDocument()
    expect(within(peers).getByText('Your router')).toBeInTheDocument()
  })

  it('says it does not know a program, and keeps its file name', async () => {
    const user = userEvent.setup()
    await renderApp('/programs')

    await user.click(await programRow('vivaldi'))

    const what = screen.getByRole('region', { name: 'What is vivaldi?' })
    expect(within(what).getByText(/SpiderRed does not know this program/)).toBeInTheDocument()
    expect(screen.getByText('vivaldi · Not known')).toBeInTheDocument()
  })

  it('offers to block a program, and shows its rule once there is one', async () => {
    const user = userEvent.setup()
    await renderApp('/programs')

    await user.click(await programRow('vivaldi'))
    await user.click(await screen.findByRole('button', { name: 'Block vivaldi' }))
    // The program is chosen, so the rule starts at "When?".
    const dialog = await screen.findByRole('dialog', { name: 'When?' })
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(await within(dialog).findByRole('button', { name: /Stop it now/ }))
    await user.click(within(dialog).getByRole('button', { name: 'Create rule' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    expect(await screen.findByText('Blocking now')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Block vivaldi' })).not.toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Edit the rule for vivaldi' })).toHaveAttribute(
      'href',
      '/blocking',
    )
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
    const user = userEvent.setup()
    await renderApp('/programs')

    await user.click(await programRow('vivaldi'))
    const main = within(screen.getByRole('main'))
    expect(await main.findByText('Paused')).toBeInTheDocument()
    expect(main.queryByText('Blocking now')).not.toBeInTheDocument()
  })

  it('does not offer to stop traffic that has no program name', async () => {
    fake.connections = sampleConnections.map((connection) => ({
      ...connection,
      program: 'Unknown program',
    }))
    const user = userEvent.setup()
    await renderApp('/programs')

    await user.click(await programRow('Unknown program'))
    expect(screen.getByText(/cannot tell which program this is/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /^Block / })).not.toBeInTheDocument()
  })

  it('does not offer to stop a program that keeps Windows or security working', async () => {
    fake.connectionAbout = {
      programs: {
        vivaldi: {
          title: 'Windows Update',
          category: 'updates',
          explanation: 'Brings new fixes to Windows.',
          madeBy: 'Microsoft',
          source: 'directory',
        },
      },
      websites: {},
    }
    const user = userEvent.setup()
    await renderApp('/programs')

    await user.click(await programRow('Windows Update'))
    expect(screen.getByText(/keeps Windows or your security working/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /^Block / })).not.toBeInTheDocument()
  })

  it('shows website names and says honestly that they are a guess', async () => {
    fake.connections = sampleConnections.map((connection, index) =>
      index === 0
        ? { ...connection, remoteKind: 'website', remoteName: 'www.youtube.com' }
        : connection,
    )
    const user = userEvent.setup()
    await renderApp('/programs')

    await user.click(await programRow('vivaldi'))
    const peers = screen.getByRole('region', { name: 'Who vivaldi talks to' })
    expect(within(peers).getByText('www.youtube.com')).toBeInTheDocument()
    expect(screen.getByText(/Website names are a guess/)).toBeInTheDocument()
  })

  it('does not talk about guessed names when there are none', async () => {
    await renderApp('/programs')
    await programRow('vivaldi')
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
    await renderApp('/programs')

    const row = await programRow('vivaldi')
    expect(row).toHaveAccessibleName(/downloading 2\.3 MB\/s, uploading 45\.2 KB\/s/)
    expect(within(row).getByText('2.3 MB/s')).toBeInTheDocument()
    expect(
      within(screen.getByRole('main')).queryByText(/background helper/),
    ).not.toBeInTheDocument()
    // Programs that are not in the list are quiet.
    expect(await programRow('steam')).toHaveAccessibleName(/downloading 0 B\/s/)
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
    await renderApp('/programs')

    expect(
      await screen.findByText('This PC now: downloading 5.0 MB/s, uploading 20.0 KB/s.'),
    ).toBeInTheDocument()
    const order = screen
      .getAllByRole('button', { name: /^(steam|vivaldi)\b/ })
      .map((button) => button.getAttribute('aria-label')?.split(',')[0])
    expect(order).toEqual(['steam', 'vivaldi'])
  })

  it('sorts by the column the person picks, and turns the order round on a second press', async () => {
    fake.connections = [
      ...sampleConnections,
      ...sampleConnections.map((connection) => ({ ...connection, program: 'steam' })).slice(0, 1),
    ]
    fake.traffic = {
      available: true,
      items: [
        { program: 'vivaldi', downloadBytesPerSec: 1_000, uploadBytesPerSec: 900_000 },
        { program: 'steam', downloadBytesPerSec: 5_000_000, uploadBytesPerSec: 20_000 },
      ],
    }
    const user = userEvent.setup()
    await renderApp('/programs')
    const names = () =>
      screen
        .getAllByRole('button', { name: /^(steam|vivaldi)\b/ })
        .map((button) => button.getAttribute('aria-label')?.split(',')[0])
    await programRow('steam')

    // Until a column is picked the biggest download is first.
    const group = screen.getByRole('group', { name: 'Sort programs by' })
    expect(
      within(group).getByRole('button', { name: 'Download, sorted highest first' }),
    ).toHaveAttribute('aria-pressed', 'true')
    expect(names()).toEqual(['steam', 'vivaldi'])

    await user.click(within(group).getByRole('button', { name: 'Upload' }))
    expect(names()).toEqual(['vivaldi', 'steam'])
    expect(
      within(group).getByRole('button', { name: 'Upload, sorted highest first' }),
    ).toBeInTheDocument()

    await user.click(within(group).getByRole('button', { name: 'Upload, sorted highest first' }))
    expect(names()).toEqual(['steam', 'vivaldi'])
    expect(
      within(group).getByRole('button', { name: 'Upload, sorted lowest first' }),
    ).toBeInTheDocument()

    // Names start at A, lines start at the most.
    await user.click(within(group).getByRole('button', { name: 'Program' }))
    expect(names()).toEqual(['steam', 'vivaldi'])
    expect(
      within(group).getByRole('button', { name: 'Program, sorted A to Z' }),
    ).toBeInTheDocument()
    await user.click(within(group).getByRole('button', { name: 'Lines' }))
    expect(names()).toEqual(['vivaldi', 'steam'])
  })

  it('narrows the list to what the person types, and says when nothing matches', async () => {
    fake.connections = [
      ...sampleConnections,
      ...sampleConnections.map((connection) => ({ ...connection, program: 'steam' })),
    ]
    const user = userEvent.setup()
    await renderApp('/programs')

    await user.type(await screen.findByRole('searchbox', { name: 'Search programs' }), 'ste')
    expect(screen.getByRole('button', { name: /^steam/ })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /^vivaldi/ })).not.toBeInTheDocument()

    await user.clear(screen.getByRole('searchbox', { name: 'Search programs' }))
    await user.type(screen.getByRole('searchbox', { name: 'Search programs' }), 'zzz')
    expect(screen.getByText('No program matches “zzz”')).toBeInTheDocument()
  })

  it('says calmly that speeds need the background helper when they cannot be measured', async () => {
    await renderApp('/programs')

    const row = await programRow('vivaldi')
    expect(await screen.findByText('Speeds need the background helper')).toBeInTheDocument()
    expect(row).not.toHaveAccessibleName(/downloading/)
    expect(within(row).getAllByText('—').length).toBeGreaterThan(0)
  })

  it('still lists connections when the speeds cannot be loaded', async () => {
    server.use(http.get(api('/api/v1/traffic'), () => problem(500, 'No speeds today.')))
    await renderApp('/programs')

    await programRow('vivaldi')
    expect(screen.queryByText('No speeds today.')).not.toBeInTheDocument()
  })

  it('shows an empty state when nothing is connected', async () => {
    fake.connections = []
    await renderApp('/programs')
    expect(await screen.findByText('Nothing is using the network right now')).toBeInTheDocument()
  })

  it('shows an error when the service does not answer', async () => {
    server.use(http.get(api('/api/v1/connections'), () => problem(500, 'SpiderRed hit a problem.')))
    await renderApp('/programs')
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

    it('names a program that SpiderRed knows and keeps its file name under it', async () => {
      fake.connectionAbout = { programs: { vivaldi }, websites: {} }
      await renderApp('/programs')

      await programRow('Vivaldi Browser')
      expect(screen.getByText('vivaldi · Web browser')).toBeInTheDocument()
    })

    it('says what a program is and where the words come from', async () => {
      fake.connectionAbout = { programs: { vivaldi }, websites: {} }
      const user = userEvent.setup()
      await renderApp('/programs')

      await user.click(await programRow('Vivaldi Browser'))

      const what = screen.getByRole('region', { name: 'What is Vivaldi Browser?' })
      expect(within(what).getByText('A web browser. You use it to open web pages.')).toBeVisible()
      expect(within(what).getByText('Web browser')).toBeVisible()
      expect(
        within(what).getByText(
          "Made by Vivaldi Technologies · from SpiderRed's directory of common programs.",
        ),
      ).toBeVisible()
    })

    it('keeps the file name as the title for a program that only describes itself', async () => {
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
      await renderApp('/programs')

      await user.click(await programRow('vivaldi'))

      const what = screen.getByRole('region', { name: 'What is vivaldi?' })
      expect(
        within(what).getByText(
          'This program describes itself as “Hello Greeter”, from Example Ltd. SpiderRed has not checked this.',
        ),
      ).toBeVisible()
      expect(screen.getByText('vivaldi · Describes itself')).toBeInTheDocument()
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
      const user = userEvent.setup()
      await renderApp('/programs')

      await user.click(await programRow('vivaldi'))
      const peers = screen.getByRole('region', { name: 'Who vivaldi talks to' })
      expect(within(peers).getAllByRole('listitem')).toHaveLength(2)
      expect(within(peers).getByText('YouTube')).toBeInTheDocument()
      expect(within(peers).getByText(/· 2 lines/)).toBeInTheDocument()
      expect(within(peers).getByRole('button', { name: 'What is YouTube?' })).toBeInTheDocument()
    })

    it('links to the Learn page for a kind of service that has a word there', async () => {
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
      await renderApp('/programs')

      await user.click(await programRow('vivaldi'))
      await user.click(await screen.findByRole('button', { name: 'What is Akamai?' }))

      const link = await screen.findByRole('link', { name: 'What is a delivery network?' })
      expect(link).toHaveAttribute('href', '/learn#word-cdn')
    })
  })
})

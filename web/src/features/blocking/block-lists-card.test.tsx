import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { BlockList } from '@/api/generated/BlockList'
import type { BlockListRefresh } from '@/api/generated/BlockListRefresh'
import { fake } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'

import { BlockingPage } from './blocking-page'

const tauri = vi.hoisted(() => ({ invoke: vi.fn(), isTauri: vi.fn(() => false) }))
vi.mock('@tauri-apps/api/core', () => tauri)

const STEVENBLACK = 'Ads and trackers (StevenBlack)'
const HAGEZI = 'Ads and trackers, light (HaGeZi)'

function idle(change: Partial<BlockListRefresh> = {}): BlockListRefresh {
  return { working: false, lastLookedAt: null, problems: [], ...change }
}

/**
 * Plays the desktop app: answers the two list commands, and remembers what it was asked.
 */
function desktop(refresh: BlockListRefresh = idle()) {
  const asked: { command: string; args: unknown }[] = []
  tauri.isTauri.mockReturnValue(true)
  tauri.invoke.mockImplementation((command: string, args?: unknown) => {
    asked.push({ command, args })
    if (command === 'block_list_status' || command === 'refresh_block_lists') {
      return Promise.resolve(refresh)
    }
    return Promise.reject(new Error(`unexpected command ${command}`))
  })
  return asked
}

function change(id: string, fields: Partial<BlockList>): void {
  fake.lists = fake.lists.map((list) => (list.id === id ? { ...list, ...fields } : list))
}

function daysAgo(days: number): string {
  return new Date(Date.now() - days * 86_400_000).toISOString()
}

async function theLists() {
  return within(await screen.findByRole('list', { name: 'Block lists' }))
}

beforeEach(() => {
  tauri.invoke.mockReset()
  tauri.isTauri.mockReturnValue(false)
})

describe('BlockListsCard', () => {
  it('lists every list, switched off, with its license and who makes it', async () => {
    renderWithProviders(<BlockingPage />)

    const lists = await theLists()
    expect(lists.getAllByRole('heading', { level: 3 })).toHaveLength(3)
    expect(lists.getAllByText('Off', { selector: '[data-slot="badge"]' })).toHaveLength(3)
    expect(
      lists.getByText(/License: MIT\. The list joins lists of other people/),
    ).toBeInTheDocument()
    expect(lists.getAllByText('License: GPL-3.0.')).toHaveLength(2)
    expect(
      lists.getByText('More about the list: https://example.com/stevenblack'),
    ).toBeInTheDocument()
    expect(
      lists.getAllByText(/Not downloaded\. SpiderRed downloads it when you switch it on\./),
    ).toHaveLength(3)
  })

  it('says the lists come from the app when the page runs in a browser', async () => {
    renderWithProviders(<BlockingPage />)

    expect(await screen.findByText(/Lists are downloaded by the SpiderRed app/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Update now' })).not.toBeInTheDocument()
    expect(tauri.invoke).not.toHaveBeenCalled()
  })

  it('says the name server must be on', async () => {
    renderWithProviders(<BlockingPage />)

    expect(
      await screen.findByText(
        /The home name server is off, so a list does nothing yet\. Switch it on in Settings\./,
      ),
    ).toBeInTheDocument()
  })

  it('switches a list on and says it waits for its first copy', async () => {
    const user = userEvent.setup()
    renderWithProviders(<BlockingPage />)

    await user.click(await screen.findByRole('switch', { name: `${STEVENBLACK} is on` }))

    expect(await screen.findByText('Waiting for a copy')).toBeInTheDocument()
    expect(
      screen.getByText(
        /No copy yet\. The SpiderRed app downloads it, and that can take a few minutes\./,
      ),
    ).toBeInTheDocument()
    expect(fake.lists.find((list) => list.title === STEVENBLACK)?.enabled).toBe(true)
  })

  it('asks the app for the first copy when a list is switched on', async () => {
    const user = userEvent.setup()
    const asked = desktop()
    renderWithProviders(<BlockingPage />)

    await user.click(await screen.findByRole('switch', { name: `${HAGEZI} is on` }))

    await waitFor(() => {
      expect(asked).toContainEqual({ command: 'refresh_block_lists', args: { force: false } })
    })
  })

  it('asks the app for nothing when a list is switched off', async () => {
    const user = userEvent.setup()
    change('stevenblack', { enabled: true })
    const asked = desktop()
    renderWithProviders(<BlockingPage />)

    await user.click(await screen.findByRole('switch', { name: `${STEVENBLACK} is on` }))

    await waitFor(() => {
      expect(fake.lists.find((list) => list.id === 'stevenblack')?.enabled).toBe(false)
    })
    expect(asked.filter((item) => item.command === 'refresh_block_lists')).toHaveLength(0)
  })

  it('watches a list first and starts blocking later', async () => {
    const user = userEvent.setup()
    change('stevenblack', { enabled: true, state: 'ready', updatedAt: daysAgo(1), nameCount: 3 })
    renderWithProviders(<BlockingPage />)

    expect(await screen.findByText('Blocking now')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: `Only watch ${STEVENBLACK}` }))
    expect(await screen.findByText('Only watching')).toBeInTheDocument()
    expect(fake.lists.find((list) => list.id === 'stevenblack')?.watchOnly).toBe(true)

    await user.click(screen.getByRole('button', { name: `Start blocking with ${STEVENBLACK}` }))
    expect(await screen.findByText('Blocking now')).toBeInTheDocument()
  })

  it('shows how big a copy is, how old it is and what the list did', async () => {
    change('stevenblack', {
      enabled: true,
      state: 'ready',
      updatedAt: daysAgo(3),
      nameCount: 80_000,
      blockedLookups: 1234,
    })
    renderWithProviders(<BlockingPage />)

    const lists = await theLists()
    expect(await lists.findByText('80,000 websites. Updated 3 days ago.')).toBeInTheDocument()
    expect(lists.getByText('It has blocked 1,234 lookups so far.')).toBeInTheDocument()
  })

  it('counts what a list that only watches would have blocked', async () => {
    change('stevenblack', {
      enabled: true,
      watchOnly: true,
      state: 'ready',
      updatedAt: daysAgo(1),
      nameCount: 2,
      wouldBlockLookups: 1,
    })
    renderWithProviders(<BlockingPage />)

    expect(await screen.findByText('It would have blocked 1 lookup so far.')).toBeInTheDocument()
  })

  it('says an old copy is old and is still used', async () => {
    change('stevenblack', {
      enabled: true,
      state: 'old',
      updatedAt: daysAgo(40),
      nameCount: 5,
    })
    renderWithProviders(<BlockingPage />)

    expect(
      await screen.findByText(/This copy is from 40 days ago\. It is still used\./),
    ).toBeInTheDocument()
  })

  it('downloads every list that is on again when Update now is pressed', async () => {
    const user = userEvent.setup()
    change('stevenblack', { enabled: true, state: 'ready', updatedAt: daysAgo(1), nameCount: 3 })
    const asked = desktop()
    renderWithProviders(<BlockingPage />)

    const button = await screen.findByRole('button', { name: 'Update now' })
    await waitFor(() => {
      expect(button).toBeEnabled()
    })
    await user.click(button)

    await waitFor(() => {
      expect(asked).toContainEqual({ command: 'refresh_block_lists', args: { force: true } })
    })
  })

  it('has nothing to update while every list is off', async () => {
    desktop()
    renderWithProviders(<BlockingPage />)

    expect(await screen.findByRole('button', { name: 'Update now' })).toBeDisabled()
  })

  it('says it is updating while the app downloads', async () => {
    change('stevenblack', { enabled: true })
    desktop(idle({ working: true }))
    renderWithProviders(<BlockingPage />)

    expect(await screen.findByRole('button', { name: 'Updating…' })).toBeDisabled()
  })

  it('says what did not work for a list and for all of them', async () => {
    change('stevenblack', { enabled: true })
    desktop(
      idle({
        lastLookedAt: new Date().toISOString(),
        problems: [
          {
            id: 'stevenblack',
            message:
              'We could not download the list. Your internet may be down. The last copy stays.',
          },
          {
            id: null,
            message: 'Lists can only be updated while SpiderRed runs for a Windows administrator.',
          },
        ],
      }),
    )
    renderWithProviders(<BlockingPage />)

    expect(
      await screen.findByText(/We could not download the list\. Your internet may be down/),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        /Lists can only be updated while SpiderRed runs for a Windows administrator/,
      ),
    ).toBeInTheDocument()
    expect(screen.getByText(/The app last looked for new copies just now/)).toBeInTheDocument()
  })

  it('lets an account that is not an administrator look but not change', async () => {
    fake.blocking = { ...fake.blocking, canChange: false }
    desktop()
    renderWithProviders(<BlockingPage />)

    expect(await screen.findByRole('switch', { name: `${STEVENBLACK} is on` })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Update now' })).toBeDisabled()
  })

  it('shows the error when a list cannot be switched on', async () => {
    const user = userEvent.setup()
    renderWithProviders(<BlockingPage />)
    const toggle = await screen.findByRole('switch', { name: `${STEVENBLACK} is on` })
    // The service says no, for example because the sender turned out not to be an administrator.
    fake.blocking = { ...fake.blocking, canChange: false }
    await user.click(toggle)

    expect(await screen.findByRole('alert')).toHaveTextContent(/administrator/)
  })
})

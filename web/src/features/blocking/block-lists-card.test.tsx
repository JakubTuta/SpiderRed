import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { BlockList } from '@/api/generated/BlockList'
import type { BlockListRefresh } from '@/api/generated/BlockListRefresh'
import { ProtectionPage } from '@/features/protection/protection-page'
import { api, fake, problem } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

const STEVENBLACK = 'Ads and trackers (StevenBlack)'
const HAGEZI = 'Ads and trackers, light (HaGeZi)'

function idle(change: Partial<BlockListRefresh> = {}): BlockListRefresh {
  return { working: false, lastLookedAt: null, problems: [], ...change }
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

describe('BlockListsCard', () => {
  it('lists every list, switched off, with its license and who makes it', async () => {
    renderWithProviders(<ProtectionPage />)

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

  it('says the name server must be on', async () => {
    renderWithProviders(<ProtectionPage />)

    expect(
      await screen.findByText(
        /The home name server is off, so a list does nothing yet\. Switch it on above, under Home name server\./,
      ),
    ).toBeInTheDocument()
  })

  it('switches a list on and says it waits for its first copy', async () => {
    const user = userEvent.setup()
    renderWithProviders(<ProtectionPage />)

    await user.click(await screen.findByRole('switch', { name: `${STEVENBLACK} is on` }))

    expect(await screen.findByText('Waiting for a copy')).toBeInTheDocument()
    expect(
      screen.getByText(/No copy yet\. SpiderRed downloads it, and that can take a few minutes\./),
    ).toBeInTheDocument()
    expect(fake.lists.find((list) => list.title === STEVENBLACK)?.enabled).toBe(true)
  })

  it('leaves the first download to the service when a list is switched on', async () => {
    const user = userEvent.setup()
    renderWithProviders(<ProtectionPage />)

    await user.click(await screen.findByRole('switch', { name: `${HAGEZI} is on` }))

    expect(await screen.findByText('Waiting for a copy')).toBeInTheDocument()
    expect(fake.listRefreshRequests).toEqual([])
  })

  it('watches a list first and starts blocking later', async () => {
    const user = userEvent.setup()
    change('stevenblack', { enabled: true, state: 'ready', updatedAt: daysAgo(1), nameCount: 3 })
    renderWithProviders(<ProtectionPage />)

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
    renderWithProviders(<ProtectionPage />)

    const lists = await theLists()
    expect(await lists.findByText('80,000 websites. Updated 3 days ago.')).toBeInTheDocument()
    expect(lists.getByText('A website was blocked 1,234 times so far.')).toBeInTheDocument()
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
    renderWithProviders(<ProtectionPage />)

    expect(
      await screen.findByText('It would have blocked a website 1 time so far.'),
    ).toBeInTheDocument()
  })

  it('says an old copy is old and is still used', async () => {
    change('stevenblack', {
      enabled: true,
      state: 'old',
      updatedAt: daysAgo(40),
      nameCount: 5,
    })
    renderWithProviders(<ProtectionPage />)

    expect(
      await screen.findByText(/This copy is from 40 days ago\. It is still used\./),
    ).toBeInTheDocument()
  })

  it('downloads every list that is on again when Update now is pressed', async () => {
    const user = userEvent.setup()
    change('stevenblack', { enabled: true, state: 'ready', updatedAt: daysAgo(1), nameCount: 3 })
    renderWithProviders(<ProtectionPage />)

    const button = await screen.findByRole('button', { name: 'Update now' })
    await waitFor(() => {
      expect(button).toBeEnabled()
    })
    await user.click(button)

    expect(await screen.findByRole('button', { name: 'Updating…' })).toBeDisabled()
    expect(fake.listRefreshRequests).toEqual([{ force: true }])
  })

  it('has nothing to update while every list is off', async () => {
    renderWithProviders(<ProtectionPage />)

    expect(await screen.findByRole('button', { name: 'Update now' })).toBeDisabled()
  })

  it('says it is updating while the service downloads, and stops when it is done', async () => {
    change('stevenblack', { enabled: true })
    fake.listRefresh = idle({ working: true })
    renderWithProviders(<ProtectionPage />)
    expect(await screen.findByRole('button', { name: 'Updating…' })).toBeDisabled()

    fake.listRefresh = idle({ lastLookedAt: new Date().toISOString() })

    // The page asks again every second while the service works.
    expect(
      await screen.findByRole('button', { name: 'Update now' }, { timeout: 4000 }),
    ).toBeEnabled()
  })

  it('says what did not work for a list and for all of them', async () => {
    change('stevenblack', { enabled: true })
    fake.listRefresh = idle({
      lastLookedAt: new Date().toISOString(),
      problems: [
        {
          id: 'stevenblack',
          message:
            'We could not download the list. Your internet may be down. The last copy stays.',
        },
        { id: null, message: 'Something else did not work for every list.' },
      ],
    })
    renderWithProviders(<ProtectionPage />)

    expect(
      await screen.findByText(/We could not download the list\. Your internet may be down/),
    ).toBeInTheDocument()
    expect(screen.getByText('Something else did not work for every list.')).toBeInTheDocument()
    expect(screen.getByText(/SpiderRed last looked for new copies just now/)).toBeInTheDocument()
  })

  it('lets an account that is not an administrator look but not change', async () => {
    fake.blocking = { ...fake.blocking, canChange: false }
    renderWithProviders(<ProtectionPage />)

    expect(await screen.findByRole('switch', { name: `${STEVENBLACK} is on` })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Update now' })).toBeDisabled()
  })

  it('shows the error when a list cannot be switched on', async () => {
    // The service says no, for example because the sender turned out not to be an administrator.
    server.use(
      http.patch(api('/api/v1/block-lists/:id'), () =>
        problem(403, 'Only a Windows administrator can change what SpiderRed blocks.'),
      ),
    )
    const user = userEvent.setup()
    renderWithProviders(<ProtectionPage />)

    await user.click(await screen.findByRole('switch', { name: `${STEVENBLACK} is on` }))

    expect(await screen.findByRole('alert')).toHaveTextContent(/administrator/)
  })
})

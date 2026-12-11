import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { BlockList } from '@/api/generated/BlockList'
import type { BlockListRefresh } from '@/api/generated/BlockListRefresh'
import { api, fake, problem } from '@/test/handlers'
import { renderApp } from '@/test/render'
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

describe('Block lists', () => {
  it('lists every list, switched off, with its license and who makes it', async () => {
    await renderApp('/blocking')

    const lists = await theLists()
    expect(lists.getAllByRole('heading', { level: 3 })).toHaveLength(3)
    for (const list of [STEVENBLACK, HAGEZI, 'AdGuard DNS filter']) {
      expect(screen.getByRole('switch', { name: `${list} is on` })).not.toBeChecked()
    }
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
    await renderApp('/blocking')

    expect(
      await screen.findByText(
        /The home name server is off, so a list does nothing yet\. Switch it on under Home name server\./,
      ),
    ).toBeInTheDocument()
  })

  it('switches a list on and says it waits for its first copy', async () => {
    const user = userEvent.setup()
    await renderApp('/blocking')

    await user.click(await screen.findByRole('switch', { name: `${STEVENBLACK} is on` }))

    expect(
      await screen.findByText(
        /No copy yet\. SpiderRed downloads it, and that can take a few minutes\./,
      ),
    ).toBeInTheDocument()
    expect(fake.lists.find((list) => list.title === STEVENBLACK)?.enabled).toBe(true)
  })

  it('leaves the first download to the service when a list is switched on', async () => {
    const user = userEvent.setup()
    await renderApp('/blocking')

    await user.click(await screen.findByRole('switch', { name: `${HAGEZI} is on` }))

    expect(await screen.findByText(/No copy yet/)).toBeInTheDocument()
    expect(fake.listRefreshRequests).toEqual([])
  })

  it('watches a list first and starts blocking later', async () => {
    const user = userEvent.setup()
    change('stevenblack', { enabled: true, state: 'ready', updatedAt: daysAgo(1), nameCount: 3 })
    await renderApp('/blocking')

    const acting = await screen.findByRole('button', { name: `Block with ${STEVENBLACK}` })
    expect(acting).toHaveAttribute('aria-pressed', 'true')
    await user.click(screen.getByRole('button', { name: `Only watch ${STEVENBLACK}` }))
    await waitFor(() => {
      expect(screen.getByRole('button', { name: `Only watch ${STEVENBLACK}` })).toHaveAttribute(
        'aria-pressed',
        'true',
      )
    })
    expect(fake.lists.find((list) => list.id === 'stevenblack')?.watchOnly).toBe(true)

    await user.click(screen.getByRole('button', { name: `Block with ${STEVENBLACK}` }))
    await waitFor(() => {
      expect(fake.lists.find((list) => list.id === 'stevenblack')?.watchOnly).toBe(false)
    })
  })

  it('shows how big a copy is, how old it is and what the list did', async () => {
    change('stevenblack', {
      enabled: true,
      state: 'ready',
      updatedAt: daysAgo(3),
      nameCount: 80_000,
      blockedLookups: 1234,
    })
    await renderApp('/blocking')

    const lists = await theLists()
    expect(
      await lists.findByText(
        '80,000 websites. Updated 3 days ago. A website was blocked 1,234 times so far.',
      ),
    ).toBeInTheDocument()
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
    await renderApp('/blocking')

    expect(
      await screen.findByText(/It would have blocked a website 1 time so far\./),
    ).toBeInTheDocument()
  })

  it('says an old copy is old and is still used', async () => {
    change('stevenblack', {
      enabled: true,
      state: 'old',
      updatedAt: daysAgo(40),
      nameCount: 5,
    })
    await renderApp('/blocking')

    expect(
      await screen.findByText(/This copy is from 40 days ago\. It is still used\./),
    ).toBeInTheDocument()
  })

  it('downloads every list that is on again when Update now is pressed', async () => {
    const user = userEvent.setup()
    change('stevenblack', { enabled: true, state: 'ready', updatedAt: daysAgo(1), nameCount: 3 })
    await renderApp('/blocking')

    const button = await screen.findByRole('button', { name: 'Update now' })
    await waitFor(() => {
      expect(button).toBeEnabled()
    })
    await user.click(button)

    expect(await screen.findByRole('button', { name: 'Updating…' })).toBeDisabled()
    expect(fake.listRefreshRequests).toEqual([{ force: true }])
  })

  it('has nothing to update while every list is off', async () => {
    await renderApp('/blocking')

    expect(await screen.findByRole('button', { name: 'Update now' })).toBeDisabled()
  })

  it('says it is updating while the service downloads, and stops when it is done', async () => {
    change('stevenblack', { enabled: true })
    fake.listRefresh = idle({ working: true })
    await renderApp('/blocking')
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
    await renderApp('/blocking')

    expect(
      await screen.findByText(/We could not download the list\. Your internet may be down/),
    ).toBeInTheDocument()
    expect(screen.getByText('Something else did not work for every list.')).toBeInTheDocument()
    expect(screen.getByText(/Last looked for new copies/)).toBeInTheDocument()
  })

  it('lets an account that is not an administrator look but not change', async () => {
    fake.blocking = { ...fake.blocking, canChange: false }
    await renderApp('/blocking')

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
    await renderApp('/blocking')

    await user.click(await screen.findByRole('switch', { name: `${STEVENBLACK} is on` }))

    expect(await screen.findByRole('alert')).toHaveTextContent(/administrator/)
  })
})

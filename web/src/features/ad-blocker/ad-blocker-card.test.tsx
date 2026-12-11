import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { useBlocking } from '@/features/blocking/use-blocking'
import { fake, runningLookupSensor } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'

import { AdBlockerCard } from './ad-blocker-card'

/** The card needs the blocking status, as the Protection page gives it. */
function Page() {
  const status = useBlocking()
  return status.isSuccess ? <AdBlockerCard status={status.data} /> : null
}

function adList() {
  const found = fake.lists.find((list) => list.id === 'stevenblack')
  if (!found) throw new Error('the fake catalog has no ad list')
  return found
}

/** The home name server runs and the ad list is on and downloaded. */
function blocking(): void {
  fake.settings = { ...fake.settings, dnsSensor: true }
  fake.lookups.status = runningLookupSensor()
  fake.lists = fake.lists.map((list) =>
    list.id === 'stevenblack'
      ? { ...list, enabled: true, state: 'ready', nameCount: 150_000 }
      : list,
  )
}

const SWITCH = { name: 'Block ads for the whole home' }

describe('AdBlockerCard', () => {
  it('is off at the start, and says ads are not blocked', async () => {
    renderWithProviders(<Page />)

    expect(await screen.findByRole('switch', SWITCH)).not.toBeChecked()
    expect(screen.getByText('Off. Ads and trackers are not blocked.')).toBeInTheDocument()
    expect(screen.queryByText(/blocked in the last/i)).not.toBeInTheDocument()
  })

  it('turns on the home name server and the list with one press', async () => {
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    await user.click(await screen.findByRole('switch', SWITCH))

    await waitFor(() => {
      expect(fake.settings.dnsSensor).toBe(true)
    })
    expect(adList()).toMatchObject({ enabled: true, watchOnly: false })
    expect(await screen.findByRole('switch', SWITCH)).toBeChecked()
    expect(
      await screen.findByText(/On\. Waiting for the list of ads and trackers to download/),
    ).toBeInTheDocument()
  })

  it('makes a list that only watched block for real', async () => {
    fake.lists = fake.lists.map((list) =>
      list.id === 'stevenblack' ? { ...list, enabled: true, watchOnly: true } : list,
    )
    const user = userEvent.setup()
    renderWithProviders(<Page />)
    expect(await screen.findByText(/The list is only watching/)).toBeInTheDocument()

    await user.click(screen.getByRole('switch', SWITCH))

    await waitFor(() => {
      expect(adList().watchOnly).toBe(false)
    })
  })

  it('switches only the list off, and leaves the home name server on', async () => {
    blocking()
    const user = userEvent.setup()
    renderWithProviders(<Page />)
    expect(await screen.findByRole('switch', SWITCH)).toBeChecked()

    await user.click(screen.getByRole('switch', SWITCH))

    await waitFor(() => {
      expect(adList().enabled).toBe(false)
    })
    expect(fake.settings.dnsSensor).toBe(true)
    expect(await screen.findByText('Off. Ads and trackers are not blocked.')).toBeInTheDocument()
  })

  it('says why it could not be switched on, and stays off', async () => {
    fake.lookups.turnOn = 'needsHelper'
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    await user.click(await screen.findByRole('switch', SWITCH))

    const alert = await screen.findByRole('alert')
    expect(within(alert).getByText('We could not change this')).toBeInTheDocument()
    expect(
      within(alert).getByText(/only works while the SpiderRed background helper runs/),
    ).toBeVisible()
    expect(screen.getByRole('switch', SWITCH)).not.toBeChecked()
    expect(adList().enabled).toBe(false)
  })

  it('keeps the switch for a Windows administrator and says so', async () => {
    fake.blocking = { ...fake.blocking, canChange: false }
    renderWithProviders(<Page />)

    expect(await screen.findByRole('switch', SWITCH)).toBeDisabled()
    expect(screen.getByText(/Only a Windows administrator can change this/)).toBeInTheDocument()
  })

  it('says the helper is missing when blocking needs it', async () => {
    fake.blocking = { ...fake.blocking, state: 'needsService' }
    renderWithProviders(<Page />)

    expect(await screen.findByRole('switch', SWITCH)).toBeDisabled()
    expect(screen.getByText('Blocking needs the background helper')).toBeInTheDocument()
  })

  it('counts what was blocked, as a share of all lookups, and names what was blocked most', async () => {
    const user = userEvent.setup()
    blocking()
    fake.blocked = {
      blockedLookups: 1204,
      totalLookups: 15_050,
      measuredSeconds: 86_400,
      buckets: [],
      items: [
        { name: 'ads.example.com', lookups: 700, blocked: 690, about: null, includes: [] },
        { name: 'track.example.net', lookups: 520, blocked: 514, about: null, includes: [] },
      ],
    }
    renderWithProviders(<Page />)

    expect(
      await screen.findByText(
        /1204 lookups blocked in the last 30 days\. That is 8 % of all 15,050 lookups/,
      ),
    ).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Blocked most' }))
    const list = screen.getByRole('list', { name: 'Websites blocked most' })
    expect(within(list).getAllByRole('listitem')).toHaveLength(2)
    expect(within(list).getByText('ads.example.com')).toBeInTheDocument()
    expect(within(list).getByText('blocked 690 times')).toBeInTheDocument()
    expect(within(list).getByText('blocked 514 times')).toBeInTheDocument()
    expect(screen.getByText(/not which device asked or when/)).toBeInTheDocument()
  })

  it('says what a row stands for when names of one owner are put together', async () => {
    const user = userEvent.setup()
    blocking()
    fake.blocked = {
      blockedLookups: 30,
      totalLookups: 100,
      measuredSeconds: 86_400,
      buckets: [],
      items: [
        {
          name: 'tracker.test',
          lookups: 30,
          blocked: 30,
          about: {
            title: 'tracker.test',
            category: 'ads',
            explanation: 'This name is on a list of ads and trackers that you switched on.',
            madeBy: null,
            source: 'blockList',
          },
          includes: ['a.tracker.test', 'b.tracker.test', 'c.tracker.test', 'd.tracker.test'],
        },
      ],
    }
    renderWithProviders(<Page />)

    await user.click(await screen.findByRole('button', { name: 'Blocked most' }))
    const list = await screen.findByRole('list', { name: 'Websites blocked most' })
    expect(within(list).getByText('blocked 30 times')).toBeInTheDocument()
    expect(
      within(list).getByText(
        'Also counts: a.tracker.test, b.tracker.test, c.tracker.test and more',
      ),
    ).toBeInTheDocument()
    expect(within(list).getByRole('button', { name: 'What is tracker.test?' })).toBeVisible()
  })

  it('says nothing was counted yet instead of showing zeros', async () => {
    blocking()
    renderWithProviders(<Page />)

    expect(await screen.findByText(/No lookups were counted yet/)).toBeInTheDocument()
  })

  it('shows the last days as small bars and how many lookups were stopped today', async () => {
    blocking()
    const now = Date.now()
    const day = (ago: number) => new Date(now - ago * 86_400_000).toISOString()
    fake.blocked = {
      blockedLookups: 30,
      totalLookups: 300,
      measuredSeconds: 86_400,
      items: [],
      buckets: [
        { start: day(2), blocked: 4, lookups: 40, measuredSeconds: 86_400 },
        { start: day(1), blocked: 6, lookups: 60, measuredSeconds: 86_400 },
        { start: day(0), blocked: 20, lookups: 200, measuredSeconds: 86_400 },
      ],
    }
    renderWithProviders(<Page />)

    expect(await screen.findByText('lookups stopped today')).toBeInTheDocument()
    expect(screen.getByText('20')).toBeInTheDocument()
    expect(
      screen.getByRole('img', { name: 'Lookups stopped each day: 4, 6, 20' }),
    ).toBeInTheDocument()
    expect(fake.lookups.requestedRanges.at(-1)).toBe('month')
  })

  it('says how many devices do not ask this PC yet', async () => {
    blocking()
    fake.lookups.status = {
      ...runningLookupSensor(),
      coverage: {
        devicesOnline: 3,
        using: [{ id: 5, name: 'Mia phone', kind: 'phone' }],
        notUsing: [
          { id: 6, name: 'TV', kind: 'tv' },
          { id: 7, name: 'Laptop', kind: 'computer' },
        ],
        encryptedDns: [],
        measuredSeconds: 86_400,
      },
    }
    renderWithProviders(<Page />)

    expect(await screen.findByText('1 of 3')).toBeInTheDocument()
    expect(screen.getByText(/The other 2 are not covered yet/)).toBeInTheDocument()
  })

  it('is honest that the home name server has to work', async () => {
    blocking()
    fake.lookups.status = { ...runningLookupSensor(), state: 'stopped', problem: 'portInUse' }
    renderWithProviders(<Page />)

    expect(
      await screen.findByText(/On, but the home name server is not working/),
    ).toBeInTheDocument()
  })

  it('always says what it cannot do, and what it asks of Firefox and iCloud Private Relay', async () => {
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    await user.click(await screen.findByRole('button', { name: 'Good to know' }))
    expect(screen.getByText(/It blocks website names, not single ads/)).toBeInTheDocument()
    expect(screen.getByText(/Firefox and iCloud Private Relay are told/)).toBeInTheDocument()
  })
})

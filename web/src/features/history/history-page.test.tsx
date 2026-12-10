import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { useState } from 'react'
import { describe, expect, it } from 'vitest'

import type { HistoryRange } from '@/api/generated/HistoryRange'
import type { UsageBucket } from '@/api/generated/UsageBucket'
import { api, fake, problem } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { HistoryPage } from './history-page'

/** An hour of history in which SpiderRed ran the whole time and nothing was measured. */
function bucket(hour: number, overrides: Partial<UsageBucket> = {}): UsageBucket {
  return {
    start: new Date(Date.UTC(2026, 11, 2, hour)).toISOString(),
    watchedSeconds: 3600,
    thisPcReceivedBytes: 0,
    thisPcSentBytes: 0,
    thisPcMeasuredSeconds: 0,
    homeReceivedBytes: 0,
    homeSentBytes: 0,
    homeMeasuredSeconds: 0,
    ...overrides,
  }
}

/** A page that keeps its own range, as the route does with the address bar. */
function Page({ initial = 'day' }: { initial?: HistoryRange }) {
  const [range, setRange] = useState(initial)
  return <HistoryPage range={range} onRangeChange={setRange} />
}

function region(name: string) {
  return within(screen.getByRole('region', { name }))
}

describe('HistoryPage', () => {
  it('says that history is empty until SpiderRed has run for a while', async () => {
    fake.history.usage = [bucket(0, { watchedSeconds: 0 })]
    renderWithProviders(<Page />)

    expect(await screen.findByText('Nothing to show for this time yet')).toBeInTheDocument()
    expect(screen.getByText(/History fills in while SpiderRed runs/)).toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'This PC' })).not.toBeInTheDocument()
    expect(
      screen.queryByRole('region', { name: 'When devices were online' }),
    ).not.toBeInTheDocument()
  })

  it('shows a loading state first', () => {
    renderWithProviders(<Page />)
    expect(screen.getAllByRole('status', { name: 'Loading' }).length).toBeGreaterThan(0)
  })

  it('writes the data used by this PC in words', async () => {
    fake.history.usage = [
      bucket(0, {
        thisPcReceivedBytes: 3_200_000_000,
        thisPcSentBytes: 410_000_000,
        thisPcMeasuredSeconds: 3600,
      }),
      bucket(1),
    ]
    renderWithProviders(<Page />)

    const pc = await screen.findByRole('region', { name: 'This PC' })
    expect(
      within(pc).getByText('Downloaded 3.2 GB and uploaded 410 MB in the last 24 hours.'),
    ).toBeInTheDocument()
    expect(within(pc).getByText(/measured this for 1 hour/)).toBeInTheDocument()
  })

  it('says when the whole home could not be measured, instead of showing zero', async () => {
    fake.history.usage = [bucket(0, { thisPcReceivedBytes: 1000, thisPcMeasuredSeconds: 3600 })]
    renderWithProviders(<Page />)

    const home = await screen.findByRole('region', { name: 'Whole home' })
    expect(within(home).getByText(/We could not measure this/)).toBeInTheDocument()
    expect(within(home).getByText(/Turn on Search my network/)).toBeInTheDocument()
    expect(within(home).queryByText(/Downloaded/)).not.toBeInTheDocument()
  })

  it('names the programs that SpiderRed knows and groups the websites of one service', async () => {
    fake.history.usage = [bucket(0)]
    fake.history.programs = {
      items: [
        {
          name: 'msedge',
          receivedBytes: 8_000_000_000,
          sentBytes: 1_000_000_000,
          about: {
            title: 'Microsoft Edge',
            category: 'browser',
            explanation: 'A web browser. You use it to open web pages.',
            madeBy: 'Microsoft',
            source: 'directory',
          },
          includes: [],
        },
        {
          name: 'hellotool',
          receivedBytes: 500_000_000,
          sentBytes: 20_000_000,
          about: {
            title: 'Hello Greeter',
            category: null,
            explanation: null,
            madeBy: 'Example Ltd',
            source: 'programFile',
          },
          includes: [],
        },
      ],
      otherReceivedBytes: 0,
      otherSentBytes: 0,
      kinds: [],
    }
    fake.history.websites = {
      items: [
        {
          name: 'YouTube',
          receivedBytes: 6_000_000_000,
          sentBytes: 50_000_000,
          about: {
            title: 'YouTube',
            category: 'streaming',
            explanation: 'A site for watching and sharing videos.',
            madeBy: 'Google',
            source: 'directory',
          },
          includes: [
            'rr3---sn-abc.googlevideo.com',
            'www.youtube.com',
            'i.ytimg.com',
            'yt3.ggpht.com',
          ],
        },
      ],
      otherReceivedBytes: 0,
      otherSentBytes: 0,
      kinds: [],
    }
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    const programs = await screen.findByRole('region', {
      name: 'Programs that used the most data',
    })
    // A known program shows its common name, with the file name next to it.
    expect(within(programs).getByText('Microsoft Edge')).toBeInTheDocument()
    expect(within(programs).getByText('msedge')).toBeInTheDocument()
    // A program that only describes itself keeps its file name as the name.
    expect(within(programs).getByText('hellotool')).toBeInTheDocument()
    expect(within(programs).queryByText('Hello Greeter')).not.toBeInTheDocument()
    await user.click(within(programs).getByRole('button', { name: 'What is hellotool?' }))
    expect(
      await screen.findByText(/describes itself as “Hello Greeter”, from Example Ltd/),
    ).toBeVisible()

    const websites = screen.getByRole('region', { name: 'Websites that used the most data' })
    expect(within(websites).getByText('YouTube')).toBeInTheDocument()
    expect(
      within(websites).getByText(
        'Also counts: rr3---sn-abc.googlevideo.com, www.youtube.com, i.ytimg.com and more',
      ),
    ).toBeInTheDocument()
    expect(within(websites).getByRole('button', { name: 'What is YouTube?' })).toBeInTheDocument()
  })

  it('says what the websites were used for, biggest first, and counts only what is known', async () => {
    fake.history.usage = [bucket(0)]
    fake.history.websites = {
      items: [
        {
          name: 'YouTube',
          receivedBytes: 6_000_000_000,
          sentBytes: 50_000_000,
          about: null,
          includes: [],
        },
      ],
      otherReceivedBytes: 0,
      otherSentBytes: 0,
      kinds: [
        { category: 'streaming', receivedBytes: 6_000_000_000, sentBytes: 50_000_000 },
        { category: 'updates', receivedBytes: 1_000_000_000, sentBytes: 0 },
      ],
    }
    renderWithProviders(<Page />)

    const websites = await screen.findByRole('region', { name: 'Websites that used the most data' })
    const kinds = within(websites).getByRole('list', { name: 'Kinds, biggest first' })
    const rows = within(kinds).getAllByRole('listitem')
    expect(rows.map((row) => row.textContent)).toEqual([
      expect.stringContaining('Video and music'),
      expect.stringContaining('Updates'),
    ])
    expect(rows[0]).toHaveTextContent('6.0 GB')
    expect(rows[1]).toHaveTextContent('1.0 GB')
    expect(within(websites).getByText(/Only names that SpiderRed knows are counted/)).toBeVisible()
  })

  it('shows no kinds when none of the names is known', async () => {
    fake.history.usage = [bucket(0)]
    renderWithProviders(<Page />)

    await screen.findByRole('region', { name: 'Websites that used the most data' })
    expect(screen.queryByRole('list', { name: 'Kinds, biggest first' })).not.toBeInTheDocument()
  })

  it('lists the programs and websites that used the most, and everything else', async () => {
    fake.history.usage = [bucket(0)]
    fake.history.programs = {
      items: [
        {
          name: 'chrome',
          receivedBytes: 8_000_000_000,
          sentBytes: 1_000_000_000,
          about: null,
          includes: [],
        },
        {
          name: 'steam',
          receivedBytes: 500_000_000,
          sentBytes: 20_000_000,
          about: null,
          includes: [],
        },
      ],
      otherReceivedBytes: 100_000_000,
      otherSentBytes: 5_000_000,
      kinds: [],
    }
    fake.history.websites = {
      items: [
        {
          name: 'www.youtube.com',
          receivedBytes: 6_000_000_000,
          sentBytes: 50_000_000,
          about: null,
          includes: [],
        },
      ],
      otherReceivedBytes: 0,
      otherSentBytes: 0,
      kinds: [],
    }
    renderWithProviders(<Page />)

    const programs = await screen.findByRole('region', {
      name: 'Programs that used the most data',
    })
    const rows = within(programs).getAllByRole('listitem')
    expect(rows.map((row) => row.textContent)).toEqual([
      expect.stringContaining('chrome'),
      expect.stringContaining('steam'),
      expect.stringContaining('Everything else'),
    ])
    // Both numbers of the biggest program: the total, and the split.
    expect(within(programs).getByText('9.0 GB')).toBeInTheDocument()
    expect(within(programs).getByText('Downloaded 8.0 GB · Uploaded 1.0 GB')).toBeInTheDocument()

    const websites = await screen.findByRole('region', {
      name: 'Websites that used the most data',
    })
    expect(within(websites).getByText('www.youtube.com')).toBeInTheDocument()
    expect(within(websites).queryByText('Everything else')).not.toBeInTheDocument()
    expect(within(websites).getByText(/good guess, not a promise/)).toBeInTheDocument()
  })

  it('says when no program use was measured', async () => {
    fake.history.usage = [bucket(0)]
    renderWithProviders(<Page />)

    const programs = await screen.findByRole('region', {
      name: 'Programs that used the most data',
    })
    expect(within(programs).getByText(/No program use was measured/)).toBeInTheDocument()
    expect(within(programs).queryByRole('listitem')).not.toBeInTheDocument()
  })

  it('shows how long each device was online and what the shades mean', async () => {
    fake.history.usage = [bucket(0)]
    fake.history.devices = {
      starts: [
        new Date(Date.UTC(2026, 11, 2, 0)).toISOString(),
        new Date(Date.UTC(2026, 11, 2, 1)).toISOString(),
        new Date(Date.UTC(2026, 11, 2, 2)).toISOString(),
      ],
      watchedSeconds: [3600, 3600, 0],
      items: [
        {
          deviceId: 3,
          name: 'Anna’s phone',
          kind: 'phone',
          onlineSeconds: 6 * 3600 + 20 * 60,
          buckets: [3600, 1800, 0],
        },
        { deviceId: 4, name: 'Old tablet', kind: 'unknown', onlineSeconds: 0, buckets: [0, 0, 0] },
      ],
    }
    renderWithProviders(<Page />)

    const devices = await screen.findByRole('region', { name: 'When devices were online' })
    expect(within(devices).getByText('Online for 6 hours 20 minutes')).toBeInTheDocument()
    expect(
      within(devices).getByRole('img', { name: 'Anna’s phone: online for 6 hours 20 minutes' }),
    ).toBeInTheDocument()
    expect(within(devices).getByText('Not seen online')).toBeInTheDocument()
    expect(within(devices).getByText('SpiderRed was not running')).toBeInTheDocument()
    // Every shade of the strips is explained, not only the first and the last.
    const shades = within(devices).getByRole('list', { name: 'What the shades mean' })
    expect(within(shades).getAllByRole('listitem')).toHaveLength(5)
    expect(within(shades).getByText('Online most of the time')).toBeInTheDocument()
    expect(within(shades).getByText('Online a little')).toBeInTheDocument()
    expect(within(devices).getByText(/Tell the people you live with/)).toBeInTheDocument()
  })

  it('asks again for another range when the person picks one', async () => {
    fake.history.usage = [bucket(0, { thisPcReceivedBytes: 1000, thisPcMeasuredSeconds: 3600 })]
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    expect(await screen.findByRole('radio', { name: 'Day' })).toBeChecked()
    await user.click(screen.getByRole('radio', { name: 'Week' }))

    await waitFor(() => {
      expect(screen.getByRole('radio', { name: 'Week' })).toBeChecked()
    })
    expect(await region('This PC').findByText(/in the last 7 days\./)).toBeInTheDocument()
    expect(fake.history.requestedRanges).toContain('week')
  })

  it('keeps the range when the person clicks the one that is already picked', async () => {
    fake.history.usage = [bucket(0)]
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    const day = await screen.findByRole('radio', { name: 'Day' })
    await user.click(day)
    expect(screen.getByRole('radio', { name: 'Day' })).toBeChecked()
  })

  it('offers only the ranges that fit in the history that is kept', async () => {
    fake.settings = { ...fake.settings, historyDays: 7 }
    fake.history.usage = [bucket(0)]
    renderWithProviders(<Page initial="year" />)

    expect(await screen.findByRole('radio', { name: 'Week' })).toBeChecked()
    expect(screen.queryByRole('radio', { name: 'Month' })).not.toBeInTheDocument()
    expect(screen.queryByRole('radio', { name: 'Year' })).not.toBeInTheDocument()
    expect(screen.getByText(/keeps 1 week of history/)).toBeInTheDocument()
    expect(screen.getByText(/choose a longer time below/)).toBeInTheDocument()
    expect(fake.history.requestedRanges.every((range) => range === 'week')).toBe(true)
  })

  it('shows an error with a way to try again when the history cannot be loaded', async () => {
    fake.history.usage = [bucket(0)]
    server.use(
      http.get(api('/api/v1/history/programs'), () => problem(500, 'SpiderRed hit a problem.')),
    )
    renderWithProviders(<Page />)

    expect(await screen.findByText('SpiderRed hit a problem.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
    // The other parts still work.
    expect(screen.getByRole('region', { name: 'This PC' })).toBeInTheDocument()
  })
})

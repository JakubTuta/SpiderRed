import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { UsageBucket } from '@/api/generated/UsageBucket'
import { api, fake, problem } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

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

function region(name: string) {
  return within(screen.getByRole('region', { name }))
}

describe('The past page', () => {
  it('says that history is empty until SpiderRed has run for a while', async () => {
    fake.history.usage = [bucket(0, { watchedSeconds: 0 })]
    await renderApp('/past')

    expect(await screen.findByText('Nothing to show for this time yet')).toBeInTheDocument()
    expect(screen.getByText(/History fills in while SpiderRed runs/)).toBeInTheDocument()
    expect(screen.queryByRole('region', { name: 'Data used' })).not.toBeInTheDocument()
    expect(
      screen.queryByRole('region', { name: 'When devices were online' }),
    ).not.toBeInTheDocument()
  })

  it('shows a loading state first', async () => {
    await renderApp('/past')
    expect(screen.getAllByRole('status', { name: 'Loading' }).length).toBeGreaterThan(0)
  })

  it('writes the data used by this PC in words and says how long it was measured', async () => {
    fake.history.usage = [
      bucket(0, {
        thisPcReceivedBytes: 3_200_000_000,
        thisPcSentBytes: 410_000_000,
        thisPcMeasuredSeconds: 3600,
      }),
      bucket(1),
    ]
    await renderApp('/past')

    const card = await screen.findByRole('region', { name: 'Data used' })
    expect(
      within(card).getByText('This PC downloaded 3.2 GB and uploaded 410 MB in the last 24 hours.'),
    ).toBeInTheDocument()
    expect(within(card).getByText('Measured 1 hour of 2 hours')).toBeInTheDocument()
    expect(within(card).getByRole('heading', { name: 'The last 24 hours' })).toBeInTheDocument()
    // The bar that was not measured is explained, so a quiet-looking stretch is not read as quiet.
    expect(within(card).getByText(/Striped times were not measured/)).toBeInTheDocument()
  })

  it('switches to the whole home and says so when it could not be measured', async () => {
    fake.history.usage = [bucket(0, { thisPcReceivedBytes: 1000, thisPcMeasuredSeconds: 3600 })]
    const user = userEvent.setup()
    await renderApp('/past')

    const card = await screen.findByRole('region', { name: 'Data used' })
    await user.click(within(card).getByRole('button', { name: 'Whole home' }))

    expect(within(card).getByText(/We could not measure the whole home/)).toBeInTheDocument()
    expect(within(card).getByText(/Turn on Search my network/)).toBeInTheDocument()
    expect(within(card).queryByText(/downloaded/)).not.toBeInTheDocument()
  })

  it('shows what the router counted for the whole home', async () => {
    fake.history.usage = [
      bucket(0, {
        homeReceivedBytes: 9_000_000_000,
        homeSentBytes: 1_000_000_000,
        homeMeasuredSeconds: 3600,
      }),
    ]
    const user = userEvent.setup()
    await renderApp('/past')

    const card = await screen.findByRole('region', { name: 'Data used' })
    await user.click(within(card).getByRole('button', { name: 'Whole home' }))

    expect(
      within(card).getByText(
        'The whole home downloaded 9.0 GB and uploaded 1.0 GB in the last 24 hours.',
      ),
    ).toBeInTheDocument()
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
    await renderApp('/past')

    const programs = await screen.findByRole('region', { name: 'Top programs' })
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

    const websites = screen.getByRole('region', { name: 'Top websites' })
    expect(within(websites).getByText('YouTube')).toBeInTheDocument()
    expect(
      within(websites).getByText(
        'Also counts: rr3---sn-abc.googlevideo.com, www.youtube.com, i.ytimg.com and more',
      ),
    ).toBeInTheDocument()
    expect(within(websites).getByRole('button', { name: 'What is YouTube?' })).toBeInTheDocument()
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
    await renderApp('/past')

    const programs = await screen.findByRole('region', { name: 'Top programs' })
    const rows = within(programs).getAllByRole('listitem')
    expect(rows.map((row) => row.textContent)).toEqual([
      expect.stringContaining('chrome'),
      expect.stringContaining('steam'),
      expect.stringContaining('Everything else'),
    ])
    expect(within(programs).getByText('9.0 GB')).toBeInTheDocument()
    // The split of the biggest one is said to a screen reader on its bar.
    expect(
      within(programs).getByRole('img', { name: 'chrome: downloaded 8.0 GB, uploaded 1.0 GB' }),
    ).toBeInTheDocument()

    const websites = await screen.findByRole('region', { name: 'Top websites' })
    expect(within(websites).getByText('www.youtube.com')).toBeInTheDocument()
    expect(within(websites).queryByText('Everything else')).not.toBeInTheDocument()
    expect(within(websites).getByText(/good guess, not a promise/)).toBeInTheDocument()
  })

  it('says when no program use was measured', async () => {
    fake.history.usage = [bucket(0)]
    await renderApp('/past')

    const programs = await screen.findByRole('region', { name: 'Top programs' })
    expect(within(programs).getByText(/No program use was measured/)).toBeInTheDocument()
    expect(within(programs).queryByRole('listitem')).not.toBeInTheDocument()
  })

  it('says what the websites were used for, biggest first, with the share in words', async () => {
    fake.history.usage = [bucket(0)]
    fake.history.websites = {
      items: [],
      otherReceivedBytes: 0,
      otherSentBytes: 0,
      kinds: [
        { category: 'streaming', receivedBytes: 6_000_000_000, sentBytes: 50_000_000 },
        { category: 'updates', receivedBytes: 1_000_000_000, sentBytes: 0 },
      ],
    }
    await renderApp('/past')

    const kinds = await screen.findByRole('region', { name: 'What kind of data' })
    const bar = within(kinds).getByRole('img', { name: /What the data was used for/ })
    expect(bar).toHaveAccessibleName(/Video and music 86 percent, Updates 14 percent/)
    expect(within(kinds).getByText('Video and music')).toBeInTheDocument()
    expect(within(kinds).getByText(/Only names that SpiderRed knows are counted/)).toBeVisible()
  })

  it('shows no kinds when none of the names is known', async () => {
    fake.history.usage = [bucket(0)]
    await renderApp('/past')

    await screen.findByRole('region', { name: 'Top websites' })
    expect(screen.queryByRole('region', { name: 'What kind of data' })).not.toBeInTheDocument()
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
    await renderApp('/past')

    const devices = await screen.findByRole('region', { name: 'When devices were online' })
    expect(within(devices).getByText('Online for 6 hours 20 minutes')).toBeInTheDocument()
    expect(
      within(devices).getByRole('img', { name: 'Anna’s phone: online for 6 hours 20 minutes' }),
    ).toBeInTheDocument()
    expect(within(devices).getByRole('link', { name: 'Anna’s phone' })).toHaveAttribute(
      'href',
      '/devices/3',
    )
    expect(within(devices).getByText('Not seen online')).toBeInTheDocument()
    // Every kind of cell is named in the key.
    expect(within(devices).getByText('Online')).toBeInTheDocument()
    expect(within(devices).getByText('Away')).toBeInTheDocument()
    expect(within(devices).getByText('SpiderRed was not running')).toBeInTheDocument()
    expect(within(devices).getByText(/Tell the people you live with/)).toBeInTheDocument()
  })

  it('says how good the connection was, when it was measured', async () => {
    fake.history.usage = [bucket(0)]
    fake.qualityHistory = {
      range: 'day',
      resolution: 'hour',
      items: [
        {
          start: '2026-12-10T08:00:00Z',
          home: { samples: 100, lossPercent: 0, averageMs: 2, slowestMs: 4 },
          internet: { samples: 100, lossPercent: 5, averageMs: 20, slowestMs: 40 },
        },
      ],
    }
    await renderApp('/past')

    const quality = await screen.findByRole('region', { name: 'Connection quality' })
    expect(
      await within(quality).findByText(
        'Your router lost 0 % of the pings. The internet lost 5 % of the pings.',
      ),
    ).toBeInTheDocument()
    expect(within(quality).getByText('Counted in the last 24 hours.')).toBeInTheDocument()
  })

  it('says nothing was measured instead of drawing an empty chart of the connection', async () => {
    fake.history.usage = [bucket(0)]
    await renderApp('/past')

    const quality = await screen.findByRole('region', { name: 'Connection quality' })
    expect(within(quality).getByText(/Nothing was measured/)).toBeInTheDocument()
    expect(within(quality).getByRole('link', { name: 'Settings' })).toBeInTheDocument()
  })

  it('asks again for another range when the person picks one', async () => {
    fake.history.usage = [bucket(0, { thisPcReceivedBytes: 1000, thisPcMeasuredSeconds: 3600 })]
    const user = userEvent.setup()
    await renderApp('/past')

    expect(await screen.findByRole('button', { name: 'Day' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    await user.click(screen.getByRole('button', { name: 'Week' }))

    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Week' })).toHaveAttribute('aria-pressed', 'true')
    })
    expect(await region('Data used').findByText(/in the last 7 days\./)).toBeInTheDocument()
    expect(fake.history.requestedRanges).toContain('week')
  })

  it('shows the ranges that are longer than the history that is kept, but cannot be picked', async () => {
    fake.settings = { ...fake.settings, historyDays: 7 }
    fake.history.usage = [bucket(0)]
    await renderApp('/past?range=year')

    expect(await screen.findByRole('button', { name: 'Week' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    const month = screen.getByRole('button', { name: /^Month, longer than the 1 week/ })
    expect(month).toBeDisabled()
    expect(screen.getByRole('button', { name: /^Year, longer than/ })).toBeDisabled()
    expect(screen.getByText(/keeps 1 week of history/)).toBeInTheDocument()
    expect(fake.history.requestedRanges.every((range) => range === 'week')).toBe(true)
  })

  it('shows an error with a way to try again when a part cannot be loaded', async () => {
    fake.history.usage = [bucket(0)]
    server.use(
      http.get(api('/api/v1/history/programs'), () => problem(500, 'SpiderRed hit a problem.')),
    )
    await renderApp('/past')

    expect(await screen.findByText('SpiderRed hit a problem.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
    // The other parts still work.
    expect(screen.getByRole('region', { name: 'Data used' })).toBeInTheDocument()
  })
})

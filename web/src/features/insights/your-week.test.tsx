import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { Insight } from '@/api/generated/Insight'
import type { InsightReport } from '@/api/generated/InsightReport'
import { api, fake, initialInsights, problem } from '@/test/handlers'
import { renderApp, renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { YourWeek } from './your-week'

const WEEK = 7 * 86_400

/** A week that was watched and measured all along, with some use. */
function busyWeek(): InsightReport {
  const report = initialInsights()
  report.week.thisWeek = {
    watchedSeconds: WEEK,
    thisPc: { receivedBytes: 5_000_000_000, sentBytes: 200_000_000, measuredSeconds: WEEK },
    home: { receivedBytes: 0, sentBytes: 0, measuredSeconds: 0 },
  }
  report.week.weekBefore = {
    watchedSeconds: WEEK,
    thisPc: { receivedBytes: 3_700_000_000, sentBytes: 0, measuredSeconds: WEEK },
    home: { receivedBytes: 0, sentBytes: 0, measuredSeconds: 0 },
  }
  report.week.comparison = { kind: 'compared', percent: 41 }
  return report
}

const searchTip: Insight = {
  kind: 'searchOff',
  tone: 'tip',
  title: 'See every device at home',
  body: 'Turn on Search my network and SpiderRed asks your network who is there.',
  action: { label: 'Open Devices', page: 'devices' },
}

const newDevices: Insight = {
  kind: 'newDevices',
  tone: 'news',
  title: '2 new devices this week',
  body: 'SpiderRed saw Pixel 7 and Living room TV for the first time.',
  action: { label: 'Open Devices', page: 'devices' },
}

describe('YourWeek', () => {
  it('says the week fills in while SpiderRed runs, before it watched a day', async () => {
    renderWithProviders(<YourWeek />)

    expect(await screen.findByText('Your week fills in while SpiderRed runs.')).toBeInTheDocument()
    expect(screen.getByRole('region', { name: 'Your week' })).toBeInTheDocument()
    expect(screen.getByText(/25 Nov – 1 Dec/)).toBeInTheDocument()
    expect(screen.getByText('Nothing needs your attention right now.')).toBeInTheDocument()
  })

  it('sums the week up for this PC and compares it with the week before', async () => {
    fake.insights = busyWeek()
    renderWithProviders(<YourWeek />)

    const pc = await screen.findByRole('group', { name: 'This PC' })
    expect(within(pc).getByText('5.2 GB')).toBeInTheDocument()
    expect(within(pc).getByText(/Downloaded 5.0 GB · Uploaded 200 MB/)).toBeInTheDocument()
    expect(
      within(pc).getByText(/That is about 41% more than the week before\./),
    ).toBeInTheDocument()
    const running = screen.getByRole('group', { name: 'SpiderRed was running' })
    expect(within(running).getByText('100%')).toBeInTheDocument()
    expect(within(running).getByText('Watched for 7 days of 7 days.')).toBeInTheDocument()
  })

  it('says why there is nothing to compare with', async () => {
    fake.insights = busyWeek()
    fake.insights.week.comparison = { kind: 'notKept' }
    const { unmount } = renderWithProviders(<YourWeek />)
    expect(await screen.findByText(/SpiderRed keeps one week of history/)).toBeInTheDocument()
    unmount()

    fake.insights.week.comparison = { kind: 'tooLittleMeasured' }
    renderWithProviders(<YourWeek />)
    expect(await screen.findByText(/not enough from the week before/)).toBeInTheDocument()
  })

  it('says calmly that this PC could not be counted without the helper', async () => {
    fake.insights = busyWeek()
    fake.insights.week.thisWeek.thisPc.measuredSeconds = 0
    renderWithProviders(<YourWeek />)

    const pc = await screen.findByRole('group', { name: 'This PC' })
    expect(within(pc).getByText('Not measured')).toBeInTheDocument()
    expect(within(pc).getByText(/could not count this PC/)).toBeInTheDocument()
  })

  it('names the devices that joined and the whole home when the router counted it', async () => {
    fake.insights = busyWeek()
    fake.insights.week.newDevices = ['Pixel 7', 'Living room TV']
    fake.insights.week.newDeviceCount = 3
    fake.insights.week.thisWeek.home = {
      receivedBytes: 20_000_000_000,
      sentBytes: 1_000_000_000,
      measuredSeconds: WEEK,
    }
    renderWithProviders(<YourWeek />)

    const devices = await screen.findByRole('group', { name: 'New devices' })
    expect(within(devices).getByText('3')).toBeInTheDocument()
    expect(within(devices).getByText('Pixel 7, Living room TV and more')).toBeInTheDocument()
    const home = screen.getByRole('group', { name: 'Whole home' })
    expect(within(home).getByText('21.0 GB')).toBeInTheDocument()
    expect(within(home).getByText('Counted by your router.')).toBeInTheDocument()
  })

  it('lists what is worth a look inside Your week', async () => {
    fake.insights = busyWeek()
    fake.insights.items = [newDevices]
    // The Past page shows nothing until SpiderRed has watched for a while.
    fake.history.usage = [
      {
        start: '2026-12-02T00:00:00Z',
        watchedSeconds: 3600,
        thisPcReceivedBytes: 0,
        thisPcSentBytes: 0,
        thisPcMeasuredSeconds: 0,
        homeReceivedBytes: 0,
        homeSentBytes: 0,
        homeMeasuredSeconds: 0,
      },
    ]
    await renderApp('/past')

    const week = await screen.findByRole('region', { name: 'Your week' })
    expect(
      await within(week).findByRole('heading', { name: '2 new devices this week' }),
    ).toBeInTheDocument()
    expect(within(week).getByText('News')).toBeInTheDocument()
  })

  it('lists what is worth a look, with a label so the tone is never only a color', async () => {
    fake.insights = busyWeek()
    fake.insights.items = [newDevices, searchTip]
    await renderApp('/')

    const list = await screen.findByRole('region', { name: 'Worth a look this week' })
    expect(await within(list).findAllByRole('listitem')).toHaveLength(2)
    expect(within(list).getByText('News')).toBeInTheDocument()
    expect(within(list).getByText('Tip')).toBeInTheDocument()
    expect(
      within(list).getByRole('heading', { name: '2 new devices this week' }),
    ).toBeInTheDocument()
    expect(screen.queryByText('Nothing needs your attention right now.')).not.toBeInTheDocument()
  })

  it('links an insight to the page it is about', async () => {
    fake.insights = busyWeek()
    fake.insights.items = [searchTip]
    const user = userEvent.setup()
    await renderApp('/')

    await user.click(await screen.findByRole('link', { name: 'Open Devices' }))

    expect(await screen.findByRole('switch', { name: 'Search my network' })).toBeInTheDocument()
  })

  it('shows an error with a way to try again', async () => {
    server.use(http.get(api('/api/v1/insights'), () => problem(500, 'SpiderRed hit a problem.')))
    renderWithProviders(<YourWeek />)

    expect(await screen.findByText('SpiderRed hit a problem.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
    expect(screen.queryByText('Your week fills in while SpiderRed runs.')).not.toBeInTheDocument()
  })
})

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
  action: { label: 'Open Settings', page: 'settings' },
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
    expect(screen.getByRole('heading', { name: 'Your week' })).toBeInTheDocument()
    expect(screen.getByText('25 Nov – 1 Dec')).toBeInTheDocument()
    expect(screen.getByText('Nothing needs your attention right now.')).toBeInTheDocument()
  })

  it('sums the week up in words and compares it with the week before', async () => {
    fake.insights = busyWeek()
    renderWithProviders(<YourWeek />)

    expect(await screen.findByText('This PC used 5.2 GB')).toBeInTheDocument()
    expect(screen.getByText('Downloaded 5.0 GB · Uploaded 200 MB')).toBeInTheDocument()
    expect(screen.getByText('That is about 41% more than the week before.')).toBeInTheDocument()
    expect(screen.getByText('SpiderRed watched for 7 days of these 7 days.')).toBeInTheDocument()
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

    expect(await screen.findByText(/could not count this PC/)).toBeInTheDocument()
    expect(screen.queryByText(/This PC used/)).not.toBeInTheDocument()
  })

  it('lists the busiest programs and websites, with common names', async () => {
    fake.insights = busyWeek()
    fake.insights.week.topPrograms = [
      {
        name: 'msedge',
        receivedBytes: 3_000_000_000,
        sentBytes: 0,
        about: {
          title: 'Microsoft Edge',
          category: 'browser',
          explanation: 'A web browser.',
          madeBy: 'Microsoft',
          source: 'directory',
        },
        includes: [],
      },
      {
        name: 'hellotool',
        receivedBytes: 1_000_000_000,
        sentBytes: 0,
        about: {
          title: 'Hello Greeter',
          category: null,
          explanation: null,
          madeBy: null,
          source: 'programFile',
        },
        includes: [],
      },
    ]
    fake.insights.week.topWebsites = [
      { name: 'YouTube', receivedBytes: 2_000_000_000, sentBytes: 0, about: null, includes: [] },
    ]
    renderWithProviders(<YourWeek />)

    const programs = await screen.findByRole('list', { name: 'Programs that used the most data' })
    expect(
      within(programs)
        .getAllByRole('listitem')
        .map((item) => item.textContent),
    ).toEqual([
      'Microsoft Edge3.0 GB',
      // A program that only describes itself keeps its file name.
      'hellotool1.0 GB',
    ])
    const websites = screen.getByRole('list', { name: 'Websites that used the most data' })
    expect(within(websites).getByText('YouTube')).toBeInTheDocument()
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

    expect(
      await screen.findByText('3 new devices joined: Pixel 7, Living room TV and more.'),
    ).toBeInTheDocument()
    expect(screen.getByText(/Your whole home used 21.0 GB/)).toBeInTheDocument()
  })

  it('lists what is worth a look, with a label so the tone is never only a color', async () => {
    fake.insights = busyWeek()
    fake.insights.items = [newDevices, searchTip]
    await renderApp('/')

    const list = await screen.findByRole('region', { name: 'Worth a look' })
    expect(within(list).getAllByRole('listitem')).toHaveLength(2)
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

    await user.click(await screen.findByRole('link', { name: 'Open Settings' }))

    expect(await screen.findByRole('switch', { name: 'Search my network' })).toBeInTheDocument()
  })

  it('shows an error with a way to try again', async () => {
    server.use(http.get(api('/api/v1/insights'), () => problem(500, 'SpiderRed hit a problem.')))
    renderWithProviders(<YourWeek />)

    expect(await screen.findByText('SpiderRed hit a problem.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
    expect(screen.queryByText('Your week fills in while SpiderRed runs.')).not.toBeInTheDocument()
  })

  it('comes first on the Overview, before the network', async () => {
    await renderApp('/')

    const week = await screen.findByRole('heading', { name: 'Your week' })
    const network = await screen.findByRole('heading', { name: 'Your network' })
    expect(week.compareDocumentPosition(network) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })
})

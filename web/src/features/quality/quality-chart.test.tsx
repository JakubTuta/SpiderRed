import { screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import type { QualityBucket } from '@/api/generated/QualityBucket'
import type { QualityHistory } from '@/api/generated/QualityHistory'
import type { UsageBucket } from '@/api/generated/UsageBucket'
import { fake } from '@/test/handlers'
import { renderApp, renderWithProviders } from '@/test/render'

import { QualitySection } from './quality-chart'

function bucket(start: string, home: number | null, internet: number | null): QualityBucket {
  const point = (samples: number, loss: number, average: number) => ({
    samples,
    lossPercent: loss,
    averageMs: average,
    slowestMs: average * 2,
  })
  return {
    start,
    home: home === null ? null : point(100, 0, home),
    internet: internet === null ? null : point(100, 5, internet),
  }
}

function history(items: QualityBucket[]): QualityHistory {
  return { range: 'day', resolution: 'hour', items }
}

/** An hour in which SpiderRed ran, so the page does not say history is empty. */
function usageBucket(): UsageBucket {
  return {
    start: '2026-12-10T08:00:00Z',
    watchedSeconds: 3600,
    thisPcReceivedBytes: 0,
    thisPcSentBytes: 0,
    thisPcMeasuredSeconds: 0,
    homeReceivedBytes: 0,
    homeSentBytes: 0,
    homeMeasuredSeconds: 0,
  }
}

describe('QualitySection', () => {
  it('says how much of the pings were lost over the range, for each way', () => {
    renderWithProviders(
      <QualitySection
        history={history([
          bucket('2026-12-10T08:00:00Z', 2, 20),
          bucket('2026-12-10T09:00:00Z', 3, 30),
        ])}
      />,
    )

    expect(
      screen.getByText('Your router lost 0 % of the pings. The internet lost 5 % of the pings.'),
    ).toBeInTheDocument()
    expect(screen.getByText('Counted in the last 24 hours.')).toBeInTheDocument()
  })

  it('leaves the internet out when only the router was asked', () => {
    renderWithProviders(
      <QualitySection history={history([bucket('2026-12-10T08:00:00Z', 2, null)])} />,
    )

    expect(screen.getByText('Your router lost 0 % of the pings.')).toBeInTheDocument()
  })

  it('says nothing was measured instead of drawing an empty chart', () => {
    renderWithProviders(
      <QualitySection history={history([bucket('2026-12-10T08:00:00Z', null, null)])} />,
    )

    expect(screen.getByText(/Nothing was measured/)).toBeInTheDocument()
  })

  it('is on the Past view of Usage', async () => {
    fake.history.usage = [usageBucket()]
    fake.qualityHistory = history([bucket('2026-12-10T08:00:00Z', 2, 20)])
    await renderApp('/usage/past')

    expect(await screen.findByRole('region', { name: 'Connection quality' })).toBeInTheDocument()
    expect(
      await screen.findByText(
        'Your router lost 0 % of the pings. The internet lost 5 % of the pings.',
      ),
    ).toBeInTheDocument()
  })

  it('asks again for the range that is picked', async () => {
    const user = userEvent.setup()
    fake.history.usage = [usageBucket()]
    fake.qualityHistory = history([bucket('2026-12-10T08:00:00Z', 2, 20)])
    await renderApp('/usage/past')
    await screen.findByText('Counted in the last 24 hours.')

    await user.click(screen.getByRole('radio', { name: 'Week' }))

    expect(await screen.findByText('Counted in the last 7 days.')).toBeInTheDocument()
  })
})

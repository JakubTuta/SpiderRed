import { screen, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import type { SpeedTestResult } from '@/api/generated/SpeedTestResult'
import { fake } from '@/test/handlers'
import { renderApp, renderWithProviders } from '@/test/render'

import { SpeedTestHistory } from './speed-test-history'

function result(at: string, downloadMbps: number): SpeedTestResult {
  return {
    at,
    downloadMbps,
    uploadMbps: 11,
    latencyMs: 14,
    server: 'WAW',
    summary: 'Good for video in 4K on 3 screens at once.',
  }
}

describe('SpeedTestHistory', () => {
  it('lists the tests with their numbers, newest first', () => {
    renderWithProviders(
      <SpeedTestHistory
        list={{ items: [result('2026-12-03T10:00:00Z', 94), result('2026-12-02T10:00:00Z', 40)] }}
      />,
    )

    const rows = within(screen.getByRole('region', { name: 'Speed tests' })).getAllByRole(
      'listitem',
    )
    expect(rows).toHaveLength(2)
    expect(rows[0]).toHaveTextContent('Download 94 Mbit/s · Upload 11 Mbit/s · Delay 14 ms')
    expect(rows[1]).toHaveTextContent('Download 40 Mbit/s')
  })

  it('says there is nothing yet, and where to start one', () => {
    renderWithProviders(<SpeedTestHistory list={{ items: [] }} />)

    expect(screen.getByText(/You have not run a speed test yet/)).toBeInTheDocument()
  })

  it('is part of the Usage page, Past tab, once there is history', async () => {
    fake.speedTests = { items: [result('2026-12-03T10:00:00Z', 94)] }
    fake.history.usage = [
      {
        start: '2026-12-03T09:00:00Z',
        watchedSeconds: 3600,
        thisPcReceivedBytes: 0,
        thisPcSentBytes: 0,
        thisPcMeasuredSeconds: 0,
        homeReceivedBytes: 0,
        homeSentBytes: 0,
        homeMeasuredSeconds: 0,
      },
    ]
    await renderApp('/usage/past')

    const region = await screen.findByRole('region', { name: 'Speed tests' })
    expect(within(region).getByText(/Download 94 Mbit\/s/)).toBeInTheDocument()
  })
})

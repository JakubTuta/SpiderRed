import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, fake, problem, runningLookupSensor } from '@/test/handlers'
import { renderApp, renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { DeviceLookupsCard } from './device-lookups'

describe('DeviceLookupsCard', () => {
  it('says it is loading while the settings are not here yet', () => {
    renderWithProviders(<DeviceLookupsCard />)

    expect(screen.getByRole('status', { name: 'Loading' })).toBeInTheDocument()
  })

  it('says so when the settings could not be loaded, and can try again', async () => {
    server.use(
      http.get(api('/api/v1/settings'), () => problem(500, 'The settings are not available.')),
    )
    renderWithProviders(<DeviceLookupsCard />)

    expect(await screen.findByText('The settings are not available.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })
})

/** The sensor works, one phone asked, and a TV did not. */
function withDevices(): void {
  const [router, thisPc, unnamed] = fake.devices
  fake.devices = [
    ...(router && thisPc && unnamed ? [router, thisPc] : fake.devices),
    ...(unnamed
      ? [
          {
            ...unnamed,
            id: 5,
            mac: 'aa:bb:cc:00:00:05',
            name: 'Mia phone',
            ips: ['192.168.18.120'],
          },
        ]
      : []),
  ]
  fake.settings = { ...fake.settings, dnsSensor: true }
  fake.lookups.status = { ...runningLookupSensor(), lookupsLastHour: 42 }
  fake.lookups.devices = {
    items: [{ deviceId: 5, name: 'Mia phone', kind: 'phone', lookups: 120 }],
    totalLookups: 150,
    measuredSeconds: 86_400,
  }
  fake.lookups.names = {
    5: {
      items: [
        { name: 'www.example.com', lookups: 90, blocked: 0, about: null, includes: [] },
        { name: 'cdn.example.net', lookups: 20, blocked: 12, about: null, includes: [] },
      ],
      otherLookups: 10,
    },
  }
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
}

describe('What devices looked up, on The past', () => {
  it('is left out while the home name server is off', async () => {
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

    await screen.findByRole('region', { name: 'Data used' })
    expect(screen.queryByRole('region', { name: 'What devices looked up' })).not.toBeInTheDocument()
  })

  it('lists the devices that looked up the most, and their names on request', async () => {
    withDevices()
    const user = userEvent.setup()
    await renderApp('/past')

    const card = await screen.findByRole('region', { name: 'What devices looked up' })
    expect(await within(card).findByText('120 lookups')).toBeInTheDocument()
    expect(
      within(card).getByText(/30 more lookups came from this PC, your router/),
    ).toBeInTheDocument()

    await user.click(
      within(card).getByRole('button', { name: 'Show names looked up by Mia phone' }),
    )

    expect(await within(card).findByText('www.example.com')).toBeInTheDocument()
    expect(within(card).getByText('90 lookups')).toBeInTheDocument()
    expect(within(card).getByText('cdn.example.net')).toBeInTheDocument()
    expect(within(card).getByText('20 lookups, 12 blocked')).toBeInTheDocument()
    expect(
      within(card).getByText(/10 more lookups for names that are asked for less/),
    ).toBeVisible()

    await user.click(
      within(card).getByRole('button', { name: 'Hide names looked up by Mia phone' }),
    )
    expect(within(card).queryByText('www.example.com')).not.toBeInTheDocument()
  })

  it('offers to block a name for the device that asked for it', async () => {
    withDevices()
    const user = userEvent.setup()
    await renderApp('/past')

    const card = await screen.findByRole('region', { name: 'What devices looked up' })
    await user.click(
      await within(card).findByRole('button', { name: 'Show names looked up by Mia phone' }),
    )
    await user.click(
      await within(card).findByRole('button', { name: 'Block www.example.com for Mia phone' }),
    )

    // The name and the device are already chosen, so it opens at "When?".
    const dialog = await screen.findByRole('dialog', { name: 'When?' })
    expect(within(dialog).getByText('Stop www.example.com for Mia phone')).toBeVisible()
  })

  it('asks for another time and never for a range of minutes', async () => {
    withDevices()
    const user = userEvent.setup()
    await renderApp('/past')

    const card = await screen.findByRole('region', { name: 'What devices looked up' })
    await within(card).findByText('120 lookups')
    expect(within(card).queryByRole('button', { name: 'Hour' })).not.toBeInTheDocument()

    await user.click(within(card).getByRole('button', { name: 'Week' }))

    await waitFor(() => {
      expect(fake.lookups.requestedRanges).toContain('week')
    })
    expect(fake.lookups.requestedRanges).not.toContain('hour')
  })

  it('says nothing was saved yet when no device has asked', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = runningLookupSensor()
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

    expect(await screen.findByText(/No lookups were saved in the last 24 hours yet/)).toBeVisible()
  })
})

import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, fake, problem, runningLookupSensor } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { LookupsPage } from './lookups-page'

/** The sensor works, one phone asked, and a TV did not. */
function withDevices(): void {
  fake.settings = { ...fake.settings, dnsSensor: true }
  fake.lookups.status = {
    ...runningLookupSensor(),
    lookupsLastHour: 42,
    lastLookupAt: new Date(Date.now() - 5 * 60_000).toISOString(),
    coverage: {
      devicesOnline: 2,
      using: [{ id: 5, name: 'Mia phone', kind: 'phone' }],
      notUsing: [{ id: 6, name: 'Living room TV', kind: 'tv' }],
      encryptedDns: [{ id: 5, name: 'Mia phone', kind: 'phone' }],
      measuredSeconds: 86_400,
    },
  }
  fake.lookups.devices = {
    items: [{ deviceId: 5, name: 'Mia phone', kind: 'phone', lookups: 120 }],
    totalLookups: 150,
    measuredSeconds: 86_400,
  }
  fake.lookups.names = {
    5: {
      items: [
        { name: 'www.example.com', lookups: 90, about: null, includes: [] },
        { name: 'cdn.example.net', lookups: 20, about: null, includes: [] },
      ],
      otherLookups: 10,
    },
  }
}

describe('LookupsPage', () => {
  it('offers to set it up while it is off, and shows nothing else', async () => {
    renderWithProviders(<LookupsPage />)

    expect(await screen.findByRole('heading', { name: 'Name lookups' })).toBeInTheDocument()
    expect(await screen.findByText('Off. Devices ask their own name server.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Set up…' })).toBeInTheDocument()
    expect(
      screen.queryByRole('region', { name: 'Which devices ask this PC' }),
    ).not.toBeInTheDocument()
  })

  it('opens the setup steps from the button', async () => {
    const user = userEvent.setup()
    renderWithProviders(<LookupsPage />)

    await user.click(await screen.findByRole('button', { name: 'Set up…' }))

    const dialog = await screen.findByRole('dialog', { name: 'Before you start' })
    expect(within(dialog).getByText('Step 1 of 4')).toBeInTheDocument()
  })

  it('shows where devices must ask, and how many did', async () => {
    withDevices()
    renderWithProviders(<LookupsPage />)

    expect(
      await screen.findByText('Working. Devices at home can ask this PC for names.'),
    ).toBeInTheDocument()
    expect(screen.getByText('192.168.18.110')).toBeInTheDocument()
    expect(screen.getByText('192.168.18.1')).toBeInTheDocument()
    expect(screen.getByText('42')).toBeInTheDocument()
    expect(screen.getByText('5 minutes ago')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Show the setup steps' })).toBeInTheDocument()
  })

  it('says it has not heard from another device yet', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = runningLookupSensor()
    renderWithProviders(<LookupsPage />)

    expect(await screen.findByText('None yet')).toBeInTheDocument()
  })

  it('says why it is not working', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = {
      ...runningLookupSensor(),
      state: 'stopped',
      problem: 'firewall',
      answering: null,
    }
    renderWithProviders(<LookupsPage />)

    expect(await screen.findByText(/Windows would not let SpiderRed open the way in/)).toBeVisible()
    expect(screen.getByText(/Devices use their backup name server/)).toBeVisible()
  })

  it('lists what is good to know, and nothing that SpiderRed cannot tell', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    const status = runningLookupSensor()
    status.checks = { ...status.checks, hasBattery: true, backupNameServer: false }
    fake.lookups.status = status
    renderWithProviders(<LookupsPage />)

    expect(await screen.findByText('Good to know')).toBeInTheDocument()
    expect(screen.getByText(/runs on a battery/)).toBeInTheDocument()
    expect(screen.getByText(/There is no backup name server/)).toBeInTheDocument()
    expect(screen.queryByText(/IPv6/)).not.toBeInTheDocument()
  })

  it('shows which devices asked and which did not', async () => {
    withDevices()
    renderWithProviders(<LookupsPage />)

    const coverage = await screen.findByRole('region', { name: 'Which devices ask this PC' })
    expect(within(coverage).getByText('1 of 2 online devices asked this PC.')).toBeInTheDocument()
    expect(within(coverage).getByText('Asked this PC')).toBeInTheDocument()
    expect(within(coverage).getByText('Did not ask')).toBeInTheDocument()
    expect(within(coverage).getByText('Living room TV')).toBeInTheDocument()
    expect(within(coverage).getByText('May go around this PC')).toBeInTheDocument()
    expect(within(coverage).queryByText(/has only been on for/)).not.toBeInTheDocument()
  })

  it('says a device may not have asked yet when the name server has only just started', async () => {
    withDevices()
    fake.lookups.status.coverage.measuredSeconds = 600
    renderWithProviders(<LookupsPage />)

    expect(
      await screen.findByText(/has only been on for 10 minutes in the last day/),
    ).toBeInTheDocument()
  })

  it('lists the devices that looked up the most, and their names on request', async () => {
    withDevices()
    const user = userEvent.setup()
    renderWithProviders(<LookupsPage />)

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
    renderWithProviders(<LookupsPage />)

    const card = await screen.findByRole('region', { name: 'What devices looked up' })
    await user.click(
      await within(card).findByRole('button', { name: 'Show names looked up by Mia phone' }),
    )
    await user.click(
      await within(card).findByRole('button', { name: 'Block www.example.com for Mia phone' }),
    )

    const dialog = await screen.findByRole('dialog', { name: 'Block websites?' })
    expect(within(dialog).getByRole('textbox', { name: 'Website names' })).toHaveValue(
      'www.example.com',
    )
    expect(within(dialog).getByRole('radio', { name: 'Only Mia phone' })).toBeChecked()
    await user.click(within(dialog).getByRole('button', { name: 'Block them' }))

    expect(await within(dialog).findByText(/blocked for Mia phone/)).toBeInTheDocument()
    expect(fake.rules.rules[0]?.subject).toMatchObject({
      kind: 'websites',
      names: ['www.example.com'],
    })
  })

  it('asks for another time and never for a range of minutes', async () => {
    withDevices()
    const user = userEvent.setup()
    renderWithProviders(<LookupsPage />)

    const card = await screen.findByRole('region', { name: 'What devices looked up' })
    await within(card).findByText('120 lookups')
    expect(within(card).queryByRole('radio', { name: 'Hour' })).not.toBeInTheDocument()

    await user.click(within(card).getByRole('radio', { name: 'Week' }))

    await waitFor(() => {
      expect(fake.lookups.requestedRanges).toContain('week')
    })
    expect(fake.lookups.requestedRanges).not.toContain('hour')
  })

  it('says nothing was saved yet when no device has asked', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = runningLookupSensor()
    renderWithProviders(<LookupsPage />)

    expect(await screen.findByText(/No lookups were saved in the last 24 hours yet/)).toBeVisible()
  })

  it('says it could not load when the helper does not answer', async () => {
    server.use(http.get(api('/api/v1/lookups'), () => problem(500, 'Boom')))
    renderWithProviders(<LookupsPage />)

    expect(await screen.findByText('We could not load this')).toBeInTheDocument()
    expect(screen.getByText('Boom')).toBeInTheDocument()
  })
})

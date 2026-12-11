import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, fake, problem, runningLookupSensor } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { NameServerCard } from './name-server-card'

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
        { name: 'www.example.com', lookups: 90, blocked: 0, about: null, includes: [] },
        { name: 'cdn.example.net', lookups: 20, blocked: 0, about: null, includes: [] },
      ],
      otherLookups: 10,
    },
  }
}

describe('NameServerCard', () => {
  it('offers the setup guide while it is off, and shows nothing else', async () => {
    renderWithProviders(<NameServerCard />)

    expect(
      await screen.findByText(/^Off\. Devices ask their own name server\./),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Open the setup guide' })).toBeInTheDocument()
    expect(await screen.findByRole('switch', { name: 'Home name server' })).not.toBeChecked()
    expect(screen.queryByText('Which devices ask this PC?')).not.toBeInTheDocument()
  })

  it('opens the setup steps instead of switching the name server on by itself', async () => {
    const user = userEvent.setup()
    renderWithProviders(<NameServerCard />)

    await user.click(await screen.findByRole('button', { name: 'Open the setup guide' }))

    const dialog = await screen.findByRole('dialog', { name: 'Before you start' })
    expect(within(dialog).getByText('Step 1 of 4')).toBeInTheDocument()
    expect(fake.settings.dnsSensor).toBe(false)
  })

  it('shows where devices must ask, and how many did', async () => {
    withDevices()
    renderWithProviders(<NameServerCard />)

    expect(
      await screen.findByText('Working. Devices at home can ask this PC for names.'),
    ).toBeInTheDocument()
    expect(screen.getByText('192.168.18.110')).toBeInTheDocument()
    expect(screen.getByText('192.168.18.1')).toBeInTheDocument()
    expect(screen.getByText('42 lookups in the last hour')).toBeInTheDocument()
    expect(screen.getByText('5 minutes ago')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Open the setup guide' })).toBeInTheDocument()
  })

  it('lists which devices ask this PC, which do not and which may go around it', async () => {
    withDevices()
    const user = userEvent.setup()
    renderWithProviders(<NameServerCard />)

    await user.click(await screen.findByRole('button', { name: 'Which devices ask this PC?' }))

    expect(await screen.findByText('1 of 2 online devices asked this PC.')).toBeInTheDocument()
    expect(
      within(screen.getByRole('list', { name: 'Asked this PC' })).getByText('Mia phone'),
    ).toBeVisible()
    expect(
      within(screen.getByRole('list', { name: 'Did not ask' })).getByText('Living room TV'),
    ).toBeVisible()
    expect(
      within(screen.getByRole('list', { name: 'May go around this PC' })).getByText('Mia phone'),
    ).toBeVisible()
  })

  it('says it has not heard from another device yet', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = runningLookupSensor()
    renderWithProviders(<NameServerCard />)

    expect(await screen.findByText('None from another device yet')).toBeInTheDocument()
  })

  it('says why it is not working', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = {
      ...runningLookupSensor(),
      state: 'stopped',
      problem: 'firewall',
      answering: null,
    }
    renderWithProviders(<NameServerCard />)

    expect(await screen.findByText(/Windows would not let SpiderRed open the way in/)).toBeVisible()
    expect(screen.getByText(/Devices use their backup name server/)).toBeVisible()
  })

  it('lists what is good to know, and nothing that SpiderRed cannot tell', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    const status = runningLookupSensor()
    status.checks = { ...status.checks, hasBattery: true, backupNameServer: false }
    fake.lookups.status = status
    renderWithProviders(<NameServerCard />)

    expect(await screen.findByText(/runs on a battery/)).toBeInTheDocument()
    expect(screen.getByText(/There is no backup name server/)).toBeInTheDocument()
    expect(screen.queryByText(/IPv6/)).not.toBeInTheDocument()
  })

  it('switches the home name server off again and keeps the setup guide', async () => {
    withDevices()
    const user = userEvent.setup()
    renderWithProviders(<NameServerCard />)

    const home = await screen.findByRole('switch', { name: 'Home name server' })
    expect(home).toBeChecked()
    expect(screen.getByText(/change your router back too/)).toBeInTheDocument()
    await user.click(home)

    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Home name server' })).not.toBeChecked()
    })
    expect(fake.settings.dnsSensor).toBe(false)
    expect(screen.getByRole('button', { name: 'Open the setup guide' })).toBeInTheDocument()
  })

  it('leaves the home name server to an administrator', async () => {
    withDevices()
    fake.blocking = { ...fake.blocking, canChange: false }
    renderWithProviders(<NameServerCard />)

    const home = await screen.findByRole('switch', { name: 'Home name server' })
    await waitFor(() => {
      expect(home).toBeDisabled()
    })
    expect(screen.getByText(/Only a Windows administrator can change this/)).toBeInTheDocument()
  })

  it('says why it could not save the choice', async () => {
    withDevices()
    server.use(
      http.patch(api('/api/v1/settings'), () => problem(403, 'Only an administrator can do this.')),
    )
    const user = userEvent.setup()
    renderWithProviders(<NameServerCard />)

    await user.click(await screen.findByRole('switch', { name: 'Home name server' }))

    expect(await screen.findByRole('alert')).toHaveTextContent('Only an administrator can do this.')
    expect(screen.getByRole('switch', { name: 'Home name server' })).toBeChecked()
  })

  it('says it could not load when the helper does not answer', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    server.use(http.get(api('/api/v1/lookups'), () => problem(500, 'Boom')))
    renderWithProviders(<NameServerCard />)

    expect(await screen.findByText('We could not load this')).toBeInTheDocument()
    expect(screen.getByText('Boom')).toBeInTheDocument()
  })
})

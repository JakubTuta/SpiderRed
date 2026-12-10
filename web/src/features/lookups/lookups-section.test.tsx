import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { fake, runningLookupSensor } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'

import { LookupsSection } from './lookups-section'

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
        { name: 'cdn.example.net', lookups: 20, blocked: 12, about: null, includes: [] },
      ],
      otherLookups: 10,
    },
  }
}

describe('LookupsSection', () => {
  it('shows which devices asked and which did not', async () => {
    withDevices()
    renderWithProviders(<LookupsSection />)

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
    renderWithProviders(<LookupsSection />)

    expect(
      await screen.findByText(/has only been on for 10 minutes in the last day/),
    ).toBeInTheDocument()
  })

  it('lists the devices that looked up the most, and their names on request', async () => {
    withDevices()
    const user = userEvent.setup()
    renderWithProviders(<LookupsSection />)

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
    renderWithProviders(<LookupsSection />)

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

  it('fills the form with the names of a service, not with the words that stand for it', async () => {
    withDevices()
    fake.lookups.names[5] = {
      items: [
        {
          name: 'YouTube',
          lookups: 40,
          blocked: 0,
          about: null,
          includes: ['rr3---sn-abc.googlevideo.com', 'www.youtube.com'],
        },
      ],
      otherLookups: 0,
    }
    const user = userEvent.setup()
    renderWithProviders(<LookupsSection />)

    const card = await screen.findByRole('region', { name: 'What devices looked up' })
    await user.click(
      await within(card).findByRole('button', { name: 'Show names looked up by Mia phone' }),
    )
    await user.click(
      await within(card).findByRole('button', { name: 'Block YouTube for Mia phone' }),
    )

    const dialog = await screen.findByRole('dialog', { name: 'Block websites?' })
    expect(within(dialog).getByRole('textbox', { name: 'Website names' })).toHaveValue(
      'rr3---sn-abc.googlevideo.com, www.youtube.com',
    )
  })

  it('asks for another time and never for a range of minutes', async () => {
    withDevices()
    const user = userEvent.setup()
    renderWithProviders(<LookupsSection />)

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
    renderWithProviders(<LookupsSection />)

    expect(await screen.findByText(/No lookups were saved in the last 24 hours yet/)).toBeVisible()
  })
})

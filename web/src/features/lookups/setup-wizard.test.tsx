import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { fake } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'

import { SetupWizard } from './setup-wizard'

async function findStep(title: string): Promise<HTMLElement> {
  return screen.findByRole('dialog', { name: title })
}

function open(onOpenChange = vi.fn()) {
  renderWithProviders(<SetupWizard open onOpenChange={onOpenChange} />)
  return onOpenChange
}

describe('the setup steps', () => {
  it('starts by saying what it does, what it never does and who to tell', async () => {
    open()

    const dialog = await findStep('Before you start')
    expect(within(dialog).getByText('Step 1 of 4')).toBeInTheDocument()
    // The steps appear once the state of the name server is known.
    expect(
      await within(dialog).findByText(/never reads what a device sends or receives/),
    ).toBeVisible()
    expect(within(dialog).getByText(/Please tell the people you live with/)).toBeVisible()
    expect(within(dialog).queryByRole('button', { name: 'Back' })).not.toBeInTheDocument()
  })

  it('waits at step 2 until the name server works', async () => {
    const user = userEvent.setup()
    open()

    await user.click(
      within(await findStep('Before you start')).getByRole('button', { name: 'Next' }),
    )
    const dialog = await findStep('Turn it on')
    expect(within(dialog).getByText('Step 2 of 4')).toBeInTheDocument()
    expect(within(dialog).getByRole('button', { name: 'Next' })).toBeDisabled()

    await user.click(within(dialog).getByRole('button', { name: 'Turn on the home name server' }))

    await waitFor(() => {
      expect(within(dialog).getByRole('button', { name: 'Next' })).toBeEnabled()
    })
    expect(fake.settings.dnsSensor).toBe(true)
    expect(
      within(dialog).getByText('Working. Devices at home can ask this PC for names.'),
    ).toBeInTheDocument()
  })

  it('says so when the background helper is missing', async () => {
    fake.lookups.turnOn = 'needsHelper'
    const user = userEvent.setup()
    open()

    await user.click(
      within(await findStep('Before you start')).getByRole('button', { name: 'Next' }),
    )
    const dialog = await findStep('Turn it on')
    await user.click(within(dialog).getByRole('button', { name: 'Turn on the home name server' }))

    expect(await within(dialog).findByText('We could not turn it on')).toBeInTheDocument()
    expect(
      within(dialog).getByText(/only works while the SpiderRed background helper runs/),
    ).toBeVisible()
    expect(within(dialog).getByRole('button', { name: 'Next' })).toBeDisabled()
    expect(fake.settings.dnsSensor).toBe(false)
  })

  it('says what to do, and lets the person leave, when the helper is not running', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = { ...fake.lookups.status, state: 'needsService' }
    const user = userEvent.setup()
    const onOpenChange = open()

    await user.click(
      within(await findStep('Before you start')).getByRole('button', { name: 'Next' }),
    )
    const dialog = await findStep('Turn it on')

    expect(
      await within(dialog).findByText(/background helper is not running, so this cannot work yet/),
    ).toBeVisible()
    expect(within(dialog).getByRole('button', { name: 'Next' })).toBeDisabled()
    await user.click(within(dialog).getByRole('button', { name: 'Finish later' }))
    expect(onOpenChange).toHaveBeenCalledWith(false)
  })

  it('does not say the router is at the router when its address is not known', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = {
      ...fake.lookups.status,
      state: 'running',
      address: '192.168.18.110',
      backup: null,
      answering: true,
    }
    const user = userEvent.setup()
    open()

    await user.click(
      within(await findStep('Before you start')).getByRole('button', { name: 'Next' }),
    )
    await user.click(
      await within(await findStep('Turn it on')).findByRole('button', { name: 'Next' }),
    )
    const dialog = await findStep('Tell your router')

    expect(within(dialog).queryByText(/is at your router/)).not.toBeInTheDocument()
    expect(within(dialog).getByText(/sticker on the router/)).toBeInTheDocument()
  })

  it('tells the router what to hand out, and what to do when it cannot', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = {
      ...fake.lookups.status,
      state: 'running',
      address: '192.168.18.110',
      backup: '192.168.18.1',
      answering: true,
    }
    const user = userEvent.setup()
    open()

    await user.click(
      within(await findStep('Before you start')).getByRole('button', { name: 'Next' }),
    )
    await user.click(
      await within(await findStep('Turn it on')).findByRole('button', { name: 'Next' }),
    )

    const dialog = await findStep('Tell your router')
    expect(within(dialog).getByText('Step 3 of 4')).toBeInTheDocument()
    expect(within(dialog).getByText('192.168.18.110')).toBeInTheDocument()
    expect(within(dialog).getAllByText('192.168.18.1').length).toBeGreaterThan(0)

    const stuck = within(dialog).getByRole('button', { name: 'My router does not let me do this' })
    expect(
      within(dialog).queryByText(/Many routers from internet providers/),
    ).not.toBeInTheDocument()
    await user.click(stuck)
    expect(within(dialog).getByText(/Many routers from internet providers/)).toBeVisible()
  })

  it('shows what to do on each device when the router does not let you change it', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = {
      ...fake.lookups.status,
      state: 'running',
      address: '192.168.18.110',
      backup: '192.168.18.1',
      answering: true,
    }
    const user = userEvent.setup()
    open()
    await user.click(
      within(await findStep('Before you start')).getByRole('button', { name: 'Next' }),
    )
    await user.click(within(await findStep('Turn it on')).getByRole('button', { name: 'Next' }))
    const dialog = await findStep('Tell your router')
    await user.click(
      within(dialog).getByRole('button', { name: 'My router does not let me do this' }),
    )

    // Windows first, with both addresses in the steps.
    const windows = within(dialog).getByRole('list', { name: 'Steps for Windows PC' })
    expect(within(windows).getByText('192.168.18.110')).toBeVisible()
    expect(within(windows).getByText('192.168.18.1')).toBeVisible()

    await user.click(within(dialog).getByRole('button', { name: 'Android phone or tablet' }))
    const android = within(dialog).getByRole('list', { name: 'Steps for Android phone or tablet' })
    expect(within(android).getByText(/set Private DNS to Off/)).toBeVisible()
    // Android needs a fixed address, so the steps carry the values to type.
    expect(within(android).getByText(/set "IP settings" to Static/)).toBeVisible()
    expect(within(android).getByText('192.168.18.250')).toBeVisible()
    expect(within(android).getByText('24')).toBeVisible()
    expect(within(android).getAllByText('192.168.18.1')).toHaveLength(2)
    expect(
      within(dialog).getByText(/Pick an address that your router does not hand out/),
    ).toBeVisible()
    expect(within(dialog).getByRole('button', { name: 'Android phone or tablet' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )

    await user.click(within(dialog).getByRole('button', { name: 'iPhone or iPad' }))
    expect(within(dialog).getByText(/Configure DNS/)).toBeVisible()
    await user.click(within(dialog).getByRole('button', { name: 'TV, game console or other' }))
    expect(within(dialog).getByText(/Many TVs and consoles have no DNS setting/)).toBeVisible()
  })

  it('checks that a device asked, and finishes', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = {
      ...fake.lookups.status,
      state: 'running',
      address: '192.168.18.110',
      backup: '192.168.18.1',
      answering: true,
      checks: { ...fake.lookups.status.checks, pcUsesItself: true, backupNameServer: true },
    }
    const user = userEvent.setup()
    const onOpenChange = open()

    await user.click(
      within(await findStep('Before you start')).getByRole('button', { name: 'Next' }),
    )
    await user.click(
      await within(await findStep('Turn it on')).findByRole('button', { name: 'Next' }),
    )
    await user.click(
      within(await findStep('Tell your router')).getByRole('button', { name: 'Next' }),
    )

    const dialog = await findStep('Check that it works')
    expect(within(dialog).getByText('Step 4 of 4')).toBeInTheDocument()
    expect(within(dialog).getByText('Waiting for another device to ask…')).toBeInTheDocument()
    expect(
      within(dialog).getByText('Your router hands out this PC as the name server.'),
    ).toBeVisible()
    expect(within(dialog).getByText('Devices have a backup name server.')).toBeVisible()
    expect(within(dialog).queryByRole('button', { name: 'Next' })).not.toBeInTheDocument()

    await user.click(within(dialog).getByRole('button', { name: 'Done' }))
    expect(onOpenChange).toHaveBeenCalledWith(false)
  })

  it('goes back a step', async () => {
    const user = userEvent.setup()
    open()

    await user.click(
      within(await findStep('Before you start')).getByRole('button', { name: 'Next' }),
    )
    await user.click(within(await findStep('Turn it on')).getByRole('button', { name: 'Back' }))

    expect(await findStep('Before you start')).toBeInTheDocument()
  })
})

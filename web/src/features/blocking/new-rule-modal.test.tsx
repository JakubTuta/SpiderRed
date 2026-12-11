import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { fake, runningLookupSensor } from '@/test/handlers'
import { renderApp } from '@/test/render'

import { parseNames, websitesPreviewSentence } from './rule-preview-text'

describe('parseNames', () => {
  it('splits names at commas, spaces and new lines', () => {
    expect(parseNames('a.com, b.com  c.com;d.com\ne.com')).toEqual([
      'a.com',
      'b.com',
      'c.com',
      'd.com',
      'e.com',
    ])
    expect(parseNames('  ')).toEqual([])
  })
})

describe('websitesPreviewSentence', () => {
  it('says honestly when the name server was not listening', () => {
    expect(
      websitesPreviewSentence({ bytesLastWeek: null, lookupsLastWeek: null, daysSeen: 0 }),
    ).toMatch(/cannot say/)
  })

  it('says when nothing asked for the names', () => {
    expect(websitesPreviewSentence({ bytesLastWeek: null, lookupsLastWeek: 0, daysSeen: 0 })).toBe(
      'No device asked for these names in the last week.',
    )
  })

  it('counts the lookups and the days', () => {
    expect(websitesPreviewSentence({ bytesLastWeek: null, lookupsLastWeek: 1, daysSeen: 1 })).toBe(
      'In the last week devices asked for these names 1 time, on 1 day.',
    )
  })
})

/** Opens the window from the Blocking page, on its first step. */
async function openNewRule() {
  const user = userEvent.setup()
  await renderApp('/blocking')
  await user.click(await screen.findByRole('button', { name: 'New rule' }))
  const dialog = await screen.findByRole('dialog', { name: 'What should be stopped?' })
  return { user, dialog }
}

describe('the new rule window', () => {
  it('cannot go on before something is chosen', async () => {
    const { user, dialog } = await openNewRule()

    expect(within(dialog).getByRole('button', { name: 'Next' })).toBeDisabled()

    await user.selectOptions(within(dialog).getByLabelText('Which device?'), 'Unnamed device')
    expect(within(dialog).getByRole('button', { name: 'Next' })).toBeEnabled()
  })

  it('watches a device first and then makes a rule that only watches', async () => {
    fake.rules.preview = { bytesLastWeek: 1_000_000, lookupsLastWeek: 12, daysSeen: 4 }
    const { user, dialog } = await openNewRule()

    await user.selectOptions(within(dialog).getByLabelText('Which device?'), 'Unnamed device')
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    expect(await screen.findByRole('dialog', { name: 'When?' })).toBeVisible()
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))

    expect(
      await screen.findByRole('dialog', { name: 'Check, then choose how it starts' }),
    ).toBeVisible()
    expect(await within(dialog).findByRole('status')).toHaveTextContent(/last week|last 7 days/i)
    await user.click(within(dialog).getByRole('button', { name: 'Create rule' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(fake.rules.rules).toHaveLength(1)
    expect(fake.rules.rules[0]).toMatchObject({
      subject: { kind: 'device', deviceId: 3 },
      action: 'block',
      mode: 'watchOnly',
      timing: { kind: 'always' },
    })
    expect((await screen.findAllByText(/Nothing is blocked yet/)).length).toBeGreaterThan(0)
  })

  it('stops a program now when that is chosen', async () => {
    const { user, dialog } = await openNewRule()

    await user.click(within(dialog).getByRole('button', { name: /A program on this PC/ }))
    await user.selectOptions(await within(dialog).findByLabelText('Which program?'), 'vivaldi')
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(await within(dialog).findByRole('button', { name: /Stop it now/ }))
    await user.click(within(dialog).getByRole('button', { name: 'Create rule' }))

    await waitFor(() => {
      expect(fake.rules.rules).toHaveLength(1)
    })
    expect(fake.rules.rules[0]).toMatchObject({
      subject: { kind: 'program', program: 'vivaldi' },
      mode: 'enforce',
    })
  })

  it('always allows websites and says what that does', async () => {
    const { user, dialog } = await openNewRule()

    await user.click(within(dialog).getByRole('button', { name: /^Websites/ }))
    await user.click(within(dialog).getByRole('button', { name: 'Always allow them' }))
    await user.type(within(dialog).getByLabelText(/Website names/), 'bank.example.com')
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))

    expect(await within(dialog).findByRole('status')).toHaveTextContent(/let through/)
    expect(within(dialog).queryByRole('button', { name: /Stop it now/ })).not.toBeInTheDocument()
    await user.click(within(dialog).getByRole('button', { name: 'Allow them' }))

    await waitFor(() => {
      expect(fake.rules.rules).toHaveLength(1)
    })
    expect(fake.rules.rules[0]).toMatchObject({
      subject: { kind: 'websites', names: ['bank.example.com'] },
      action: 'allow',
    })
  })

  it('says what is wrong with a schedule before it goes on', async () => {
    const { user, dialog } = await openNewRule()

    await user.selectOptions(within(dialog).getByLabelText('Which device?'), 'Unnamed device')
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(within(dialog).getByRole('button', { name: 'On set days and times' }))
    // Without a day picked, a schedule means nothing.
    for (const day of within(dialog).getAllByRole('button', { pressed: true })) {
      if (day.getAttribute('aria-label')?.match(/day$/)) await user.click(day)
    }

    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Pick at least one day.')
    expect(within(dialog).getByRole('button', { name: 'Next' })).toBeDisabled()
  })

  it('refuses a name that Windows needs and does not offer to create it', async () => {
    const { user, dialog } = await openNewRule()

    await user.click(within(dialog).getByRole('button', { name: /^Websites/ }))
    await user.type(within(dialog).getByLabelText(/Website names/), 'windowsupdate.com')
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))

    expect(await within(dialog).findByText('SpiderRed will not block this')).toBeVisible()
    expect(within(dialog).getByRole('button', { name: 'Create rule' })).toBeDisabled()
    expect(within(dialog).queryByRole('button', { name: /Stop it now/ })).not.toBeInTheDocument()
  })

  it('warns that website rules do nothing while the name server is off', async () => {
    const { user, dialog } = await openNewRule()

    await user.click(within(dialog).getByRole('button', { name: /^Websites/ }))
    await user.type(within(dialog).getByLabelText(/Website names/), 'ads.example.com')
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))

    expect(await within(dialog).findByText(/The home name server is off/)).toBeVisible()
  })

  it('does not warn about the name server when it is on', async () => {
    fake.lookups.status = runningLookupSensor()
    const { user, dialog } = await openNewRule()

    await user.click(within(dialog).getByRole('button', { name: /^Websites/ }))
    await user.type(within(dialog).getByLabelText(/Website names/), 'ads.example.com')
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))

    await within(dialog).findByRole('status')
    expect(within(dialog).queryByText(/The home name server is off/)).not.toBeInTheDocument()
  })

  it('shows the refusal of a program Windows needs, in the window', async () => {
    fake.connections = []
    const { user, dialog } = await openNewRule()

    await user.click(within(dialog).getByRole('button', { name: /A program on this PC/ }))
    await user.type(await within(dialog).findByLabelText('Which program?'), 'svchost')
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(await within(dialog).findByRole('button', { name: 'Create rule' }))

    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/Windows needs this program/)
    expect(screen.getByRole('dialog', { name: 'Check, then choose how it starts' })).toBeVisible()
  })

  it('goes back one step at a time and closes with Cancel', async () => {
    const { user, dialog } = await openNewRule()

    await user.selectOptions(within(dialog).getByLabelText('Which device?'), 'Unnamed device')
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(within(dialog).getByRole('button', { name: 'Back' }))
    expect(await screen.findByRole('dialog', { name: 'What should be stopped?' })).toBeVisible()

    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
  })

  it('offers Undo in the message after the rule is made', async () => {
    const { user, dialog } = await openNewRule()

    await user.click(within(dialog).getByRole('button', { name: /A program on this PC/ }))
    await user.selectOptions(await within(dialog).findByLabelText('Which program?'), 'vivaldi')
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    await user.click(within(dialog).getByRole('button', { name: 'Create rule' }))

    await user.click(await screen.findByRole('button', { name: 'Undo' }))

    await waitFor(() => {
      expect(fake.rules.rules).toHaveLength(0)
    })
  })
})

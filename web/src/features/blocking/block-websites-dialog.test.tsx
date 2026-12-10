import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { fake, runningLookupSensor } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'

import {
  BlockWebsitesDialog,
  parseNames,
  websitesPreviewSentence,
  type DeviceChoice,
} from './block-websites-dialog'

const PHONE: DeviceChoice = { id: 7, name: 'Maja’s phone' }

async function open(props: { names?: string[]; device?: DeviceChoice | null } = {}) {
  const user = userEvent.setup()
  renderWithProviders(<BlockWebsitesDialog ariaLabel="Block websites" {...props} />)
  await user.click(await screen.findByRole('button', { name: 'Block websites' }))
  return { user, dialog: await screen.findByRole('dialog', { name: 'Block websites?' }) }
}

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

describe('BlockWebsitesDialog', () => {
  it('says what the devices asked for last week before it blocks anything', async () => {
    fake.rules.preview = { bytesLastWeek: null, lookupsLastWeek: 42, daysSeen: 5 }
    const { dialog } = await open({ names: ['ads.example.com'] })

    expect(
      await within(dialog).findByText(
        'In the last week devices asked for these names 42 times, on 5 days.',
      ),
    ).toBeInTheDocument()
    expect(fake.rules.rules).toHaveLength(0)
  })

  it('blocks the names for the whole home, and offers Undo', async () => {
    const { user, dialog } = await open({ names: ['ads.example.com'] })

    await user.click(within(dialog).getByRole('button', { name: 'Block them' }))

    expect(await within(dialog).findByText(/blocked for everyone at home/)).toBeInTheDocument()
    expect(fake.rules.rules[0]).toMatchObject({
      subject: { kind: 'websites', names: ['ads.example.com'], deviceId: null },
      action: 'block',
      mode: 'enforce',
      timing: { kind: 'always' },
    })

    await user.click(await within(dialog).findByRole('button', { name: 'Undo' }))
    expect(await within(dialog).findByText('The rule is gone again.')).toBeInTheDocument()
    expect(fake.rules.rules).toHaveLength(0)
  })

  it('takes the names that are typed, in any list form', async () => {
    const { user, dialog } = await open()

    await user.type(within(dialog).getByRole('textbox', { name: 'Website names' }), 'A.com, b.com')
    await user.click(within(dialog).getByRole('button', { name: 'Block them' }))

    await within(dialog).findByText(/blocked for everyone at home/)
    expect(fake.rules.rules[0]?.subject).toEqual({
      kind: 'websites',
      names: ['a.com', 'b.com'],
      deviceId: null,
    })
  })

  it('asks for a name when there is none, and sends nothing', async () => {
    const { user, dialog } = await open()

    await user.click(within(dialog).getByRole('button', { name: 'Block them' }))

    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'Type at least one website name',
    )
    expect(fake.rules.rules).toHaveLength(0)
  })

  it('makes the rule for one device when asked to, and for the home when switched', async () => {
    const { user, dialog } = await open({ names: ['video.example'], device: PHONE })
    expect(within(dialog).getByRole('radio', { name: 'Only Maja’s phone' })).toBeChecked()

    await user.click(within(dialog).getByRole('button', { name: 'Block them' }))
    await within(dialog).findByText(/blocked for Maja’s phone/)
    expect(fake.rules.rules[0]?.subject).toMatchObject({ deviceId: 7 })

    await user.keyboard('{Escape}')
    await user.click(await screen.findByRole('button', { name: 'Block websites' }))
    const again = await screen.findByRole('dialog', { name: 'Block websites?' })
    await user.click(within(again).getByRole('radio', { name: 'Every device at home' }))
    await user.click(within(again).getByRole('button', { name: 'Block them' }))
    await within(again).findByText(/blocked for everyone at home/)
    expect(fake.rules.rules[0]?.subject).toMatchObject({ deviceId: null })
  })

  it('does not offer a device when there is none to pick', async () => {
    const { dialog } = await open({ names: ['video.example'] })

    expect(within(dialog).queryByRole('radio', { name: 'Every device at home' })).toBeNull()
  })

  it('adds a rule that only watches when asked to watch first', async () => {
    const { user, dialog } = await open({ names: ['ads.example.com'] })

    await user.click(within(dialog).getByRole('switch', { name: 'Watch first' }))
    await user.click(within(dialog).getByRole('button', { name: 'Add the rule' }))

    expect(
      await within(dialog).findByText(/SpiderRed now watches these websites for everyone at home/),
    ).toBeInTheDocument()
    expect(fake.rules.rules[0]?.mode).toBe('watchOnly')
  })

  it('makes a rule that always allows the names, with no preview and no watching', async () => {
    const { user, dialog } = await open({ names: ['shop.example.com'] })

    await user.click(within(dialog).getByRole('radio', { name: 'Always allow these websites' }))
    expect(
      await screen.findByRole('dialog', { name: 'Always allow websites?' }),
    ).toBeInTheDocument()
    expect(within(dialog).queryByRole('switch', { name: 'Watch first' })).toBeNull()
    await user.click(within(dialog).getByRole('button', { name: 'Allow them' }))

    expect(
      await within(dialog).findByText(/always allowed for everyone at home/),
    ).toBeInTheDocument()
    expect(fake.rules.rules[0]).toMatchObject({ action: 'allow', mode: 'enforce' })
  })

  it('explains why a name that is never blocked cannot be blocked, and does not offer to', async () => {
    const { dialog } = await open({ names: ['github.com'] })

    expect(await within(dialog).findByText('SpiderRed will not block this')).toBeInTheDocument()
    expect(within(dialog).getByRole('button', { name: 'Block them' })).toBeDisabled()
  })

  it('says when the home name server is off, and not when it is on', async () => {
    const { dialog } = await open({ names: ['ads.example.com'] })
    expect(await within(dialog).findByText(/The home name server is off/)).toBeInTheDocument()
    expect(within(dialog).getByText(/switch the name server on in Protection/)).toBeInTheDocument()
  })

  it('states the limit when the home name server is on', async () => {
    fake.lookups.status = runningLookupSensor()
    const { dialog } = await open({ names: ['ads.example.com'] })

    expect(
      await within(dialog).findByText(/only stops devices that ask this PC/),
    ).toBeInTheDocument()
    expect(within(dialog).queryByText(/The home name server is off/)).toBeNull()
  })

  it('does not let an account that is not an administrator block', async () => {
    fake.blocking = { ...fake.blocking, canChange: false }
    const { dialog } = await open({ names: ['ads.example.com'] })

    expect(await within(dialog).findByText(/Only a Windows administrator/)).toBeInTheDocument()
    expect(within(dialog).getByRole('button', { name: 'Block them' })).toBeDisabled()
  })

  it('makes a rule on a schedule', async () => {
    const { user, dialog } = await open({ names: ['ads.example.com'] })

    await user.click(within(dialog).getByRole('radio', { name: 'For the next hour' }))
    await user.click(within(dialog).getByRole('button', { name: 'Block them' }))

    await within(dialog).findByText(/blocked for everyone at home/)
    expect(fake.rules.rules[0]?.timing.kind).toBe('until')
  })
})

import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import type { Device } from '@/api/generated/Device'
import { fake, runningLookupSensor } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'

import { BlockDeviceDialog, devicePreviewSentence, doesNotAskThisPc } from './block-device-dialog'

function tablet(): Device {
  const found = fake.devices.find((d) => d.id === 3)
  if (!found) throw new Error('the fake network has no third device')
  return { ...found, name: 'Maja’s tablet', online: true }
}

async function open(device: Device = tablet()) {
  const user = userEvent.setup()
  renderWithProviders(<BlockDeviceDialog device={device} />)
  await user.click(await screen.findByRole('button', { name: `Block internet for ${device.name}` }))
  return {
    user,
    dialog: await screen.findByRole('dialog', { name: `Block the internet for ${device.name}?` }),
  }
}

describe('devicePreviewSentence', () => {
  it('says honestly when the name server was not listening', () => {
    expect(
      devicePreviewSentence({ bytesLastWeek: null, lookupsLastWeek: null, daysSeen: 0 }, 'Tablet'),
    ).toMatch(/cannot say/)
  })

  it('says when the device asked for nothing', () => {
    expect(
      devicePreviewSentence({ bytesLastWeek: null, lookupsLastWeek: 0, daysSeen: 0 }, 'Tablet'),
    ).toBe('Tablet did not ask this PC for any website in the last week.')
  })

  it('counts the lookups and the days', () => {
    expect(
      devicePreviewSentence({ bytesLastWeek: null, lookupsLastWeek: 12, daysSeen: 3 }, 'Tablet'),
    ).toBe('In the last week Tablet asked this PC for websites 12 times, on 3 days.')
  })
})

describe('doesNotAskThisPc', () => {
  it('is true only for a device the name server lists as not using it', () => {
    const sensor = runningLookupSensor()
    sensor.coverage.notUsing = [{ id: 3, name: 'Maja’s tablet', kind: 'tablet' }]
    expect(doesNotAskThisPc(sensor, tablet())).toBe(true)
    expect(doesNotAskThisPc(sensor, { ...tablet(), id: 4 })).toBe(false)
    expect(doesNotAskThisPc(undefined, tablet())).toBe(false)
    expect(doesNotAskThisPc({ ...sensor, state: 'off' }, tablet())).toBe(false)
  })
})

describe('BlockDeviceDialog', () => {
  it('says what the device asked for last week before it blocks anything', async () => {
    fake.rules.preview = { bytesLastWeek: null, lookupsLastWeek: 42, daysSeen: 5 }
    const { dialog } = await open()

    expect(
      await within(dialog).findByText(
        'In the last week Maja’s tablet asked this PC for websites 42 times, on 5 days.',
      ),
    ).toBeInTheDocument()
    expect(fake.rules.rules).toHaveLength(0)
  })

  it('blocks the device, and offers Undo', async () => {
    fake.lookups.status = runningLookupSensor()
    const { user, dialog } = await open()

    await user.click(within(dialog).getByRole('button', { name: 'Block Maja’s tablet' }))

    expect(await within(dialog).findByText(/cannot open websites through this PC/)).toBeVisible()
    expect(fake.rules.rules[0]).toMatchObject({
      subject: { kind: 'device', deviceId: 3 },
      action: 'block',
      mode: 'enforce',
      timing: { kind: 'always' },
    })

    await user.click(await within(dialog).findByRole('button', { name: 'Undo' }))
    expect(await within(dialog).findByText('The rule is gone again.')).toBeInTheDocument()
    expect(fake.rules.rules).toHaveLength(0)
  })

  it('only watches when asked to watch first', async () => {
    const { user, dialog } = await open()

    await user.click(within(dialog).getByRole('switch', { name: 'Watch first' }))
    await user.click(within(dialog).getByRole('button', { name: 'Add the rule' }))

    expect(await within(dialog).findByText(/Nothing is blocked yet/)).toBeInTheDocument()
    expect(fake.rules.rules[0]).toMatchObject({ mode: 'watchOnly' })
  })

  it('can block on a schedule', async () => {
    const { user, dialog } = await open()

    await user.click(within(dialog).getByRole('radio', { name: 'On a schedule' }))
    await user.click(within(dialog).getByRole('button', { name: 'Block Maja’s tablet' }))

    await within(dialog).findByText(/cannot open websites through this PC/)
    expect(fake.rules.rules[0]?.timing).toMatchObject({
      kind: 'weekly',
      days: 127,
      startMinute: 22 * 60,
      endMinute: 6 * 60,
    })
  })

  it('says this PC has to stay on, and offers to stop at midnight', async () => {
    const { user, dialog } = await open()

    expect(within(dialog).getByText(/This PC has to stay on for the block to work/)).toBeVisible()
    await user.click(within(dialog).getByRole('radio', { name: 'Until midnight' }))
    await user.click(within(dialog).getByRole('button', { name: 'Block Maja’s tablet' }))

    await within(dialog).findByText(/cannot open websites through this PC/)
    expect(fake.rules.rules[0]?.timing.kind).toBe('until')
  })

  it('warns when the device does not ask this PC for names', async () => {
    fake.lookups.status = {
      ...runningLookupSensor(),
      coverage: {
        devicesOnline: 1,
        using: [],
        notUsing: [{ id: 3, name: 'Maja’s tablet', kind: 'tablet' }],
        encryptedDns: [],
        measuredSeconds: 3600,
      },
    }
    const { dialog } = await open()

    expect(
      await within(dialog).findByText(/does not ask this PC for names right now/),
    ).toBeVisible()
  })

  it('says when the home name server is off', async () => {
    const { dialog } = await open()

    expect(await within(dialog).findByText(/The home name server is off/)).toBeVisible()
    expect(within(dialog).getByText(/switch the name server on in Protection/)).toBeVisible()
  })

  it('is read-only for an account that is not an administrator', async () => {
    fake.blocking = { ...fake.blocking, canChange: false }
    const { dialog } = await open()

    expect(await within(dialog).findByText(/Only a Windows administrator/)).toBeVisible()
    expect(within(dialog).getByRole('button', { name: 'Block Maja’s tablet' })).toBeDisabled()
  })
})

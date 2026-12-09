import { act, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, fake, problem } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { BlockProgramDialog } from './block-program-dialog'

async function open() {
  const user = userEvent.setup()
  const { client } = renderWithProviders(<BlockProgramDialog program="vivaldi" title="Vivaldi" />)
  await user.click(await screen.findByRole('button', { name: 'Block Vivaldi' }))
  return { user, client, dialog: await screen.findByRole('dialog', { name: 'Block Vivaldi?' }) }
}

describe('BlockProgramDialog', () => {
  it('says what the program did last week before it blocks anything', async () => {
    const { dialog } = await open()

    expect(
      await within(dialog).findByText('In the last week it used 1.5 MB on 3 days.'),
    ).toBeInTheDocument()
    expect(fake.rules.rules).toHaveLength(0)
  })

  it('says honestly when it saw nothing', async () => {
    fake.rules.preview = { bytesLastWeek: 0, lookupsLastWeek: null, daysSeen: 0 }
    const { dialog } = await open()

    expect(
      await within(dialog).findByText('SpiderRed saw nothing from this program in the last week.'),
    ).toBeInTheDocument()
  })

  it('blocks the program until the rule is removed, and offers Undo', async () => {
    const { user, dialog } = await open()
    await within(dialog).findByText(/In the last week/)

    await user.click(within(dialog).getByRole('button', { name: 'Block it' }))

    expect(await within(dialog).findByText(/Vivaldi is blocked on this PC/)).toBeInTheDocument()
    expect(fake.rules.rules[0]).toMatchObject({
      subject: { kind: 'program', program: 'vivaldi' },
      mode: 'enforce',
      timing: { kind: 'always' },
    })

    await user.click(await within(dialog).findByRole('button', { name: 'Undo' }))
    expect(
      await within(dialog).findByText('The rule for Vivaldi is gone again.'),
    ).toBeInTheDocument()
    expect(fake.rules.rules).toHaveLength(0)
  })

  it('undoes the change it made, not whatever change is newest when Undo is pressed', async () => {
    const asked: number[] = []
    server.use(
      http.post(api('/api/v1/changes/:id/undo'), ({ params }) => {
        asked.push(Number(params.id))
        return problem(422, 'This change cannot be undone.', 'urn:spiderred:problem:cannot-undo')
      }),
    )
    const { user, client, dialog } = await open()
    await within(dialog).findByText(/In the last week/)
    const mine = fake.rules.nextChangeId

    await user.click(within(dialog).getByRole('button', { name: 'Block it' }))
    await within(dialog).findByText(/Vivaldi is blocked on this PC/)
    // Somebody changes another rule: the newest change is not ours any more.
    fake.blocking = { ...fake.blocking, lastChangeId: mine + 5 }
    await act(() => client.invalidateQueries())
    await user.click(within(dialog).getByRole('button', { name: 'Undo' }))

    expect(await within(dialog).findByRole('alert')).toHaveTextContent('cannot be undone')
    expect(asked).toEqual([mine])
  })

  it('adds a rule that only watches when asked to watch first', async () => {
    const { user, dialog } = await open()

    await user.click(within(dialog).getByRole('switch', { name: 'Watch first' }))
    await user.click(within(dialog).getByRole('button', { name: 'Add the rule' }))

    expect(
      await within(dialog).findByText(/SpiderRed now watches Vivaldi\. Nothing is blocked yet/),
    ).toBeInTheDocument()
    expect(fake.rules.rules[0]?.mode).toBe('watchOnly')
  })

  it('makes a rule for a limited time', async () => {
    const { user, dialog } = await open()

    await user.click(within(dialog).getByRole('radio', { name: 'For the next hour' }))
    await user.click(within(dialog).getByRole('button', { name: 'Block it' }))

    await within(dialog).findByText(/Vivaldi is blocked/)
    expect(fake.rules.rules[0]?.timing.kind).toBe('until')
  })

  it('makes a rule on a schedule over midnight', async () => {
    const { user, dialog } = await open()

    await user.click(within(dialog).getByRole('radio', { name: 'On a schedule' }))
    // Every day is picked at first. Take the weekend off.
    await user.click(within(dialog).getByRole('button', { name: 'Saturday' }))
    await user.click(within(dialog).getByRole('button', { name: 'Sunday' }))
    await user.click(within(dialog).getByRole('button', { name: 'Block it' }))

    await within(dialog).findByText(/Vivaldi is blocked/)
    expect(fake.rules.rules[0]?.timing).toEqual({
      kind: 'weekly',
      days: 31,
      startMinute: 1320,
      endMinute: 360,
    })
  })

  it('says what is missing from a schedule and sends nothing', async () => {
    const { user, dialog } = await open()

    await user.click(within(dialog).getByRole('radio', { name: 'On a schedule' }))
    for (const day of [
      'Monday',
      'Tuesday',
      'Wednesday',
      'Thursday',
      'Friday',
      'Saturday',
      'Sunday',
    ]) {
      await user.click(within(dialog).getByRole('button', { name: day }))
    }
    await user.click(within(dialog).getByRole('button', { name: 'Block it' }))

    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Pick at least one day.')
    expect(fake.rules.rules).toHaveLength(0)
  })

  it('explains why a protected program cannot be blocked, and does not offer to', async () => {
    server.use(
      http.get(api('/api/v1/rules/preview'), () =>
        problem(
          422,
          'Windows needs this program to work, so SpiderRed will not block it.',
          'urn:spiderred:problem:protected',
        ),
      ),
    )
    const { dialog } = await open()

    expect(await within(dialog).findByText('SpiderRed will not block this')).toBeInTheDocument()
    expect(
      within(dialog).getByText(
        'Windows needs this program to work, so SpiderRed will not block it.',
      ),
    ).toBeInTheDocument()
    expect(within(dialog).getByRole('button', { name: 'Block it' })).toBeDisabled()
  })

  it('does not let an account that is not an administrator block', async () => {
    fake.blocking = { ...fake.blocking, canChange: false }
    const { dialog } = await open()

    expect(await within(dialog).findByText(/Only a Windows administrator/)).toBeInTheDocument()
    expect(within(dialog).getByRole('button', { name: 'Block it' })).toBeDisabled()
  })

  it('shows the reason when the service refuses', async () => {
    server.use(
      http.post(api('/api/v1/rules'), () =>
        problem(422, 'There are 200 rules already. Remove one first.'),
      ),
    )
    const { user, dialog } = await open()
    await within(dialog).findByText(/In the last week/)

    await user.click(within(dialog).getByRole('button', { name: 'Block it' }))

    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'There are 200 rules already. Remove one first.',
    )
  })

  it('starts fresh the next time it opens', async () => {
    const { user, dialog } = await open()
    await user.click(within(dialog).getByRole('switch', { name: 'Watch first' }))
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }))

    await user.click(await screen.findByRole('button', { name: 'Block Vivaldi' }))
    const again = await screen.findByRole('dialog', { name: 'Block Vivaldi?' })
    expect(within(again).getByRole('switch', { name: 'Watch first' })).not.toBeChecked()
  })
})

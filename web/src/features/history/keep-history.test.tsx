import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, fake, problem } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { SettingsPage } from '@/features/settings/settings-page'

/** The keep and delete choices sit under History in Settings. */
function renderPast(): void {
  renderWithProviders(<SettingsPage />)
}

describe('Keep and delete history', () => {
  it('keeps history for a month unless the person picks another time', async () => {
    renderPast()

    const group = await screen.findByRole('group', { name: 'Keep history for' })
    expect(within(group).getByRole('button', { name: '1 month' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    expect(within(group).getAllByRole('button')).toHaveLength(4)
  })

  it('saves a new time to keep history', async () => {
    const user = userEvent.setup()
    renderPast()

    await user.click(await screen.findByRole('button', { name: '3 months' }))

    await waitFor(() => {
      expect(screen.getByRole('button', { name: '3 months' })).toHaveAttribute(
        'aria-pressed',
        'true',
      )
    })
    expect(fake.settings.historyDays).toBe(90)
    expect(fake.settings.discoveryEnabled).toBe(true)
  })

  it('asks before a shorter time deletes the older history, and saves it when the person agrees', async () => {
    const user = userEvent.setup()
    renderPast()

    await user.click(await screen.findByRole('button', { name: '1 week' }))
    const dialog = await screen.findByRole('alertdialog', { name: 'Keep only 1 week?' })
    expect(fake.settings.historyDays).toBe(30)
    // The dialog hides the page behind it from the accessibility tree.
    expect(screen.getByRole('button', { name: '1 month', hidden: true })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    await user.click(within(dialog).getByRole('button', { name: 'Delete older history' }))

    await waitFor(() => {
      expect(fake.settings.historyDays).toBe(7)
    })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('keeps the history when the person changes their mind about a shorter time', async () => {
    const user = userEvent.setup()
    renderPast()

    await user.click(await screen.findByRole('button', { name: '1 week' }))
    const dialog = await screen.findByRole('alertdialog', { name: 'Keep only 1 week?' })
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(fake.settings.historyDays).toBe(30)
    expect(screen.getByRole('button', { name: '1 month' })).toHaveAttribute('aria-pressed', 'true')
  })

  it('explains when the time to keep history could not be saved', async () => {
    server.use(
      http.patch(api('/api/v1/settings'), () =>
        problem(422, 'SpiderRed can keep history for 7, 30, 90 or 365 days.'),
      ),
    )
    const user = userEvent.setup()
    renderPast()

    await user.click(await screen.findByRole('button', { name: '1 year' }))

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'SpiderRed can keep history for 7, 30, 90 or 365 days.',
    )
    expect(screen.getByRole('button', { name: '1 month' })).toHaveAttribute('aria-pressed', 'true')
  })

  it('asks before it deletes the history, and deletes it when the person says yes', async () => {
    const user = userEvent.setup()
    renderPast()

    await user.click(await screen.findByRole('button', { name: 'Delete all history…' }))
    const dialog = await screen.findByRole('alertdialog', { name: 'Delete all history?' })
    expect(fake.history.deletions).toBe(0)
    await user.click(within(dialog).getByRole('button', { name: 'Delete all history' }))

    expect(await screen.findByText('History deleted.')).toBeInTheDocument()
    expect(fake.history.deletions).toBe(1)
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('says about how big the history file is, and how big it is after a delete', async () => {
    const user = userEvent.setup()
    renderPast()

    expect(await screen.findByText('The history file is about 4.3 MB.')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Delete all history…' }))
    const dialog = await screen.findByRole('alertdialog', { name: 'Delete all history?' })
    await user.click(within(dialog).getByRole('button', { name: 'Delete all history' }))

    expect(await screen.findByText('The history file is about 120 KB.')).toBeInTheDocument()
  })

  it('says so when it cannot tell how big the history file is', async () => {
    server.use(http.get(api('/api/v1/history/size'), () => problem(500, 'No size.')))
    renderPast()

    expect(
      await screen.findByText('We can’t tell how big the history file is.'),
    ).toBeInTheDocument()
  })

  it('does not delete the history when the person changes their mind', async () => {
    const user = userEvent.setup()
    renderPast()

    await user.click(await screen.findByRole('button', { name: 'Delete all history…' }))
    const dialog = await screen.findByRole('alertdialog', { name: 'Delete all history?' })
    await user.click(within(dialog).getByRole('button', { name: 'Keep history' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(fake.history.deletions).toBe(0)
  })

  it('says when the history could not be deleted', async () => {
    server.use(
      http.delete(api('/api/v1/history'), () =>
        problem(500, 'SpiderRed hit a problem. Try again.'),
      ),
    )
    const user = userEvent.setup()
    renderPast()

    await user.click(await screen.findByRole('button', { name: 'Delete all history…' }))
    const dialog = await screen.findByRole('alertdialog', { name: 'Delete all history?' })
    await user.click(within(dialog).getByRole('button', { name: 'Delete all history' }))

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'SpiderRed hit a problem. Try again.',
    )
    expect(screen.queryByText('History deleted.')).not.toBeInTheDocument()
  })
})

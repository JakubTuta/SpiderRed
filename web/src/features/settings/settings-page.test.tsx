import { act, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, fake, problem } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { SettingsPage } from './settings-page'

/** A new install searches the network. These tests start from a person who turned it off. */
function searchOff(): void {
  fake.settings = { ...fake.settings, discoveryEnabled: false }
}

describe('SettingsPage', () => {
  it('tells about new devices unless the person turns it off', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    const alerts = await screen.findByRole('switch', { name: 'Tell me about new devices' })
    expect(alerts).toBeChecked()
    await user.click(alerts)

    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Tell me about new devices' })).not.toBeChecked()
    })
    expect(fake.settings.notifyNewDevices).toBe(false)
    expect(fake.settings.discoveryEnabled).toBe(true)
  })

  it('says new devices are only noticed partly while searching is off', async () => {
    searchOff()
    renderWithProviders(<SettingsPage />)
    expect(
      await screen.findByText(/only notices devices that this PC talks to/),
    ).toBeInTheDocument()
  })

  it('does not say that once searching is on', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    renderWithProviders(<SettingsPage />)
    await screen.findByRole('switch', { name: 'Tell me about new devices' })
    expect(screen.queryByText(/only notices devices that this PC talks to/)).not.toBeInTheDocument()
  })

  it('explains when the alert choice could not be saved', async () => {
    server.use(
      http.patch(api('/api/v1/settings'), () =>
        problem(500, 'SpiderRed hit a problem. Try again.'),
      ),
    )
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('switch', { name: 'Tell me about new devices' }))

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'SpiderRed hit a problem. Try again.',
    )
    expect(screen.getByRole('switch', { name: 'Tell me about new devices' })).toBeChecked()
  })

  it('does not send a weekly summary until the person turns it on', async () => {
    renderWithProviders(<SettingsPage />)

    const digest = await screen.findByRole('switch', { name: 'Send me a weekly summary' })
    expect(digest).not.toBeChecked()
    expect(fake.settings.weeklyDigest).toBe(false)
    expect(screen.getByText(/The same summary is always at the top of Home/)).toBeInTheDocument()
  })

  it('saves the weekly summary choice and leaves the other switches alone', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('switch', { name: 'Send me a weekly summary' }))

    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Send me a weekly summary' })).toBeChecked()
    })
    expect(fake.settings.weeklyDigest).toBe(true)
    expect(fake.settings.notifyNewDevices).toBe(true)
    expect(fake.settings.discoveryEnabled).toBe(true)

    await user.click(screen.getByRole('switch', { name: 'Send me a weekly summary' }))
    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Send me a weekly summary' })).not.toBeChecked()
    })
    expect(fake.settings.weeklyDigest).toBe(false)
  })

  it('says when the weekly summary choice could not be saved', async () => {
    server.use(
      http.patch(api('/api/v1/settings'), () =>
        problem(500, 'SpiderRed hit a problem. Try again.'),
      ),
    )
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('switch', { name: 'Send me a weekly summary' }))

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'SpiderRed hit a problem. Try again.',
    )
    expect(screen.getByRole('switch', { name: 'Send me a weekly summary' })).not.toBeChecked()
  })

  it('explains when the weekly summary comes', async () => {
    renderWithProviders(<SettingsPage />)

    const help = await screen.findByRole('button', { name: 'When does it come?' })
    act(() => {
      help.focus()
    })

    expect(await screen.findByRole('tooltip')).toHaveTextContent(/the first note comes next week/)
  })

  it('shows an error when the settings cannot be loaded', async () => {
    server.use(http.get(api('/api/v1/settings'), () => problem(500, 'SpiderRed hit a problem.')))
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByText('SpiderRed hit a problem.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })
})

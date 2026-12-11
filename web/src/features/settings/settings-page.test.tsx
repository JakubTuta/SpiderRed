import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, fake, problem } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'
import { savedRateUnit, savedTheme } from '@/lib/screen-flags'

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

    await screen.findByRole('switch', { name: 'Send me a weekly summary' })
    expect(screen.getByText(/It comes on Monday, between 9 in the morning/)).toBeInTheDocument()
  })

  it('switches the theme and remembers it', async () => {
    const user = userEvent.setup()
    window.localStorage.clear()
    renderWithProviders(<SettingsPage />)

    const theme = await screen.findByRole('group', { name: 'Theme' })
    expect(within(theme).getByRole('button', { name: 'Match Windows' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    await user.click(within(theme).getByRole('button', { name: 'Dark' }))

    expect(within(theme).getByRole('button', { name: 'Dark' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    expect(savedTheme()).toBe('dark')
    expect(document.documentElement).toHaveClass('dark')
    await user.click(within(theme).getByRole('button', { name: 'Match Windows' }))
    expect(savedTheme()).toBe('system')
  })

  it('shows speeds in bytes at first, and in bits once the person picks that', async () => {
    const user = userEvent.setup()
    window.localStorage.clear()
    renderWithProviders(<SettingsPage />)

    const unit = await screen.findByRole('group', { name: 'Show speeds in' })
    expect(within(unit).getByRole('button', { name: 'Bytes (MB/s)' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    await user.click(within(unit).getByRole('button', { name: 'Bits (Mbit/s)' }))

    expect(within(unit).getByRole('button', { name: 'Bits (Mbit/s)' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    expect(savedRateUnit()).toBe('bits')
  })

  it('reads the speed every two seconds, and saves another time when it is picked', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    const every = await screen.findByRole('group', { name: 'Read the speed every' })
    expect(within(every).getByRole('button', { name: '2 seconds' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    await user.click(within(every).getByRole('button', { name: '5 seconds' }))

    await waitFor(() => {
      expect(fake.settings.liveIntervalSecs).toBe(5)
    })
    await waitFor(() => {
      expect(within(every).getByRole('button', { name: '5 seconds' })).toHaveAttribute(
        'aria-pressed',
        'true',
      )
    })
    expect(within(every).getByRole('button', { name: '1 second' })).toBeInTheDocument()
  })

  it('says when the time between readings could not be saved', async () => {
    const user = userEvent.setup()
    server.use(
      http.patch(api('/api/v1/settings'), () =>
        problem(
          422,
          'SpiderRed can read the speed every 1, 2, 5 or 10 seconds.',
          'invalid-setting',
        ),
      ),
    )
    renderWithProviders(<SettingsPage />)

    const every = await screen.findByRole('group', { name: 'Read the speed every' })
    await user.click(within(every).getByRole('button', { name: '10 seconds' }))

    expect(await screen.findByRole('alert')).toHaveTextContent(/We could not save this/)
    expect(within(every).getByRole('button', { name: '2 seconds' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
  })

  it('searches the network unless the person turns it off', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    const search = await screen.findByRole('switch', { name: 'Search my network' })
    expect(search).toBeChecked()
    await user.click(search)

    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Search my network' })).not.toBeChecked()
    })
    expect(fake.settings.discoveryEnabled).toBe(false)
    expect(fake.settings.notifyNewDevices).toBe(true)
  })

  it('says how the home name server and the background helper are doing', async () => {
    renderWithProviders(<SettingsPage />)

    const advanced = await screen.findByRole('region', { name: 'Advanced' })
    expect(within(advanced).getByText('Home name server')).toBeInTheDocument()
    expect(within(advanced).getByText('Off')).toBeInTheDocument()
    expect(within(advanced).getByRole('button', { name: 'Setup guide' })).toBeInTheDocument()
    expect(within(advanced).getByText('Read my router')).toBeInTheDocument()
    expect(within(advanced).getByText('Background helper')).toBeInTheDocument()
  })

  it('opens the setup guide for the home name server', async () => {
    const user = userEvent.setup()
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('button', { name: 'Setup guide' }))

    expect(await screen.findByRole('dialog')).toBeVisible()
  })

  it('says what stays on this PC and what leaves it', async () => {
    renderWithProviders(<SettingsPage />)

    const privacy = await screen.findByRole('region', { name: 'Privacy' })
    expect(within(privacy).getByText('sends anything about you anywhere')).toBeInTheDocument()
    expect(within(privacy).getByText('A daily check for a new version')).toBeInTheDocument()
  })

  it('shows the version', async () => {
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByText(/^SpiderRed \d+\.\d+\.\d+/)).toBeInTheDocument()
  })

  it('shows an error when the settings cannot be loaded', async () => {
    server.use(http.get(api('/api/v1/settings'), () => problem(500, 'SpiderRed hit a problem.')))
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByText('SpiderRed hit a problem.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })
})

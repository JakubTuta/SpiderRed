import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { UpdatePhase } from '@/api/generated/UpdatePhase'
import type { UpdateStatus } from '@/api/generated/UpdateStatus'
import { SettingsPage } from '@/features/settings/settings-page'
import { fake } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'

const tauri = vi.hoisted(() => ({ invoke: vi.fn(), isTauri: vi.fn(() => true) }))
vi.mock('@tauri-apps/api/core', () => tauri)

function status(phase: UpdatePhase): UpdateStatus {
  return { currentVersion: '0.1.0', phase }
}

/**
 * Plays the desktop app: answers each command with what `answers` says, and remembers the
 * commands it was asked.
 */
function desktop(answers: Partial<Record<string, UpdateStatus>>) {
  const asked: string[] = []
  tauri.invoke.mockImplementation((command: string) => {
    asked.push(command)
    const answer = answers[command]
    return answer === undefined
      ? Promise.reject(new Error(`unexpected command ${command}`))
      : Promise.resolve(answer)
  })
  return asked
}

beforeEach(() => {
  tauri.invoke.mockReset()
  tauri.isTauri.mockReturnValue(true)
})

describe('UpdateSetting', () => {
  it('leaves updates to the app when the page runs in a browser', async () => {
    tauri.isTauri.mockReturnValue(false)
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByRole('switch', { name: 'Check for new versions' })).toBeChecked()
    expect(screen.getByText(/handled by the SpiderRed app/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Check now' })).not.toBeInTheDocument()
    expect(tauri.invoke).not.toHaveBeenCalled()
  })

  it('shows the version and looks for a new one when asked', async () => {
    const user = userEvent.setup()
    const asked = desktop({
      update_status: status({ state: 'notChecked' }),
      check_for_update: status({ state: 'upToDate', checkedAt: new Date().toISOString() }),
    })
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByText(/You have version 0\.1\.0\./)).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Check now' }))

    expect(await screen.findByText(/You have the newest version, 0\.1\.0\./)).toBeInTheDocument()
    expect(asked).toContain('check_for_update')
    expect(asked).not.toContain('install_update')
  })

  it('offers a new version and installs it only when the button is pressed', async () => {
    const user = userEvent.setup()
    const asked = desktop({
      update_status: status({ state: 'available', version: '0.2.0', notes: 'Better charts.' }),
      install_update: status({ state: 'installing' }),
    })
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByText('Version 0.2.0 is ready. You have version 0.1.0.')).toBeVisible()
    expect(screen.getByText('Better charts.')).toBeVisible()
    expect(asked).not.toContain('install_update')

    await user.click(screen.getByRole('button', { name: 'Install version 0.2.0' }))

    expect(await screen.findByText(/SpiderRed will close and open again/)).toBeVisible()
    expect(asked).toContain('install_update')
    expect(screen.getByRole('button', { name: 'Check now' })).toBeDisabled()
  })

  it('says in plain words when a look did not work', async () => {
    desktop({
      update_status: status({ state: 'failed', message: 'We could not look for a new version.' }),
    })
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByText('That did not work')).toBeInTheDocument()
    expect(screen.getByText('We could not look for a new version.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Check now' })).toBeEnabled()
  })

  it('shows an error with a retry when the app does not answer', async () => {
    tauri.invoke.mockRejectedValue(new Error('The app did not answer.'))
    renderWithProviders(<SettingsPage />)

    expect(await screen.findByText('The app did not answer.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })

  it('asks again while the app is looking, and stops asking once it is done', async () => {
    const phases: UpdatePhase[] = [
      { state: 'checking' },
      { state: 'checking' },
      { state: 'upToDate', checkedAt: new Date().toISOString() },
    ]
    let asked = 0
    tauri.invoke.mockImplementation(() => {
      const phase = phases[Math.min(asked, phases.length - 1)] ?? { state: 'notChecked' }
      asked += 1
      return Promise.resolve(status(phase))
    })
    renderWithProviders(<SettingsPage />)

    // One answer a second, so the third one takes about two seconds.
    expect(
      await screen.findByText(/You have the newest version/, {}, { timeout: 5000 }),
    ).toBeVisible()
    expect(asked).toBe(3)

    await new Promise((resolve) => setTimeout(resolve, 1300))
    expect(asked).toBe(3)
  })

  it('saves the choice when the switch is turned off', async () => {
    const user = userEvent.setup()
    desktop({ update_status: status({ state: 'notChecked' }) })
    renderWithProviders(<SettingsPage />)

    await user.click(await screen.findByRole('switch', { name: 'Check for new versions' }))

    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Check for new versions' })).not.toBeChecked()
    })
    expect(fake.settings.checkUpdates).toBe(false)
  })
})

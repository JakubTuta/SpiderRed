import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, fake, problem } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

describe('The connection check switch', () => {
  it('starts on and saves the choice when the switch is turned off and on again', async () => {
    const user = userEvent.setup()
    await renderApp('/settings')

    const toggle = await screen.findByRole('switch', { name: 'Check my connection' })
    expect(toggle).toBeChecked()

    await user.click(toggle)
    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Check my connection' })).not.toBeChecked()
    })
    expect(fake.settings.qualityCheck).toBe(false)

    await user.click(screen.getByRole('switch', { name: 'Check my connection' }))
    await waitFor(() => {
      expect(screen.getByRole('switch', { name: 'Check my connection' })).toBeChecked()
    })
    expect(fake.settings.qualityCheck).toBe(true)
  })

  it('says so when the choice could not be saved', async () => {
    const user = userEvent.setup()
    server.use(http.patch(api('/api/v1/settings'), () => problem(500, 'The settings are locked.')))
    await renderApp('/settings')

    await user.click(await screen.findByRole('switch', { name: 'Check my connection' }))

    expect(await screen.findByText('The settings are locked.')).toBeInTheDocument()
    expect(screen.getByRole('switch', { name: 'Check my connection' })).toBeChecked()
  })
})

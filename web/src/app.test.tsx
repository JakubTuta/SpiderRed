import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { FakeEventSource } from '@/test/fake-event-source'
import { fake } from '@/test/handlers'
import { renderApp } from '@/test/render'

describe('the app', () => {
  it('opens on the overview and moves between pages with the menu', async () => {
    const user = userEvent.setup()
    await renderApp('/')

    expect(await screen.findByRole('heading', { name: 'Your network' })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Overview' })).toHaveAttribute('aria-current', 'page')

    await user.click(screen.getByRole('link', { name: 'Devices' }))
    expect(await screen.findByRole('heading', { name: 'Devices' })).toBeInTheDocument()

    await user.click(screen.getByRole('link', { name: 'Activity' }))
    expect(
      await screen.findByRole('heading', { name: 'Programs using the network now' }),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('link', { name: 'Settings' }))
    expect(await screen.findByRole('heading', { name: 'Settings' })).toBeInTheDocument()
  })

  it('listens for live updates while open', async () => {
    await renderApp('/devices')
    await waitFor(() => {
      expect(FakeEventSource.instances.length).toBeGreaterThan(0)
    })
  })

  it('refetches the device list when the server announces a change', async () => {
    await renderApp('/devices')
    await screen.findByRole('heading', { name: 'This PC' })
    await waitFor(() => {
      expect(FakeEventSource.instances.length).toBeGreaterThan(0)
    })

    fake.devices = fake.devices.map((d) => (d.id === 3 ? { ...d, name: 'Fresh name' } : d))
    FakeEventSource.instances[0]?.emit('devices.changed')

    expect(await screen.findByRole('heading', { name: 'Fresh name' })).toBeInTheDocument()
  })

  it('shows a friendly page for unknown addresses', async () => {
    await renderApp('/nowhere')
    expect(await screen.findByText('We could not find that page')).toBeInTheDocument()
  })
})

import { screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, connectedNetwork, fake, problem } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

describe('OtherNetworkNotice', () => {
  it('says the network is not home and lets the person say it is theirs', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    fake.network = { ...connectedNetwork, otherNetwork: true }
    const user = userEvent.setup()
    await renderApp('/devices')

    expect(await screen.findByText('This is not your home network')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'This is my network' }))

    expect(screen.queryByText('This is not your home network')).not.toBeInTheDocument()
    expect(fake.network.otherNetwork).toBe(false)
  })

  it('explains when the router did not answer', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    fake.network = { ...connectedNetwork, otherNetwork: true }
    server.use(
      http.post(api('/api/v1/network/home'), () =>
        problem(
          422,
          'Your router did not answer. Check that this PC is connected, then try again.',
          'urn:spiderred:problem:network-unknown',
        ),
      ),
    )
    const user = userEvent.setup()
    await renderApp('/devices')

    await user.click(await screen.findByRole('button', { name: 'This is my network' }))

    expect(await screen.findByText(/Your router did not answer\./)).toBeInTheDocument()
    expect(screen.getByText('This is not your home network')).toBeInTheDocument()
  })

  it('stays away at home', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    await renderApp('/devices')

    expect(
      await screen.findByRole('button', { name: 'This PC, computer, online' }),
    ).toBeInTheDocument()
    expect(screen.queryByText('This is not your home network')).not.toBeInTheDocument()
  })

  it('stays away while searching is off, because there is nothing paused', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: false }
    fake.network = { ...connectedNetwork, otherNetwork: true }
    await renderApp('/devices')

    expect(
      await screen.findByRole('button', { name: 'This PC, computer, online' }),
    ).toBeInTheDocument()
    expect(screen.queryByText('This is not your home network')).not.toBeInTheDocument()
  })
})

import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, fake, problem } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

describe('SearchHint', () => {
  it('turns the search on from the devices page', async () => {
    const user = userEvent.setup()
    fake.settings = { ...fake.settings, discoveryEnabled: false }
    await renderApp('/devices')

    expect(await screen.findByText('Only seeing some of your devices?')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Turn on Search my network' }))

    await waitFor(() => {
      expect(screen.queryByText('Only seeing some of your devices?')).not.toBeInTheDocument()
    })
    expect(fake.settings.discoveryEnabled).toBe(true)
  })

  it('says why it could not turn the search on', async () => {
    const user = userEvent.setup()
    fake.settings = { ...fake.settings, discoveryEnabled: false }
    server.use(http.patch(api('/api/v1/settings'), () => problem(500, 'The database is busy.')))
    await renderApp('/devices')

    await user.click(await screen.findByRole('button', { name: 'Turn on Search my network' }))

    expect(await screen.findByText(/The database is busy\./)).toBeInTheDocument()
    expect(screen.getByText('Only seeing some of your devices?')).toBeInTheDocument()
  })

  it('stays away once searching is on', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    await renderApp('/devices')

    expect(await screen.findByRole('heading', { name: 'This PC' })).toBeInTheDocument()
    expect(screen.queryByText('Only seeing some of your devices?')).not.toBeInTheDocument()
  })
})

import { screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { fake } from '@/test/handlers'
import { renderApp } from '@/test/render'

describe('SearchHint', () => {
  it('points to the settings while searching is off', async () => {
    const user = userEvent.setup()
    await renderApp('/devices')

    expect(await screen.findByText('Only seeing some of your devices?')).toBeInTheDocument()
    await user.click(screen.getByRole('link', { name: 'Search my network' }))

    expect(await screen.findByRole('heading', { name: 'Settings' })).toBeInTheDocument()
    expect(await screen.findByRole('switch', { name: 'Search my network' })).toBeInTheDocument()
  })

  it('stays away once searching is on', async () => {
    fake.settings = { ...fake.settings, discoveryEnabled: true }
    await renderApp('/devices')

    expect(await screen.findByRole('heading', { name: 'This PC' })).toBeInTheDocument()
    expect(screen.queryByText('Only seeing some of your devices?')).not.toBeInTheDocument()
  })
})

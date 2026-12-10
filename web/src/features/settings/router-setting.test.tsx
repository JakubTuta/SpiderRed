import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { fake } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'

import { RouterSetting } from './router-setting'

async function openDialog(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole('button', { name: 'Connect…' }))
  return screen.findByRole('dialog', { name: 'Connect your router' })
}

describe('RouterSetting', () => {
  it('says nothing is connected and what the router is, before anything is set up', async () => {
    renderWithProviders(<RouterSetting />)

    expect(await screen.findByText('Not connected.')).toBeInTheDocument()
    expect(screen.getByText(/Your router is made by Fibrain/)).toBeInTheDocument()
    expect(screen.getByText(/never changes your router/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Forget the router' })).not.toBeInTheDocument()
  })

  it('keeps the card under "More" for a router that SpiderRed cannot read', async () => {
    fake.router = {
      ...fake.router,
      maker: 'Acme',
      suggested: null,
      userHint: null,
      passwordHint: null,
    }
    const user = userEvent.setup()
    renderWithProviders(<RouterSetting />)

    const more = await screen.findByRole('button', { name: 'More: read my router' })
    expect(more).toHaveAttribute('aria-expanded', 'false')
    expect(screen.queryByText('Not connected.')).not.toBeInTheDocument()

    await user.click(more)

    expect(await screen.findByText('Not connected.')).toBeInTheDocument()
    expect(screen.getByText(/SpiderRed can read routers made by Halny/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'More: read my router' })).not.toBeInTheDocument()
  })

  it('connects with the usual login of the make, and never shows the password again', async () => {
    const user = userEvent.setup()
    renderWithProviders(<RouterSetting />)

    const dialog = await openDialog(user)
    await user.click(within(dialog).getByRole('button', { name: /Fill in the usual login/ }))
    expect(within(dialog).getByLabelText('User name')).toHaveValue('apiuser')
    expect(within(dialog).getByLabelText('Password')).toHaveValue('15A0APIpass')
    expect(within(dialog).getByLabelText('Password')).toHaveAttribute('type', 'password')
    await user.click(within(dialog).getByRole('button', { name: 'Connect' }))

    expect(await screen.findByText(/Working\. The router listed 3 devices/)).toBeInTheDocument()
    expect(fake.routerRequests).toEqual([
      { connector: 'halny', user: 'apiuser', password: '15A0APIpass' },
    ])
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(screen.queryByText(/15A0APIpass/)).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Forget the router' })).toBeInTheDocument()
  })

  it('does not offer a connect button until both a user name and a password are typed', async () => {
    const user = userEvent.setup()
    renderWithProviders(<RouterSetting />)

    const dialog = await openDialog(user)
    const connect = within(dialog).getByRole('button', { name: 'Connect' })
    expect(connect).toBeDisabled()
    await user.type(within(dialog).getByLabelText('User name'), 'apiuser')
    expect(connect).toBeDisabled()
    await user.type(within(dialog).getByLabelText('Password'), 'secret')
    expect(connect).toBeEnabled()
  })

  it('says what the router answered when it refuses, and stays open to try again', async () => {
    const user = userEvent.setup()
    renderWithProviders(<RouterSetting />)

    const dialog = await openDialog(user)
    await user.type(within(dialog).getByLabelText('User name'), 'apiuser')
    await user.type(within(dialog).getByLabelText('Password'), 'wrong')
    await user.click(within(dialog).getByRole('button', { name: 'Connect' }))

    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'The router did not accept that user name and password. Nothing was saved.',
    )
    expect(screen.getByText('Not connected.')).toBeInTheDocument()
  })

  it('says so when the router cannot be reached', async () => {
    const user = userEvent.setup()
    renderWithProviders(<RouterSetting />)

    const dialog = await openDialog(user)
    await user.type(within(dialog).getByLabelText('User name'), 'apiuser')
    await user.type(within(dialog).getByLabelText('Password'), 'silent')
    await user.click(within(dialog).getByRole('button', { name: 'Connect' }))

    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/could not reach the router/)
  })

  it('forgets the router', async () => {
    fake.router = { ...fake.router, connector: 'halny', state: 'working', deviceCount: 3 }
    fake.router.lastReadAt = new Date().toISOString()
    const user = userEvent.setup()
    renderWithProviders(<RouterSetting />)

    await user.click(await screen.findByRole('button', { name: 'Forget the router' }))

    expect(await screen.findByText('Not connected.')).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Forget the router' })).not.toBeInTheDocument()
  })

  it('asks for the password again when the router said no, and explains why it stopped', async () => {
    fake.router = { ...fake.router, connector: 'halny', state: 'wrongPassword' }
    renderWithProviders(<RouterSetting />)

    expect(await screen.findByText(/did not accept the password/)).toBeInTheDocument()
    expect(screen.getByText(/does not lock you out/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Connect again…' })).toBeInTheDocument()
  })

  it.each([
    ['unreachable', /does not answer right now/],
    ['otherRouter', /not the one you connected/],
    ['notWorking', /could not read the answer/],
    ['secretUnreadable', /cannot open the password it saved/],
  ] as const)('explains the state %s in plain words', async (state, words) => {
    fake.router = { ...fake.router, connector: 'halny', state }
    renderWithProviders(<RouterSetting />)

    expect(await screen.findByText(words)).toBeInTheDocument()
  })

  it('lets a standard account look but not change anything', async () => {
    fake.router = { ...fake.router, canChange: false }
    renderWithProviders(<RouterSetting />)

    expect(await screen.findByText('Not connected.')).toBeInTheDocument()
    expect(
      screen.getByText(/Only a Windows administrator can connect or forget/),
    ).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Connect/ })).not.toBeInTheDocument()
  })

  it('says it needs the background helper in the app that has none', async () => {
    fake.router = { ...fake.router, state: 'needsService', canChange: false }
    renderWithProviders(<RouterSetting />)

    expect(await screen.findByText(/Needs SpiderRed's background helper/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Connect/ })).not.toBeInTheDocument()
  })

  it('does not suggest a make it does not know, but still lets an administrator try', async () => {
    fake.router = {
      ...fake.router,
      maker: null,
      suggested: null,
      userHint: null,
      passwordHint: null,
    }
    const user = userEvent.setup()
    renderWithProviders(<RouterSetting />)

    await user.click(await screen.findByRole('button', { name: 'More: read my router' }))
    expect(await screen.findByText(/can read routers made by Halny/)).toBeInTheDocument()
    const dialog = await openDialog(user)
    expect(
      within(dialog).queryByRole('button', { name: /Fill in the usual login/ }),
    ).not.toBeInTheDocument()
  })
})

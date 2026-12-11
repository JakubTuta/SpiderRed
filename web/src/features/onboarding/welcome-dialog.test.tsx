import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import { api, fake, problem } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'
import { welcomeSeen } from '@/lib/screen-flags'

/** The person has never opened SpiderRed before. */
function firstTime(): void {
  window.localStorage.clear()
}

async function findWelcome(title = 'Welcome to SpiderRed'): Promise<HTMLElement> {
  return screen.findByRole('dialog', { name: title })
}

describe('the welcome', () => {
  it('greets a new person with what SpiderRed does and what it never does', async () => {
    firstTime()
    await renderApp('/')

    const dialog = await findWelcome()
    expect(within(dialog).getByText('Step 1 of 4')).toBeInTheDocument()
    expect(within(dialog).getByText(/what is happening on your home network/)).toBeInTheDocument()
    expect(within(dialog).queryByRole('button', { name: 'Back' })).not.toBeInTheDocument()
  })

  it('stays out of the way for a person who has seen it', async () => {
    await renderApp('/')

    expect(
      await screen.findByRole('heading', { level: 1, name: 'All calm at home.' }),
    ).toBeInTheDocument()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('tells the person to use it on their own network', async () => {
    firstTime()
    const user = userEvent.setup()
    await renderApp('/')

    await user.click(within(await findWelcome()).getByRole('button', { name: 'Next' }))

    const dialog = await findWelcome('What it never does')
    expect(within(dialog).getByText('Step 2 of 4')).toBeInTheDocument()
    expect(within(dialog).getByText(/never reads what you send or receive/)).toBeInTheDocument()
    expect(within(dialog).getByText(/a network you own or look after/)).toBeInTheDocument()
    expect(within(dialog).getByText(/tell the people you live with/)).toBeInTheDocument()
  })

  it('goes forward and back', async () => {
    firstTime()
    const user = userEvent.setup()
    await renderApp('/')

    await user.click(within(await findWelcome()).getByRole('button', { name: 'Next' }))
    await user.click(
      within(await findWelcome('What it never does')).getByRole('button', { name: 'Next' }),
    )
    expect(await findWelcome('Three first choices')).toBeInTheDocument()

    await user.click(
      within(await findWelcome('Three first choices')).getByRole('button', { name: 'Back' }),
    )
    expect(await findWelcome('What it never does')).toBeInTheDocument()
  })

  it('lets the person choose, and saves each choice', async () => {
    firstTime()
    const user = userEvent.setup()
    await renderApp('/')
    await user.click(within(await findWelcome()).getByRole('button', { name: 'Next' }))
    await user.click(
      within(await findWelcome('What it never does')).getByRole('button', { name: 'Next' }),
    )
    const dialog = await findWelcome('Three first choices')

    const search = await within(dialog).findByRole('switch', { name: 'Search my network' })
    const notify = within(dialog).getByRole('switch', { name: 'Tell me about new devices' })
    const digest = within(dialog).getByRole('switch', { name: 'Send me a weekly summary' })
    expect(search).toBeChecked()
    expect(notify).toBeChecked()
    expect(digest).not.toBeChecked()

    await user.click(digest)
    await waitFor(() => {
      expect(within(dialog).getByRole('switch', { name: 'Send me a weekly summary' })).toBeChecked()
    })
    expect(fake.settings.weeklyDigest).toBe(true)
    expect(fake.settings.discoveryEnabled).toBe(true)

    await user.click(within(dialog).getByRole('switch', { name: 'Search my network' }))
    await waitFor(() => {
      expect(within(dialog).getByRole('switch', { name: 'Search my network' })).not.toBeChecked()
    })
    expect(fake.settings.discoveryEnabled).toBe(false)
    expect(fake.settings.weeklyDigest).toBe(true)
  })

  it('says when a choice could not be saved', async () => {
    firstTime()
    server.use(
      http.patch(api('/api/v1/settings'), () =>
        problem(500, 'SpiderRed hit a problem. Try again.'),
      ),
    )
    const user = userEvent.setup()
    await renderApp('/')
    await user.click(within(await findWelcome()).getByRole('button', { name: 'Next' }))
    await user.click(
      within(await findWelcome('What it never does')).getByRole('button', { name: 'Next' }),
    )
    const dialog = await findWelcome('Three first choices')

    await user.click(
      await within(dialog).findByRole('switch', { name: 'Send me a weekly summary' }),
    )

    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'SpiderRed hit a problem. Try again.',
    )
    expect(
      within(dialog).getByRole('switch', { name: 'Send me a weekly summary' }),
    ).not.toBeChecked()
  })

  it('says where things are', async () => {
    firstTime()
    const user = userEvent.setup()
    await renderApp('/')
    for (const title of ['Welcome to SpiderRed', 'What it never does', 'Three first choices']) {
      await user.click(within(await findWelcome(title)).getByRole('button', { name: 'Next' }))
    }

    const dialog = await findWelcome('Where things are')
    expect(within(dialog).getByText('Step 4 of 4')).toBeInTheDocument()
    for (const place of [
      'Home',
      'Devices',
      'Programs',
      'Speed and quality',
      'Live feed',
      'The past',
      'Blocking',
      'Learn',
      'Settings',
    ]) {
      expect(within(dialog).getByText(place)).toBeInTheDocument()
    }
    expect(within(dialog).queryByRole('button', { name: 'Next' })).not.toBeInTheDocument()
  })

  it('remembers that the person finished it', async () => {
    firstTime()
    const user = userEvent.setup()
    await renderApp('/')
    for (const title of ['Welcome to SpiderRed', 'What it never does', 'Three first choices']) {
      await user.click(within(await findWelcome(title)).getByRole('button', { name: 'Next' }))
    }
    expect(welcomeSeen()).toBe(false)

    await user.click(
      within(await findWelcome('Where things are')).getByRole('button', {
        name: 'Start using SpiderRed',
      }),
    )

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(welcomeSeen()).toBe(true)
  })

  it('counts closing it as seen, and does not come back', async () => {
    firstTime()
    const user = userEvent.setup()
    const first = await renderApp('/')

    await user.click(within(await findWelcome()).getByRole('button', { name: 'Close' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(welcomeSeen()).toBe(true)
    first.unmount()

    // The next time SpiderRed opens.
    await renderApp('/')
    expect(
      await screen.findByRole('heading', { level: 1, name: 'All calm at home.' }),
    ).toBeInTheDocument()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('lets the person skip it, and counts that as seen', async () => {
    firstTime()
    const user = userEvent.setup()
    await renderApp('/')

    await user.click(within(await findWelcome()).getByRole('button', { name: 'Skip' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(welcomeSeen()).toBe(true)
  })

  it('can be shown again from Learn, and starts at the first step again', async () => {
    const user = userEvent.setup()
    await renderApp('/learn')
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()

    await user.click(await screen.findByRole('button', { name: 'Show the welcome tour' }))
    const dialog = await findWelcome()
    await user.click(within(dialog).getByRole('button', { name: 'Next' }))
    expect(await findWelcome('What it never does')).toBeInTheDocument()
    await user.click(
      within(await findWelcome('What it never does')).getByRole('button', {
        name: 'Close',
      }),
    )
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    await user.click(screen.getByRole('button', { name: 'Show the welcome tour' }))
    const again = await findWelcome()
    expect(within(again).getByText('Step 1 of 4')).toBeInTheDocument()
  })
})

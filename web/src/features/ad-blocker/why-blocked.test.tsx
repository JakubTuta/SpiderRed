import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { useBlocking } from '@/features/blocking/use-blocking'
import { fake } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'

import { WhyBlocked } from './why-blocked'

function Page() {
  const status = useBlocking()
  return status.isSuccess ? <WhyBlocked status={status.data} /> : null
}

async function check(user: ReturnType<typeof userEvent.setup>, text: string): Promise<void> {
  await user.type(await screen.findByRole('textbox', { name: 'Website to check' }), text)
  await user.click(screen.getByRole('button', { name: 'Check' }))
}

describe('WhyBlocked', () => {
  it('asks nothing until a website is typed', async () => {
    renderWithProviders(<Page />)

    expect(await screen.findByRole('button', { name: 'Check' })).toBeDisabled()
    expect(fake.checkedNames).toEqual([])
    expect(screen.getByText(/Type a website name or paste an address/)).toBeInTheDocument()
  })

  it('says which list blocks a website, and offers to always allow it', async () => {
    fake.nameChecks['ads.example.com'] = { outcome: 'blocked', ruleId: null, listId: 'stevenblack' }
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    await check(user, 'ads.example.com')

    expect(
      await screen.findByText(
        'ads.example.com is blocked by the list Ads and trackers (StevenBlack).',
      ),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Always allow ads.example.com' })).toBeEnabled()
  })

  it('makes an allow rule for the website, and then says it is allowed', async () => {
    fake.nameChecks['ads.example.com'] = { outcome: 'blocked', ruleId: null, listId: 'stevenblack' }
    const user = userEvent.setup()
    renderWithProviders(<Page />)
    await check(user, 'ads.example.com')

    await user.click(await screen.findByRole('button', { name: 'Always allow ads.example.com' }))

    await waitFor(() => {
      expect(fake.rules.rules).toHaveLength(1)
    })
    expect(fake.rules.rules[0]).toMatchObject({
      subject: { kind: 'websites', names: ['ads.example.com'], deviceId: null },
      action: 'allow',
      mode: 'enforce',
    })
    expect(
      await screen.findByText(
        /ads\.example\.com is always allowed by your rule "Always allow ads\.example\.com for the whole home"/,
      ),
    ).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Always allow/ })).not.toBeInTheDocument()
  })

  it('names the rule that blocks a website', async () => {
    fake.rules.rules = [
      {
        id: 6,
        subject: { kind: 'websites', names: ['ads.example.com'], deviceId: null },
        action: 'block',
        mode: 'enforce',
        timing: { kind: 'always' },
        enabled: true,
        inEffect: true,
        createdAt: '2026-12-03T10:00:00Z',
        blockedLookups: 0,
        wouldBlockLookups: 0,
      },
    ]
    fake.nameChecks['ads.example.com'] = { outcome: 'blocked', ruleId: 6, listId: null }
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    await check(user, 'ads.example.com')

    expect(
      await screen.findByText(
        'ads.example.com is blocked by your rule "Stop ads.example.com for the whole home".',
      ),
    ).toBeInTheDocument()
  })

  it('cleans up a pasted address', async () => {
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    await check(user, 'https://Ads.Example.com/banner?x=1')

    expect(await screen.findByText('Nothing blocks ads.example.com.')).toBeInTheDocument()
    expect(fake.checkedNames).toEqual(['ads.example.com'])
    expect(screen.queryByRole('button', { name: /Always allow/ })).not.toBeInTheDocument()
  })

  it('says a website that only watches would be blocked, and blocks nothing', async () => {
    fake.nameChecks['ads.example.com'] = { outcome: 'watched', ruleId: null, listId: 'stevenblack' }
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    await check(user, 'ads.example.com')

    expect(
      await screen.findByText(/would be blocked by the list .*, but that only watches/),
    ).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Always allow/ })).not.toBeInTheDocument()
  })

  it('says SpiderRed never blocks a name that Windows needs', async () => {
    fake.nameChecks['api.github.com'] = { outcome: 'spared', ruleId: null, listId: 'stevenblack' }
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    await check(user, 'api.github.com')

    expect(
      await screen.findByText(/names api\.github\.com, but SpiderRed never blocks it/),
    ).toBeInTheDocument()
  })

  it('says when blocking is paused', async () => {
    fake.blocking = { ...fake.blocking, state: 'paused' }
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    await check(user, 'ads.example.com')

    expect(await screen.findByText('Blocking is paused right now.')).toBeInTheDocument()
  })

  it('says it when the text is not a website', async () => {
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    await check(user, 'banana')

    expect(await screen.findByText('That is not a website name.')).toBeInTheDocument()
  })

  it('leaves allowing a website to a Windows administrator', async () => {
    fake.blocking = { ...fake.blocking, canChange: false }
    fake.nameChecks['ads.example.com'] = { outcome: 'blocked', ruleId: null, listId: 'stevenblack' }
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    await check(user, 'ads.example.com')

    expect(
      await screen.findByRole('button', { name: 'Always allow ads.example.com' }),
    ).toBeDisabled()
    expect(
      screen.getByText('Only a Windows administrator can allow a website.'),
    ).toBeInTheDocument()
  })

  it('says what the check covers', async () => {
    const user = userEvent.setup()
    renderWithProviders(<Page />)

    await check(user, 'example.com')

    expect(await screen.findByText(/A name that only points to a blocked name/)).toBeInTheDocument()
  })
})

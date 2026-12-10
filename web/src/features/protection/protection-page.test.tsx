import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { Rule } from '@/api/generated/Rule'
import { api, fake, problem, runningLookupSensor } from '@/test/handlers'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/server'

import { ProtectionPage } from './protection-page'

function aRule(change: Partial<Rule> = {}): Rule {
  return {
    id: 1,
    subject: { kind: 'program', program: 'chrome' },
    action: 'block',
    mode: 'enforce',
    timing: { kind: 'always' },
    enabled: true,
    inEffect: true,
    createdAt: '2026-12-03T10:00:00Z',
    blockedLookups: 0,
    wouldBlockLookups: 0,
    ...change,
  }
}

function withRule(rule: Rule = aRule()): void {
  fake.rules.rules = [rule]
  fake.rules.nextRuleId = rule.id + 1
  fake.blocking = { ...fake.blocking, blockedPrograms: 1 }
}

describe('ProtectionPage', () => {
  it('says blocking is on and that nothing is blocked yet', async () => {
    renderWithProviders(<ProtectionPage />)

    expect(await screen.findByRole('heading', { name: 'Protection' })).toBeInTheDocument()
    expect(
      await screen.findByText('Blocking is on. Nothing is blocked right now.'),
    ).toBeInTheDocument()
    expect(await screen.findByText(/No program is blocked\. To block one/)).toBeInTheDocument()
    expect(await screen.findByText('Nothing has changed yet')).toBeInTheDocument()
  })

  it('offers to set up the home name server, and hides who asks it while it is off', async () => {
    renderWithProviders(<ProtectionPage />)

    expect(await screen.findByText('Off. Devices ask their own name server.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Set up…' })).toBeInTheDocument()
    expect(
      screen.queryByRole('region', { name: 'Which devices ask this PC' }),
    ).not.toBeInTheDocument()
  })

  it('shows which devices ask this PC once the home name server is on', async () => {
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = runningLookupSensor()
    renderWithProviders(<ProtectionPage />)

    expect(await screen.findByRole('switch', { name: 'Home name server' })).toBeChecked()
    expect(
      await screen.findByRole('region', { name: 'Which devices ask this PC' }),
    ).toBeInTheDocument()
  })

  it('lists a rule with when it applies and what it does now', async () => {
    withRule()
    renderWithProviders(<ProtectionPage />)

    const list = await screen.findByRole('list', { name: 'Programs that have a rule' })
    expect(within(list).getByRole('heading', { name: 'chrome' })).toBeInTheDocument()
    expect(within(list).getByText('Until you remove it')).toBeInTheDocument()
    expect(within(list).getByText('Blocking now')).toBeInTheDocument()
    expect(screen.getByText('Blocking is on. 1 program blocked right now.')).toBeInTheDocument()
  })

  it('counts website rules and block lists that are blocking, not only programs and devices', async () => {
    fake.rules.rules = [
      aRule({ id: 6, subject: { kind: 'websites', names: ['ads.example.com'], deviceId: null } }),
    ]
    fake.lists = fake.lists.map((list) =>
      list.id === 'stevenblack' ? { ...list, enabled: true, state: 'ready' } : list,
    )
    renderWithProviders(<ProtectionPage />)

    expect(
      await screen.findByText('Blocking is on. 1 website rule and 1 block list blocked right now.'),
    ).toBeInTheDocument()
  })

  it('says that website rules wait while the home name server is off', async () => {
    fake.rules.rules = [
      aRule({ id: 6, subject: { kind: 'websites', names: ['ads.example.com'], deviceId: null } }),
    ]
    fake.blocking = { ...fake.blocking, nameRulesWaiting: true }
    renderWithProviders(<ProtectionPage />)

    expect(
      await screen.findByText(/Nothing is blocked right now\. Your device, website and block list/),
    ).toBeInTheDocument()
  })

  it('lists a blocked device by the name of the device, and counts it', async () => {
    fake.rules.rules = [aRule({ id: 5, subject: { kind: 'device', deviceId: 3 } })]
    fake.blocking = { ...fake.blocking, blockedDevices: 1 }
    renderWithProviders(<ProtectionPage />)

    const list = await screen.findByRole('list', { name: 'Devices that have a rule' })
    expect(
      await within(list).findByRole('heading', { name: "Unnamed device's internet" }),
    ).toBeInTheDocument()
    expect(screen.getByText('Blocking is on. 1 device blocked right now.')).toBeInTheDocument()
    expect(
      screen.queryByRole('list', { name: 'Programs that have a rule' }),
    ).not.toBeInTheDocument()
  })

  it('warns that a blocked device does not ask this PC for names', async () => {
    fake.devices = fake.devices.map((d) => (d.id === 3 ? { ...d, online: true } : d))
    fake.rules.rules = [aRule({ id: 5, subject: { kind: 'device', deviceId: 3 } })]
    fake.lookups.status = {
      ...runningLookupSensor(),
      coverage: {
        devicesOnline: 1,
        using: [],
        notUsing: [{ id: 3, name: 'Unnamed device', kind: 'unknown' }],
        encryptedDns: [],
        measuredSeconds: 3600,
      },
    }
    renderWithProviders(<ProtectionPage />)

    expect(
      await screen.findByText(
        'This device does not ask this PC for names, so the block does nothing yet.',
      ),
    ).toBeInTheDocument()
  })

  it('pauses for an hour and switches blocking on again', async () => {
    const user = userEvent.setup()
    withRule()
    renderWithProviders(<ProtectionPage />)

    await user.click(await screen.findByRole('button', { name: 'Pause for 1 hour' }))
    expect(await screen.findByText(/Blocking is paused until/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Pause for 1 hour' })).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Switch blocking on' }))
    expect(await screen.findByRole('button', { name: 'Pause for 1 hour' })).toBeInTheDocument()
  })

  it('switches a rule off and says so', async () => {
    const user = userEvent.setup()
    withRule()
    renderWithProviders(<ProtectionPage />)

    await user.click(await screen.findByRole('switch', { name: 'Rule for chrome is on' }))
    expect(await screen.findByText('Switched off')).toBeInTheDocument()
    expect(fake.rules.rules[0]?.enabled).toBe(false)
  })

  it('moves a rule between blocking and only watching', async () => {
    const user = userEvent.setup()
    withRule()
    renderWithProviders(<ProtectionPage />)

    await user.click(await screen.findByRole('button', { name: 'Only watch chrome' }))
    expect(await screen.findByText('Only watching')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Start blocking chrome' }))
    expect(await screen.findByText('Blocking now')).toBeInTheDocument()
  })

  it('removes a rule, and undoes that from the list of changes', async () => {
    const user = userEvent.setup()
    withRule()
    renderWithProviders(<ProtectionPage />)

    await user.click(await screen.findByRole('button', { name: 'Remove the rule for chrome' }))
    expect(await screen.findByText('Removed the rule.')).toBeInTheDocument()
    expect(screen.getByText(/No program is blocked\. To block one/)).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Undo' }))
    expect(await screen.findByRole('heading', { name: 'chrome' })).toBeInTheDocument()
  })

  it('offers Undo for the newest change only', async () => {
    const user = userEvent.setup()
    withRule()
    renderWithProviders(<ProtectionPage />)
    await user.click(await screen.findByRole('switch', { name: 'Rule for chrome is on' }))
    await screen.findByText('Changed the rule.')
    await user.click(screen.getByRole('button', { name: 'Remove the rule for chrome' }))
    await screen.findByText('Removed the rule.')

    expect(screen.getAllByRole('button', { name: 'Undo' })).toHaveLength(1)
  })

  it('lets an account that is not an administrator look but not change', async () => {
    withRule()
    fake.blocking = { ...fake.blocking, canChange: false }
    renderWithProviders(<ProtectionPage />)

    expect(await screen.findByText(/Only a Windows administrator can change/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Pause for 1 hour' })).toBeDisabled()
    expect(screen.getByRole('switch', { name: 'Rule for chrome is on' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Remove the rule for chrome' })).toBeDisabled()
  })

  it('says it needs the background helper when it is not running', async () => {
    fake.blocking = { ...fake.blocking, state: 'needsService', canChange: false }
    renderWithProviders(<ProtectionPage />)

    expect(
      await screen.findByText(
        "Blocking needs SpiderRed's background helper. It is not running right now.",
      ),
    ).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Pause/ })).not.toBeInTheDocument()
  })

  it('does not offer Undo while the background helper is not running', async () => {
    fake.blocking = { ...fake.blocking, state: 'needsService', canChange: true }
    fake.rules.changes = [
      { id: 1, at: '2026-12-03T10:00:00Z', text: 'Blocked chrome.', canUndo: true },
    ]
    renderWithProviders(<ProtectionPage />)

    expect(await screen.findByText('Blocked chrome.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Undo' })).toBeDisabled()
  })

  it('says why it started paused after crashes', async () => {
    fake.blocking = {
      ...fake.blocking,
      state: 'paused',
      pauseReason: 'crashes',
      pausedUntil: null,
    }
    renderWithProviders(<ProtectionPage />)

    expect(await screen.findByText(/stopped without warning twice/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Switch blocking on' })).toBeEnabled()
  })

  it('says when Windows did not take the blocks', async () => {
    fake.blocking = { ...fake.blocking, state: 'notWorking' }
    renderWithProviders(<ProtectionPage />)

    expect(await screen.findByText(/Blocking is not working/)).toBeInTheDocument()
  })

  it('shows the reason when a change is refused', async () => {
    const user = userEvent.setup()
    withRule()
    server.use(
      http.patch(api('/api/v1/rules/:id'), () =>
        problem(403, 'Only a Windows administrator can change what SpiderRed blocks.'),
      ),
    )
    renderWithProviders(<ProtectionPage />)

    await user.click(await screen.findByRole('switch', { name: 'Rule for chrome is on' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Only a Windows administrator can change what SpiderRed blocks.',
    )
  })

  it('shows rules about websites in their own list', async () => {
    fake.rules.rules = [
      aRule({
        id: 2,
        subject: { kind: 'websites', names: ['example.com', 'ads.test'], deviceId: null },
      }),
    ]
    renderWithProviders(<ProtectionPage />)

    const list = await screen.findByRole('list', { name: 'Websites that have a rule' })
    expect(
      within(list).getByRole('heading', { name: 'example.com and 1 more' }),
    ).toBeInTheDocument()
    expect(within(list).getByText('example.com, ads.test, for every device at home')).toBeVisible()
  })

  it('says what a website rule is for, and what it did so far', async () => {
    fake.rules.rules = [
      aRule({
        id: 2,
        subject: { kind: 'websites', names: ['ads.example.com'], deviceId: null },
        blockedLookups: 1234,
      }),
      aRule({
        id: 3,
        subject: { kind: 'websites', names: ['video.test'], deviceId: 7 },
        mode: 'watchOnly',
        wouldBlockLookups: 1,
      }),
      aRule({
        id: 4,
        subject: { kind: 'websites', names: ['shop.test'], deviceId: null },
        action: 'allow',
      }),
    ]
    renderWithProviders(<ProtectionPage />)

    const list = await screen.findByRole('list', { name: 'Websites that have a rule' })
    expect(within(list).getByText('ads.example.com, for every device at home')).toBeInTheDocument()
    expect(within(list).getByText('A website was blocked 1234 times so far.')).toBeInTheDocument()
    expect(
      within(list).getByText('It would have blocked a website 1 time so far.'),
    ).toBeInTheDocument()
    expect(within(list).getByText('Only watching')).toBeInTheDocument()
    expect(within(list).getByText('Letting it through')).toBeInTheDocument()
    // Watching makes no sense for a rule that lets names through.
    expect(within(list).queryByRole('button', { name: 'Only watch shop.test' })).toBeNull()
    expect(within(list).getByRole('button', { name: 'Start blocking video.test' })).toBeVisible()
  })

  it('offers to block websites, with a note when there are none yet', async () => {
    const user = userEvent.setup()
    renderWithProviders(<ProtectionPage />)

    expect(await screen.findByText(/No website is blocked\./)).toBeInTheDocument()
    await user.click(await screen.findByRole('button', { name: 'Block websites' }))
    expect(await screen.findByRole('dialog', { name: 'Block websites?' })).toBeInTheDocument()
  })

  it('shows an error with a retry when blocking cannot be read', async () => {
    server.use(http.get(api('/api/v1/blocking'), () => problem(500, 'Something broke.')))
    renderWithProviders(<ProtectionPage />)

    expect(await screen.findByText('We could not load this')).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
    })
  })
})

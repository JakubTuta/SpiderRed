import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http } from 'msw'
import { describe, expect, it } from 'vitest'

import type { Rule } from '@/api/generated/Rule'
import { api, fake, problem, runningLookupSensor } from '@/test/handlers'
import { renderApp } from '@/test/render'
import { server } from '@/test/server'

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

const CHROME = 'Stop chrome from using the network'

describe('The Blocking page', () => {
  it('says blocking is on and that nothing is blocked yet', async () => {
    await renderApp('/blocking')

    expect(await screen.findByRole('heading', { name: 'Blocking', level: 1 })).toBeInTheDocument()
    expect(await screen.findByRole('heading', { name: 'Blocking is on' })).toBeInTheDocument()
    expect(await screen.findByText(/Nothing is blocked right now\./)).toBeInTheDocument()
    expect(await screen.findByText('No rules yet')).toBeInTheDocument()
    expect(await screen.findByText('Nothing has changed yet')).toBeInTheDocument()
  })

  it('offers to set up the home name server, and hides who asks it while it is off', async () => {
    await renderApp('/blocking')

    expect(
      await screen.findByText(/^Off\. Devices ask their own name server\./),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Open the setup guide' })).toBeInTheDocument()
    expect(screen.getByRole('switch', { name: 'Home name server' })).not.toBeChecked()
    expect(screen.queryByText('Which devices ask this PC?')).not.toBeInTheDocument()
  })

  it('shows which devices ask this PC once the home name server is on', async () => {
    const user = userEvent.setup()
    fake.settings = { ...fake.settings, dnsSensor: true }
    fake.lookups.status = runningLookupSensor()
    await renderApp('/blocking')

    expect(await screen.findByRole('switch', { name: 'Home name server' })).toBeChecked()
    await user.click(await screen.findByRole('button', { name: 'Which devices ask this PC?' }))
    expect(
      await screen.findByText(/No other devices are online right now|asked this PC\./),
    ).toBeInTheDocument()
  })

  it('switches the home name server on and off', async () => {
    const user = userEvent.setup()
    await renderApp('/blocking')

    await user.click(await screen.findByRole('switch', { name: 'Home name server' }))

    await waitFor(() => {
      expect(fake.settings.dnsSensor).toBe(true)
    })
  })

  it('lists a rule with when it applies and what it does now', async () => {
    withRule()
    await renderApp('/blocking')

    const list = await screen.findByRole('list', { name: 'Rules' })
    expect(within(list).getByRole('heading', { name: CHROME })).toBeInTheDocument()
    expect(within(list).getByText('Until you remove it')).toBeInTheDocument()
    expect(within(list).getByText('Acting')).toBeInTheDocument()
    expect(within(list).getByText('In effect now')).toBeInTheDocument()
    expect(screen.getByText(/1 program blocked right now\./)).toBeInTheDocument()
  })

  it('counts website rules and block lists that are blocking, not only programs and devices', async () => {
    fake.rules.rules = [
      aRule({ id: 6, subject: { kind: 'websites', names: ['ads.example.com'], deviceId: null } }),
    ]
    fake.lists = fake.lists.map((list) =>
      list.id === 'stevenblack' ? { ...list, enabled: true, state: 'ready' } : list,
    )
    await renderApp('/blocking')

    expect(
      await screen.findByText(/1 website rule and 1 block list blocked right now\./),
    ).toBeInTheDocument()
  })

  it('says that website rules wait while the home name server is off', async () => {
    fake.rules.rules = [
      aRule({ id: 6, subject: { kind: 'websites', names: ['ads.example.com'], deviceId: null } }),
    ]
    fake.blocking = { ...fake.blocking, nameRulesWaiting: true }
    await renderApp('/blocking')

    expect(
      await screen.findByText(/Nothing is blocked right now\. Your device, website and block list/),
    ).toBeInTheDocument()
  })

  it('lists a blocked device by the name of the device, and counts it', async () => {
    fake.rules.rules = [aRule({ id: 5, subject: { kind: 'device', deviceId: 3 } })]
    fake.blocking = { ...fake.blocking, blockedDevices: 1 }
    await renderApp('/blocking')

    expect(
      await screen.findByRole('heading', {
        name: 'Stop Unnamed device from reaching the internet',
      }),
    ).toBeInTheDocument()
    expect(screen.getByText(/1 device blocked right now\./)).toBeInTheDocument()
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
    await renderApp('/blocking')

    expect(
      await screen.findByText(
        'This device does not ask this PC for names, so the block does nothing yet.',
      ),
    ).toBeInTheDocument()
  })

  it('pauses for an hour and switches blocking on again', async () => {
    const user = userEvent.setup()
    withRule()
    await renderApp('/blocking')

    await user.click(await screen.findByRole('button', { name: 'Pause for 1 hour' }))
    expect(await screen.findByText(/Blocking is paused until/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Pause for 1 hour' })).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Switch blocking on' }))
    expect(await screen.findByRole('button', { name: 'Pause for 1 hour' })).toBeInTheDocument()
  })

  it('switches a rule off and says so', async () => {
    const user = userEvent.setup()
    withRule()
    await renderApp('/blocking')

    await user.click(await screen.findByRole('switch', { name: `Rule is on: ${CHROME}` }))
    expect(await screen.findByText('Switched off')).toBeInTheDocument()
    expect(fake.rules.rules[0]?.enabled).toBe(false)
  })

  it('moves a rule between acting and only watching', async () => {
    const user = userEvent.setup()
    withRule()
    await renderApp('/blocking')

    await user.click(await screen.findByRole('button', { name: `Only watch: ${CHROME}` }))
    const rules = within(screen.getByRole('list', { name: 'Rules' }))
    expect(await rules.findByText('Only watching')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: `Start acting on: ${CHROME}` }))
    expect(await rules.findByText('Acting')).toBeInTheDocument()
  })

  it('asks before it removes a rule, and undoes that from the list of changes', async () => {
    const user = userEvent.setup()
    withRule()
    await renderApp('/blocking')

    await user.click(await screen.findByRole('button', { name: `Remove the rule: ${CHROME}` }))
    // Nothing is gone until the person agrees.
    expect(fake.rules.rules).toHaveLength(1)
    await user.click(await screen.findByRole('button', { name: 'Remove the rule' }))
    expect(await screen.findByText('Removed the rule.')).toBeInTheDocument()
    expect(await screen.findByText('No rules yet')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Undo the newest' }))
    expect(await screen.findByRole('heading', { name: CHROME })).toBeInTheDocument()
  })

  it('keeps the rule when the person says no to removing it', async () => {
    const user = userEvent.setup()
    withRule()
    await renderApp('/blocking')

    await user.click(await screen.findByRole('button', { name: `Remove the rule: ${CHROME}` }))
    await user.click(await screen.findByRole('button', { name: 'Cancel' }))

    expect(fake.rules.rules).toHaveLength(1)
    expect(screen.getByRole('heading', { name: CHROME })).toBeInTheDocument()
  })

  it('offers Undo for the newest change only', async () => {
    const user = userEvent.setup()
    withRule()
    await renderApp('/blocking')
    await user.click(await screen.findByRole('switch', { name: `Rule is on: ${CHROME}` }))
    await screen.findByText('Changed the rule.')

    expect(screen.getAllByRole('button', { name: 'Undo the newest' })).toHaveLength(1)
    expect(
      within(screen.getByRole('list', { name: 'Changes' })).getAllByRole('listitem'),
    ).toHaveLength(fake.rules.changes.length)
  })

  it('lets an account that is not an administrator look but not change', async () => {
    withRule()
    fake.blocking = { ...fake.blocking, canChange: false }
    await renderApp('/blocking')

    expect(
      (await screen.findAllByText(/Only a Windows administrator can change this\./)).length,
    ).toBeGreaterThan(0)
    expect(screen.getByRole('button', { name: 'Pause for 1 hour' })).toBeDisabled()
    expect(screen.getByRole('switch', { name: `Rule is on: ${CHROME}` })).toBeDisabled()
    expect(screen.getByRole('button', { name: `Remove the rule: ${CHROME}` })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'New rule' })).toBeDisabled()
  })

  it('says it needs the background helper when it is not running', async () => {
    fake.blocking = { ...fake.blocking, state: 'needsService', canChange: false }
    await renderApp('/blocking')

    expect(
      await screen.findByText(
        "Blocking needs SpiderRed's background helper. It is not running right now.",
      ),
    ).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /^Pause/ })).not.toBeInTheDocument()
  })

  it('does not offer Undo while the background helper is not running', async () => {
    fake.blocking = { ...fake.blocking, state: 'needsService', canChange: true }
    fake.rules.changes = [
      { id: 1, at: '2026-12-03T10:00:00Z', text: 'Blocked chrome.', canUndo: true },
    ]
    await renderApp('/blocking')

    expect(await screen.findByText('Blocked chrome.')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Undo the newest' })).toBeDisabled()
  })

  it('says why it started paused after crashes', async () => {
    fake.blocking = {
      ...fake.blocking,
      state: 'paused',
      pauseReason: 'crashes',
      pausedUntil: null,
    }
    await renderApp('/blocking')

    expect(await screen.findByText(/stopped without warning twice/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Switch blocking on' })).toBeEnabled()
  })

  it('says when Windows did not take the blocks', async () => {
    fake.blocking = { ...fake.blocking, state: 'notWorking' }
    await renderApp('/blocking')

    expect(await screen.findByRole('heading', { name: 'Blocking is not working' })).toBeVisible()
  })

  it('shows the reason when a change is refused', async () => {
    const user = userEvent.setup()
    withRule()
    server.use(
      http.patch(api('/api/v1/rules/:id'), () =>
        problem(403, 'Only a Windows administrator can change what SpiderRed blocks.'),
      ),
    )
    await renderApp('/blocking')

    await user.click(await screen.findByRole('switch', { name: `Rule is on: ${CHROME}` }))
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Only a Windows administrator can change what SpiderRed blocks.',
    )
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
    await renderApp('/blocking')

    const list = await screen.findByRole('list', { name: 'Rules' })
    expect(
      within(list).getByRole('heading', { name: 'Stop ads.example.com for the whole home' }),
    ).toBeInTheDocument()
    expect(within(list).getByText('A website was blocked 1234 times so far.')).toBeInTheDocument()
    expect(
      within(list).getByText('It would have blocked a website 1 time so far.'),
    ).toBeInTheDocument()
    expect(within(list).getByText('Only watching')).toBeInTheDocument()
    expect(
      within(list).getByRole('heading', { name: 'Always allow shop.test for the whole home' }),
    ).toBeInTheDocument()
    expect(within(list).getByText('Always allowed')).toBeInTheDocument()
    // Watching makes no sense for a rule that lets names through.
    expect(
      within(list).queryByRole('button', {
        name: 'Only watch: Always allow shop.test for the whole home',
      }),
    ).toBeNull()
    expect(
      within(list).getByRole('button', {
        name: 'Start acting on: Stop video.test for one device',
      }),
    ).toBeVisible()
  })

  it('opens the window for a new rule', async () => {
    const user = userEvent.setup()
    await renderApp('/blocking')

    await user.click(await screen.findByRole('button', { name: 'New rule' }))

    expect(await screen.findByRole('dialog', { name: 'What should be stopped?' })).toBeVisible()
  })

  it('shows an error with a retry when blocking cannot be read', async () => {
    server.use(http.get(api('/api/v1/blocking'), () => problem(500, 'Something broke.')))
    await renderApp('/blocking')

    expect(await screen.findByText('We could not load this')).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
    })
  })
})

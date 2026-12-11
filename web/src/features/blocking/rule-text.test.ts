import { describe, expect, it } from 'vitest'

import type { Rule } from '@/api/generated/Rule'

import {
  blockingOnSentence,
  clockToMinutes,
  daysText,
  deviceRuleBadge,
  endOfDayMinute,
  hitsText,
  minutesToClock,
  pauseText,
  ruleSentence,
  ruleStateText,
  ruleWhenText,
  ruleTitle,
  timingText,
  websitesText,
} from './rule-text'

const UTC = { locale: 'en-GB', timeZone: 'UTC' }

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

describe('daysText', () => {
  it('names the usual groups of days', () => {
    expect(daysText(127)).toBe('Every day')
    expect(daysText(31)).toBe('Weekdays')
    expect(daysText(96)).toBe('Weekends')
  })

  it('lists other days in order', () => {
    expect(daysText(1 + 4 + 16)).toBe('Mon, Wed, Fri')
    expect(daysText(64)).toBe('Sun')
  })
})

describe('the clock', () => {
  it('writes minutes after midnight as a clock', () => {
    expect(minutesToClock(0)).toBe('00:00')
    expect(minutesToClock(540)).toBe('09:00')
    expect(minutesToClock(1439)).toBe('23:59')
    expect(minutesToClock(1440)).toBe('24:00')
  })

  it('reads a clock as minutes, and refuses what is not a time', () => {
    expect(clockToMinutes('09:05')).toBe(545)
    expect(clockToMinutes('9:05')).toBe(545)
    expect(clockToMinutes('24:00')).toBeNull()
    expect(clockToMinutes('12:60')).toBeNull()
    expect(clockToMinutes('noon')).toBeNull()
    expect(clockToMinutes('')).toBeNull()
  })

  it('reads an end of 00:00 as the end of the day', () => {
    expect(endOfDayMinute(0)).toBe(1440)
    expect(endOfDayMinute(360)).toBe(360)
  })
})

describe('timingText', () => {
  it('says when a rule applies', () => {
    expect(timingText({ kind: 'always' })).toBe('Until you remove it')
    expect(timingText({ kind: 'until', until: '2026-12-05T14:30:00Z' }, UTC)).toBe(
      'Until 5 Dec, 14:30',
    )
    expect(timingText({ kind: 'weekly', days: 31, startMinute: 1320, endMinute: 360 }, UTC)).toBe(
      'Weekdays, 22:00 to 06:00',
    )
  })
})

describe('ruleStateText', () => {
  const on = { state: 'on' } as const

  it('says what a rule does now', () => {
    expect(ruleStateText(aRule(), on)).toBe('Blocking now')
    expect(ruleStateText(aRule({ mode: 'watchOnly' }), on)).toBe('Only watching')
    expect(ruleStateText(aRule({ inEffect: false }), on)).toBe('Waiting for its time')
    expect(ruleStateText(aRule({ enabled: false, inEffect: false }), on)).toBe('Switched off')
  })

  it('says paused for every rule that is switched on while blocking is paused', () => {
    expect(ruleStateText(aRule(), { state: 'paused' })).toBe('Paused')
    expect(ruleStateText(aRule({ enabled: false }), { state: 'paused' })).toBe('Switched off')
  })
  it('says an allow rule lets the names through', () => {
    const allow = aRule({
      action: 'allow',
      subject: { kind: 'websites', names: ['shop.test'], deviceId: null },
    })
    expect(ruleStateText(allow, on)).toBe('Letting it through')
    expect(ruleStateText({ ...allow, enabled: false, inEffect: false }, on)).toBe('Switched off')
  })
})

describe('websitesText', () => {
  const websites = (deviceId: number | null) =>
    aRule({ subject: { kind: 'websites', names: ['a.test', 'b.test'], deviceId } })

  it('lists the names and says for whom', () => {
    expect(websitesText(websites(null), null)).toBe('a.test, b.test, for every device at home')
    expect(websitesText(websites(7), 'Maja phone')).toBe('a.test, b.test, for Maja phone')
    expect(websitesText(websites(7), null)).toBe('a.test, b.test, for one device')
  })

  it('says nothing about a program', () => {
    expect(websitesText(aRule(), null)).toBe('')
  })
})

describe('hitsText', () => {
  const websites = (change: Partial<Rule>) =>
    aRule({ subject: { kind: 'websites', names: ['a.test'], deviceId: null }, ...change })

  it('says what a blocking rule did so far', () => {
    expect(hitsText(websites({}))).toBe('It has not blocked anything yet.')
    expect(hitsText(websites({ blockedLookups: 1 }))).toBe('A website was blocked 1 time so far.')
    expect(hitsText(websites({ blockedLookups: 12 }))).toBe(
      'A website was blocked 12 times so far.',
    )
  })

  it('says what a rule that only watches would have done', () => {
    expect(hitsText(websites({ mode: 'watchOnly' }))).toBe(
      'Nothing it would block has been asked for yet.',
    )
    expect(hitsText(websites({ mode: 'watchOnly', wouldBlockLookups: 3 }))).toBe(
      'It would have blocked a website 3 times so far.',
    )
  })

  it('says nothing for a program or for a rule that lets names through', () => {
    expect(hitsText(aRule())).toBe('')
    expect(hitsText(websites({ action: 'allow' }))).toBe('')
  })
})

describe('ruleTitle', () => {
  it('names a program or the first website', () => {
    expect(ruleTitle(aRule())).toBe('chrome')
    expect(
      ruleTitle(aRule({ subject: { kind: 'websites', names: ['example.com'], deviceId: null } })),
    ).toBe('example.com')
    expect(
      ruleTitle(
        aRule({
          subject: {
            kind: 'websites',
            names: ['example.com', 'ads.test', 'x.test'],
            deviceId: null,
          },
        }),
      ),
    ).toBe('example.com and 2 more')
  })
})

describe('pauseText', () => {
  const base = {
    state: 'paused',
    canChange: true,
    blockedPrograms: 0,
    blockedDevices: 0,
    nameRulesWaiting: false,
    lastChangeId: null,
  } as const

  it('says until when', () => {
    expect(
      pauseText({ ...base, pausedUntil: '2026-12-03T11:00:00Z', pauseReason: 'user' }, UTC),
    ).toBe('Blocking is paused until 3 Dec, 11:00.')
    expect(pauseText({ ...base, pausedUntil: null, pauseReason: 'user' })).toBe(
      'Blocking is paused until you switch it on.',
    )
  })

  it('says why when SpiderRed paused it itself', () => {
    expect(pauseText({ ...base, pausedUntil: null, pauseReason: 'crashes' })).toContain(
      'stopped without warning twice',
    )
  })
})

describe('deviceRuleBadge', () => {
  const device = { kind: 'device', deviceId: 3 } as const

  it('says the internet is blocked only while the rule really cuts the device off', () => {
    expect(deviceRuleBadge(aRule({ subject: device }), { state: 'on' })).toEqual({
      text: 'Internet blocked',
      solid: true,
    })
  })

  it('does not say blocked for a rule that is switched off, paused or out of its time', () => {
    const off = deviceRuleBadge(aRule({ subject: device, enabled: false }), { state: 'on' })
    const paused = deviceRuleBadge(aRule({ subject: device }), { state: 'paused' })
    const later = deviceRuleBadge(aRule({ subject: device, inEffect: false }), { state: 'on' })

    expect(off).toEqual({ text: 'Block rule is off', solid: false })
    expect(paused).toEqual({ text: 'Block is paused', solid: false })
    expect(later).toEqual({ text: 'Block waits for its time', solid: false })
  })

  it('says watched for a rule that only watches', () => {
    const watched = aRule({ subject: device, mode: 'watchOnly' })

    expect(deviceRuleBadge(watched, { state: 'on' })).toEqual({
      text: 'Internet watched',
      solid: false,
    })
  })
})

describe('blockingOnSentence', () => {
  const none = { blockedPrograms: 0, blockedDevices: 0, nameRulesWaiting: false }
  const websites = aRule({
    subject: { kind: 'websites', names: ['ads.example.com'], deviceId: null },
  })

  it('says nothing is blocked when nothing is', () => {
    expect(blockingOnSentence(none, [], [])).toBe('Blocking is on. Nothing is blocked right now.')
  })

  it('counts programs, devices, website rules and block lists', () => {
    const sentence = blockingOnSentence(
      { blockedPrograms: 1, blockedDevices: 2, nameRulesWaiting: false },
      [websites, websites],
      [{ enabled: true, watchOnly: false, state: 'ready' as const }],
    )

    expect(sentence).toBe(
      'Blocking is on. 1 program, 2 devices, 2 website rules and 1 block list blocked right now.',
    )
  })

  it('does not count what is off, only watching or out of its time', () => {
    const sentence = blockingOnSentence(
      none,
      [
        { ...websites, enabled: false },
        { ...websites, inEffect: false },
        { ...websites, mode: 'watchOnly' },
      ],
      [
        { enabled: false, watchOnly: false, state: 'ready' as const },
        { enabled: true, watchOnly: true, state: 'ready' as const },
        { enabled: true, watchOnly: false, state: 'waitingForDownload' as const },
      ],
    )

    expect(sentence).toBe('Blocking is on. Nothing is blocked right now.')
  })

  it('joins two kinds with and', () => {
    const sentence = blockingOnSentence(
      none,
      [websites],
      [{ enabled: true, watchOnly: false, state: 'ready' as const }],
    )

    expect(sentence).toBe('Blocking is on. 1 website rule and 1 block list blocked right now.')
  })
  it('says that name rules wait while the home name server is off, and counts only programs', () => {
    const sentence = blockingOnSentence(
      { blockedPrograms: 1, blockedDevices: 2, nameRulesWaiting: true },
      [websites],
      [{ enabled: true, watchOnly: false, state: 'ready' as const }],
    )

    expect(sentence).toBe(
      'Blocking is on. 1 program blocked right now. Your device, website and block list rules wait for the home name server, which is off. Switch it on under Home name server.',
    )
  })

  it('says only that rules wait when no program is blocked', () => {
    const sentence = blockingOnSentence({ ...none, nameRulesWaiting: true }, [websites], [])

    expect(sentence).toContain('Nothing is blocked right now. Your device, website')
  })
})

describe('ruleSentence', () => {
  it('says what a rule does to a device, a program and websites', () => {
    expect(
      ruleSentence({ subject: { kind: 'device', deviceId: 3 }, action: 'block' }, 'Living room TV'),
    ).toBe('Stop Living room TV from reaching the internet')
    expect(ruleSentence({ subject: { kind: 'program', program: 'steam' }, action: 'block' })).toBe(
      'Stop steam from using the network',
    )
    expect(
      ruleSentence({
        subject: { kind: 'websites', names: ['tiktok.com', 'a.com', 'b.com'], deviceId: null },
        action: 'block',
      }),
    ).toBe('Stop tiktok.com and 2 more for the whole home')
  })

  it('says always allow for an allow rule and names the device it is for', () => {
    expect(
      ruleSentence(
        { subject: { kind: 'websites', names: ['school.org'], deviceId: 4 }, action: 'allow' },
        'Anna’s laptop',
      ),
    ).toBe('Always allow school.org for Anna’s laptop')
  })
})

describe('ruleWhenText', () => {
  it('says whether a rule is in its time, switched off or paused', () => {
    expect(ruleWhenText({ enabled: true, inEffect: true }, { state: 'on' })).toBe('In effect now')
    expect(ruleWhenText({ enabled: true, inEffect: false }, { state: 'on' })).toBe(
      'Not in effect right now',
    )
    expect(ruleWhenText({ enabled: false, inEffect: true }, { state: 'on' })).toBe('Switched off')
    expect(ruleWhenText({ enabled: true, inEffect: true }, { state: 'paused' })).toBe('Paused')
  })
})

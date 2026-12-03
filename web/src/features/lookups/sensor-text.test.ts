import { describe, expect, it } from 'vitest'

import { initialLookupSensor, runningLookupSensor } from '@/test/handlers'

import { problemSentence, statusSentence, tipsFor } from './sensor-text'

describe('the sentence about the home name server', () => {
  it('says it is off', () => {
    expect(statusSentence(initialLookupSensor())).toBe('Off. Devices ask their own name server.')
  })

  it('says it needs the background helper', () => {
    const status = { ...initialLookupSensor(), state: 'needsService' } as const
    expect(statusSentence(status)).toMatch(/background helper/)
  })

  it('says it works when it answers its own test', () => {
    expect(statusSentence(runningLookupSensor())).toBe(
      'Working. Devices at home can ask this PC for names.',
    )
  })

  it('says what is wrong when it runs but does not work', () => {
    const failing = { ...runningLookupSensor(), problem: 'upstreamFailing' } as const
    expect(statusSentence(failing)).toMatch(/cannot reach its own name server/)
    const silent = { ...runningLookupSensor(), answering: false }
    expect(statusSentence(silent)).toMatch(/did not answer its own test/)
  })

  it('says why it stopped and that devices use their backup', () => {
    const stopped = { ...initialLookupSensor(), state: 'stopped', problem: 'portInUse' } as const
    expect(statusSentence(stopped)).toMatch(/Another program on this PC/)
    expect(statusSentence(stopped)).toMatch(/Devices use their backup/)
  })

  it('has a sentence for every problem', () => {
    for (const problem of [
      'portInUse',
      'noNetwork',
      'firewall',
      'cannotListen',
      'noUpstream',
      'upstreamFailing',
    ] as const) {
      expect(problemSentence(problem)).toMatch(/\.$/)
    }
    expect(problemSentence(null)).toBe('SpiderRed will try again.')
  })
})

describe('what is good to know', () => {
  it('says nothing when SpiderRed cannot tell', () => {
    expect(tipsFor(runningLookupSensor())).toEqual([])
  })

  it('says nothing about things that are fine', () => {
    const status = runningLookupSensor()
    status.checks = {
      pcUsesItself: true,
      backupNameServer: true,
      addressFromRouter: false,
      networkIsPublic: false,
      hasBattery: false,
      sleepsAfterMinutes: 0,
      ipv6NameServer: false,
    }
    expect(tipsFor(status)).toEqual([])
  })

  it('lists what could go wrong, one sentence each', () => {
    const status = runningLookupSensor()
    status.checks = {
      pcUsesItself: false,
      backupNameServer: false,
      addressFromRouter: true,
      networkIsPublic: true,
      hasBattery: true,
      sleepsAfterMinutes: 30,
      ipv6NameServer: true,
    }
    const tips = tipsFor(status)
    expect(tips.map((tip) => tip.id)).toEqual([
      'router',
      'backup',
      'address',
      'public',
      'battery',
      'sleep',
      'ipv6',
    ])
    expect(tips.find((tip) => tip.id === 'sleep')?.text).toMatch(/after 30 minutes/)
  })
})

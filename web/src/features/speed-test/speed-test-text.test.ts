import { describe, expect, it } from 'vitest'

import { formatMegabits, stepSentence, stepState } from './speed-test-text'

describe('formatMegabits', () => {
  it('keeps one decimal for small speeds and none for big ones', () => {
    expect(formatMegabits(0.84)).toBe('0.8 Mbit/s')
    expect(formatMegabits(9.44)).toBe('9.4 Mbit/s')
    expect(formatMegabits(94.2)).toBe('94 Mbit/s')
    expect(formatMegabits(940.4)).toBe('940 Mbit/s')
  })

  it('writes the same speed in bytes when that is the unit chosen', () => {
    expect(formatMegabits(94.2, 'bytes')).toBe('11.8 MB/s')
    expect(formatMegabits(0.84, 'bytes')).toBe('105 KB/s')
  })

  it('is honest about numbers that are not speeds', () => {
    expect(formatMegabits(Number.NaN)).toBe('unknown')
    expect(formatMegabits(-1)).toBe('unknown')
  })
})

describe('stepState', () => {
  it('tells what is done, what runs now and what waits', () => {
    expect(stepState('latency', 'download')).toBe('done')
    expect(stepState('download', 'download')).toBe('now')
    expect(stepState('upload', 'download')).toBe('waiting')
  })
})

describe('stepSentence', () => {
  it('says each part in words', () => {
    expect(stepSentence('latency')).toMatch(/answers/)
    expect(stepSentence('download')).toMatch(/comes in/)
    expect(stepSentence('upload')).toMatch(/goes out/)
  })
})

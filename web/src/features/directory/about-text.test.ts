import { describe, expect, it } from 'vitest'

import type { About } from '@/api/generated/About'

import { displayTitle, isKnown, selfDescription, showsOriginalName, sourceLine } from './about-text'

function about(changes: Partial<About> = {}): About {
  return {
    title: 'Microsoft Edge',
    category: 'browser',
    explanation: 'A web browser.',
    madeBy: 'Microsoft',
    source: 'directory',
    ...changes,
  }
}

describe('isKnown', () => {
  it('trusts only SpiderRed own list', () => {
    expect(isKnown(about())).toBe(true)
    expect(isKnown(about({ source: 'programFile' }))).toBe(false)
    expect(isKnown(null)).toBe(false)
    expect(isKnown(undefined)).toBe(false)
  })
})

describe('displayTitle', () => {
  it('uses the common name of a program that is known', () => {
    expect(displayTitle('msedge.exe', about())).toBe('Microsoft Edge')
  })

  it('keeps the file name of a program that only describes itself', () => {
    expect(
      displayTitle('msedge.exe', about({ source: 'programFile', title: 'Totally Safe' })),
    ).toBe('msedge.exe')
  })

  it('keeps the name when nothing is known', () => {
    expect(displayTitle('mystery.exe', null)).toBe('mystery.exe')
  })
})

describe('showsOriginalName', () => {
  it('shows the file name under a common name', () => {
    expect(showsOriginalName('msedge.exe', about())).toBe(true)
  })

  it('shows nothing extra when the name is the title, whatever the case', () => {
    expect(showsOriginalName('microsoft edge', about())).toBe(false)
  })

  it('shows nothing extra when there is no common name', () => {
    expect(showsOriginalName('mystery.exe', undefined)).toBe(false)
  })
})

describe('sourceLine', () => {
  it('says a name from a block list is not known and a list can be wrong', () => {
    const line = sourceLine('website', 'ads.example.com', about({ source: 'blockList' }))
    expect(line).toMatch(/does not know this name/)
    expect(line).toMatch(/block list that you switched on/)
  })

  it('says a website name comes from a lookup that a program made', () => {
    expect(sourceLine('website', 'example.com', about())).toMatch(/lookup one of your programs/)
  })
})

describe('selfDescription', () => {
  it('says the words are unchecked and names the maker', () => {
    expect(
      selfDescription(about({ source: 'programFile', title: 'Fast Tool', madeBy: 'Acme' })),
    ).toBe(
      'This program describes itself as “Fast Tool”, from Acme. SpiderRed has not checked this.',
    )
  })

  it('leaves out the maker when there is none', () => {
    expect(selfDescription(about({ madeBy: null, title: 'Fast Tool' }))).toBe(
      'This program describes itself as “Fast Tool”. SpiderRed has not checked this.',
    )
  })
})

describe('sourceLine', () => {
  it('repeats the unchecked claim of a program file', () => {
    expect(sourceLine('program', 'tool.exe', about({ source: 'programFile' }))).toMatch(
      /has not checked this/,
    )
  })

  it('warns that a program is known only by its file name', () => {
    expect(sourceLine('program', 'tool.exe', about())).toMatch(/by its file name, “tool\.exe”/)
  })

  it('warns that a website name can be wrong', () => {
    expect(sourceLine('website', 'example.com', about())).toMatch(/can be wrong/)
  })
})

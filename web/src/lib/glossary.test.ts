import { describe, expect, it } from 'vitest'

import { GLOSSARY, GLOSSARY_IDS, searchGlossary } from './glossary'

/** Words that frighten people. The copy rules say to leave them out unless something is unsafe. */
const FEAR_WORDS = /threat|attack|dangerous|malicious|hacker|danger|warning/i

function sentences(text: string): string[] {
  return text.split(/(?<=[.!?])\s+/)
}

function wordCount(sentence: string): number {
  return sentence.split(/\s+/).length
}

describe('the glossary', () => {
  it('names every entry in lower case with dashes', () => {
    for (const id of GLOSSARY_IDS) {
      expect(id).toMatch(/^[a-z]+(-[a-z]+)*$/)
    }
  })

  it('asks a question and answers it with short sentences', () => {
    for (const id of GLOSSARY_IDS) {
      const { question, short } = GLOSSARY[id]
      expect(question, id).toMatch(/\?$/)
      expect(short, id).toMatch(/\.$/)
      const parts = sentences(short)
      expect(parts.length, id).toBeLessThanOrEqual(2)
      for (const part of parts) {
        expect(wordCount(part), `${id}: ${part}`).toBeLessThanOrEqual(20)
      }
    }
  })

  it('ends longer text with a full stop', () => {
    for (const id of GLOSSARY_IDS) {
      const { more } = GLOSSARY[id]
      if (more !== undefined) expect(more, id).toMatch(/\.$/)
    }
  })

  it('leaves out words that frighten people', () => {
    for (const id of GLOSSARY_IDS) {
      const entry = GLOSSARY[id]
      const text = [entry.term, entry.question, entry.short, entry.more ?? ''].join(' ')
      expect(text, id).not.toMatch(FEAR_WORDS)
    }
  })

  it('uses each term and question once, and writes other words in lower case', () => {
    const terms = GLOSSARY_IDS.map((id) => GLOSSARY[id].term)
    const questions = GLOSSARY_IDS.map((id) => GLOSSARY[id].question)
    expect(new Set(terms).size).toBe(terms.length)
    expect(new Set(questions).size).toBe(questions.length)
    for (const id of GLOSSARY_IDS) {
      for (const alias of GLOSSARY[id].aliases ?? []) {
        expect(alias, id).toBe(alias.toLowerCase())
      }
    }
  })

  it('lists the words in alphabetical order', () => {
    const terms = GLOSSARY_IDS.map((id) => GLOSSARY[id].term.toLowerCase())
    expect(terms).toEqual([...terms].sort((a, b) => a.localeCompare(b, 'en')))
  })
})

describe('searching the glossary', () => {
  it('finds every word when nothing is typed', () => {
    expect(searchGlossary('')).toEqual([...GLOSSARY_IDS])
    expect(searchGlossary('   ')).toEqual([...GLOSSARY_IDS])
  })

  it('finds a word by another name it goes by, ignoring case', () => {
    expect(searchGlossary('DNS')).toContain('name-server')
    expect(searchGlossary('svchost')).toEqual(['service-host'])
    expect(searchGlossary('MAC address')).toContain('hardware-address')
  })

  it('finds nothing for a word that is not explained', () => {
    expect(searchGlossary('zzzzqq')).toEqual([])
  })
})

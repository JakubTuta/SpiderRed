import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { GLOSSARY, GLOSSARY_IDS } from '@/lib/glossary'
import { renderWithProviders } from '@/test/render'

import { HelpPage } from './help-page'
import { HOW_TOS, QUESTIONS } from './questions'

describe('the Help page', () => {
  it('explains every word, each under its own heading', () => {
    renderWithProviders(<HelpPage />)
    const words = screen.getByRole('region', { name: 'Words explained' })
    for (const id of GLOSSARY_IDS) {
      const entry = GLOSSARY[id]
      expect(within(words).getByRole('heading', { name: entry.term })).toBeInTheDocument()
      expect(within(words).getByText(entry.short)).toBeInTheDocument()
    }
  })

  it('answers the questions people ask, each in a section that opens', async () => {
    const user = userEvent.setup()
    renderWithProviders(<HelpPage />)
    const questions = screen.getByRole('region', { name: 'Questions people ask' })

    for (const item of QUESTIONS) {
      expect(within(questions).getByText(item.question)).toBeInTheDocument()
    }
    const first = QUESTIONS[0]
    if (!first) throw new Error('no questions')
    const answer = within(questions).getByText(first.answer[0] ?? '')
    expect(answer).not.toBeVisible()

    await user.click(within(questions).getByText(first.question))

    expect(answer).toBeVisible()
  })

  it('walks through the things people want to do, step by step', async () => {
    const user = userEvent.setup()
    renderWithProviders(<HelpPage />)
    const howTo = screen.getByRole('region', { name: 'How do I…?' })

    expect(HOW_TOS).toHaveLength(5)
    for (const item of HOW_TOS) {
      expect(within(howTo).getByText(item.title)).toBeInTheDocument()
    }
    const first = HOW_TOS[0]
    if (!first) throw new Error('no how-to')
    const steps = within(howTo).getByRole('list', { name: `Steps: ${first.title}`, hidden: true })
    expect(steps).not.toBeVisible()

    await user.click(within(howTo).getByText(first.title))

    expect(steps).toBeVisible()
    expect(within(steps).getAllByRole('listitem')).toHaveLength(first.steps.length)
  })

  it('narrows the list as the person types', async () => {
    const user = userEvent.setup()
    renderWithProviders(<HelpPage />)

    await user.type(screen.getByRole('searchbox', { name: 'Find a word' }), 'router')

    expect(screen.getByRole('heading', { name: 'Router' })).toBeInTheDocument()
    expect(screen.queryByRole('heading', { name: 'Tray' })).not.toBeInTheDocument()
    expect(screen.getByRole('status')).toHaveTextContent(/words? found/)
  })

  it('finds a word by another name it goes by', async () => {
    const user = userEvent.setup()
    renderWithProviders(<HelpPage />)

    await user.type(screen.getByRole('searchbox', { name: 'Find a word' }), 'dns')

    expect(screen.getByRole('heading', { name: 'Name server (DNS)' })).toBeInTheDocument()
  })

  it('says so when no word matches', async () => {
    const user = userEvent.setup()
    renderWithProviders(<HelpPage />)

    await user.type(screen.getByRole('searchbox', { name: 'Find a word' }), 'zzzzqq')

    expect(screen.getByText('No word matches “zzzzqq”')).toBeInTheDocument()
    expect(screen.queryByRole('heading', { name: 'Router' })).not.toBeInTheDocument()
  })

  it('moves to the word that the address names', () => {
    renderWithProviders(<HelpPage focus="word-cdn" />)
    expect(screen.getByRole('heading', { name: 'Delivery network (CDN)' })).toHaveFocus()
  })
})

import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { GLOSSARY, GLOSSARY_IDS } from '@/lib/glossary'
import { renderApp, renderWithProviders } from '@/test/render'

import { LearnPage } from './learn-page'
import { HOW_TOS, QUESTIONS } from './questions'

describe('the Learn page', () => {
  it('explains every word, each under its own heading', () => {
    renderWithProviders(<LearnPage />)
    const words = screen.getByRole('region', { name: 'Words explained' })
    for (const id of GLOSSARY_IDS) {
      const entry = GLOSSARY[id]
      expect(within(words).getByRole('heading', { name: entry.term })).toBeInTheDocument()
      expect(within(words).getByText(entry.short)).toBeInTheDocument()
    }
  })

  it('answers the questions people ask, each in a section that opens', async () => {
    const user = userEvent.setup()
    renderWithProviders(<LearnPage />)
    const questions = screen.getByRole('region', { name: 'Common questions' })

    for (const item of QUESTIONS) {
      expect(within(questions).getByRole('button', { name: item.question })).toHaveAttribute(
        'aria-expanded',
        'false',
      )
    }
    const first = QUESTIONS[0]
    if (!first) throw new Error('no questions')
    const answer = first.answer[0] ?? ''
    expect(within(questions).queryByText(answer)).not.toBeInTheDocument()

    await user.click(within(questions).getByRole('button', { name: first.question }))

    expect(within(questions).getByText(answer)).toBeVisible()
  })

  it('walks through the things people want to do, step by step', async () => {
    const user = userEvent.setup()
    renderWithProviders(<LearnPage />)
    const howTo = screen.getByRole('region', { name: 'How do I…' })

    expect(HOW_TOS).toHaveLength(6)
    for (const item of HOW_TOS) {
      expect(within(howTo).getByRole('button', { name: item.title })).toBeInTheDocument()
    }
    const first = HOW_TOS[0]
    if (!first) throw new Error('no how-to')
    expect(within(howTo).queryByRole('list', { name: `Steps: ${first.title}` })).toBeNull()

    await user.click(within(howTo).getByRole('button', { name: first.title }))

    const steps = within(howTo).getByRole('list', { name: `Steps: ${first.title}` })
    expect(within(steps).getAllByRole('listitem')).toHaveLength(first.steps.length)
  })

  it('names only pages that exist', () => {
    const text = [
      ...HOW_TOS.flatMap((item) => item.steps),
      ...QUESTIONS.flatMap((item) => item.answer),
    ].join(' ')
    expect(text).not.toMatch(/\b(Open|the) (Usage|Protection|Help)\b/)
    expect(text).not.toMatch(/Protection page|Usage page/)
  })

  it('narrows the list as the person types', async () => {
    const user = userEvent.setup()
    renderWithProviders(<LearnPage />)

    await user.type(screen.getByRole('searchbox', { name: 'Find a word' }), 'router')

    expect(screen.getByRole('heading', { name: 'Router' })).toBeInTheDocument()
    expect(screen.queryByRole('heading', { name: 'Tray' })).not.toBeInTheDocument()
    expect(screen.getByRole('status')).toHaveTextContent(/words? found/)
  })

  it('finds a word by another name it goes by', async () => {
    const user = userEvent.setup()
    renderWithProviders(<LearnPage />)

    await user.type(screen.getByRole('searchbox', { name: 'Find a word' }), 'dns')

    expect(screen.getByRole('heading', { name: 'Name server (DNS)' })).toBeInTheDocument()
  })

  it('says so when no word matches', async () => {
    const user = userEvent.setup()
    renderWithProviders(<LearnPage />)

    await user.type(screen.getByRole('searchbox', { name: 'Find a word' }), 'zzzzqq')

    expect(screen.getByText('No word matches “zzzzqq”')).toBeInTheDocument()
    expect(screen.queryByRole('heading', { name: 'Router' })).not.toBeInTheDocument()
  })

  it('moves to the word that the address names', () => {
    renderWithProviders(<LearnPage focus="word-cdn" />)
    expect(screen.getByRole('heading', { name: 'Delivery network (CDN)' })).toHaveFocus()
  })

  it('opens the question that the address names, and leaves the others closed', () => {
    renderWithProviders(<LearnPage focus="question-no-website-name" />)

    const question = 'Why does a program show only an address and no website name?'
    expect(screen.getByRole('button', { name: question })).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByText(/HTTPS is not the reason/)).toBeVisible()
    expect(
      screen.getByRole('button', { name: 'How does SpiderRed know the website names?' }),
    ).toHaveAttribute('aria-expanded', 'false')
  })

  it('is the page that the menu calls Learn', async () => {
    await renderApp('/learn')
    expect(await screen.findByRole('heading', { level: 1, name: 'Learn' })).toBeInTheDocument()
  })
})

import { screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { GLOSSARY, GLOSSARY_IDS } from '@/lib/glossary'
import { renderWithProviders } from '@/test/render'

import { HelpPage } from './help-page'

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

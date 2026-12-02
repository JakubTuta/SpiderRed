import { useEffect, useState } from 'react'

import { EmptyState } from '@/components/layout/state-views'
import { Card, CardContent } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { plural } from '@/lib/format'
import { GLOSSARY, searchGlossary } from '@/lib/glossary'

/** The id of the heading for one word. Links to `/help#word-router` jump to it. */
export function wordAnchor(id: string): string {
  return `word-${id}`
}

/**
 * Answers to the questions people ask about the words SpiderRed uses.
 * `focus` is the part of the address after `#`: when it names a word, that word is shown.
 */
export function HelpPage({ focus }: { focus?: string }) {
  const [query, setQuery] = useState('')
  const found = searchGlossary(query)

  useEffect(() => {
    if (!focus?.startsWith('word-')) return
    const heading = document.getElementById(focus)
    heading?.scrollIntoView()
    heading?.focus()
  }, [focus])

  return (
    <section aria-labelledby="help-heading" className="space-y-6">
      <div>
        <h2 id="help-heading" className="text-2xl font-semibold tracking-tight">
          Help
        </h2>
        <p className="text-sm text-muted-foreground">
          Short answers about the words you see in SpiderRed.
        </p>
      </div>

      <section aria-labelledby="words-heading" className="space-y-3">
        <h3 id="words-heading" className="text-lg font-semibold">
          Words explained
        </h3>
        <div className="space-y-1.5">
          <Label htmlFor="find-word">Find a word</Label>
          <Input
            id="find-word"
            type="search"
            value={query}
            placeholder="For example: router"
            onChange={(event) => {
              setQuery(event.target.value)
            }}
          />
          <p role="status" className="text-sm text-muted-foreground">
            {query.trim() === '' ? null : `${plural(found.length, 'word')} found`}
          </p>
        </div>

        {found.length === 0 ? (
          <EmptyState title={`No word matches “${query.trim()}”`}>
            Try a shorter word, or clear the box to see them all.
          </EmptyState>
        ) : (
          <ul className="space-y-3">
            {found.map((id) => {
              const entry = GLOSSARY[id]
              return (
                <li key={id}>
                  <Card>
                    <CardContent className="space-y-1">
                      <h4
                        id={wordAnchor(id)}
                        tabIndex={-1}
                        className="scroll-mt-4 font-medium focus-visible:outline-none"
                      >
                        {entry.term}
                      </h4>
                      <p className="text-sm text-muted-foreground">{entry.question}</p>
                      <p className="text-sm">{entry.short}</p>
                      {entry.more ? <p className="text-sm">{entry.more}</p> : null}
                    </CardContent>
                  </Card>
                </li>
              )
            })}
          </ul>
        )}
      </section>
    </section>
  )
}

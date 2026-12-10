import { useEffect, useState } from 'react'

import { EmptyState } from '@/components/layout/state-views'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { WelcomeDialog } from '@/features/onboarding/welcome-dialog'
import { plural } from '@/lib/format'
import { GLOSSARY, searchGlossary } from '@/lib/glossary'
import { rememberWelcomeSeen } from '@/lib/welcome'

import { HOW_TOS, QUESTIONS } from './questions'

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
  const [welcomeOpen, setWelcomeOpen] = useState(false)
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
          Short answers about SpiderRed and the words you see in it.
        </p>
      </div>

      <section aria-labelledby="start-heading" className="space-y-3">
        <h3 id="start-heading" className="text-lg font-semibold">
          Getting started
        </h3>
        <p className="text-sm text-muted-foreground">
          A short tour of what SpiderRed does, what it never does, and where to find things.
        </p>
        <Button
          variant="outline"
          onClick={() => {
            setWelcomeOpen(true)
          }}
        >
          Show the welcome again
        </Button>
        <WelcomeDialog
          open={welcomeOpen}
          onOpenChange={(next) => {
            setWelcomeOpen(next)
            if (!next) rememberWelcomeSeen()
          }}
        />
      </section>

      <section aria-labelledby="how-to-heading" className="space-y-3">
        <h3 id="how-to-heading" className="text-lg font-semibold">
          How do I…?
        </h3>
        <div className="space-y-2">
          {HOW_TOS.map((item) => (
            <details key={item.id} className="rounded-lg border px-4 py-3">
              <summary className="cursor-pointer text-sm font-medium">{item.title}</summary>
              <ol
                aria-label={`Steps: ${item.title}`}
                className="mt-2 list-decimal space-y-1 pl-5 text-sm text-muted-foreground"
              >
                {item.steps.map((step) => (
                  <li key={step}>{step}</li>
                ))}
              </ol>
            </details>
          ))}
        </div>
      </section>

      <section aria-labelledby="questions-heading" className="space-y-3">
        <h3 id="questions-heading" className="text-lg font-semibold">
          Questions people ask
        </h3>
        <div className="space-y-2">
          {QUESTIONS.map((item) => (
            <details key={item.id} className="rounded-lg border px-4 py-3">
              <summary className="cursor-pointer text-sm font-medium">{item.question}</summary>
              <div className="mt-2 space-y-2 text-sm text-muted-foreground">
                {item.answer.map((paragraph) => (
                  <p key={paragraph}>{paragraph}</p>
                ))}
              </div>
            </details>
          ))}
        </div>
      </section>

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

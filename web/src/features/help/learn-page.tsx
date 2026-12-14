import { useEffect, useState } from 'react'

import { Button } from '@/components/kit/button'
import { SearchField } from '@/components/kit/controls'
import { Disclosure } from '@/components/kit/disclosure'
import { Icon } from '@/components/kit/icon'
import { EmptyState } from '@/components/kit/states'
import { Card, PageColumn, PageHeader, Section, SectionHeader } from '@/components/kit/surfaces'
import { WelcomeDialog } from '@/features/onboarding/welcome-dialog'
import { plural } from '@/lib/format'
import { GLOSSARY, searchGlossary } from '@/lib/glossary'
import { rememberWelcomeSeen } from '@/lib/screen-flags'

import { HOW_TOS, QUESTIONS } from './questions'
import { questionAnchor, wordAnchor } from './word-anchor'

/**
 * Answers to the questions people ask, and the words SpiderRed uses.
 * `focus` is the part of the address after `#`: when it names a word, that word is shown, and
 * when it names a question (`question-<id>`), that question is open.
 */
export function LearnPage({ focus }: { focus?: string }) {
  const [query, setQuery] = useState('')
  const [welcomeOpen, setWelcomeOpen] = useState(false)
  const found = searchGlossary(query)
  const openQuestion = focus?.startsWith('question-') === true ? focus : undefined

  useEffect(() => {
    if (!focus?.startsWith('word-') && !focus?.startsWith('question-')) return
    const heading = document.getElementById(focus)
    heading?.scrollIntoView()
    heading?.focus()
  }, [focus])

  return (
    <PageColumn>
      <PageHeader title="Learn" subtitle="Plain answers about your network and about SpiderRed.">
        <Button
          icon="play"
          onClick={() => {
            setWelcomeOpen(true)
          }}
        >
          Show the welcome tour
        </Button>
      </PageHeader>
      <WelcomeDialog
        open={welcomeOpen}
        onOpenChange={(next) => {
          setWelcomeOpen(next)
          if (!next) rememberWelcomeSeen()
        }}
      />

      <section aria-label="How do I…" className="flex flex-col gap-3.5">
        <SectionHeader title="How do I…" />
        <div className="grid gap-4 md:grid-cols-2 md:items-start">
          {HOW_TOS.map((item) => (
            <Card key={item.id} className="overflow-hidden">
              <Disclosure
                title={
                  <span className="flex items-start gap-3">
                    <Icon name={item.icon} className="mt-0.5 shrink-0 text-brand-text" />
                    {item.title}
                  </span>
                }
              >
                <ol
                  aria-label={`Steps: ${item.title}`}
                  className="m-0 flex list-decimal flex-col gap-2 pl-8 text-sm leading-normal text-text2"
                >
                  {item.steps.map((step) => (
                    <li key={step}>{step}</li>
                  ))}
                </ol>
              </Disclosure>
            </Card>
          ))}
        </div>
      </section>

      <Section aria-label="Words explained">
        <SectionHeader title="Words explained">
          <SearchField
            label="Find a word"
            value={query}
            placeholder="Try modem, MAC or DNS"
            className="w-full sm:w-80"
            onChange={(event) => {
              setQuery(event.target.value)
            }}
          />
        </SectionHeader>
        <p role="status" className="sr-only">
          {query.trim() === '' ? null : `${plural(found.length, 'word')} found`}
        </p>

        {found.length === 0 ? (
          <EmptyState title={`No word matches “${query.trim()}”`}>
            Try a shorter word, or clear the box to see them all.
          </EmptyState>
        ) : (
          <ul className="m-0 grid list-none grid-cols-[repeat(auto-fit,minmax(min(300px,100%),1fr))] gap-x-8 gap-y-[18px] p-0">
            {found.map((id) => {
              const entry = GLOSSARY[id]
              return (
                <li key={id} className="flex flex-col gap-1">
                  <h3
                    id={wordAnchor(id)}
                    tabIndex={-1}
                    className="scroll-mt-4 font-semibold focus-visible:outline-none"
                  >
                    {entry.term}
                  </h3>
                  <p className="text-sm text-muted-foreground">{entry.question}</p>
                  <p className="text-sm leading-normal text-text2">{entry.short}</p>
                  {entry.more ? (
                    <p className="text-sm leading-normal text-text2">{entry.more}</p>
                  ) : null}
                </li>
              )
            })}
          </ul>
        )}
      </Section>

      <section aria-label="Common questions" className="flex flex-col gap-3.5">
        <SectionHeader title="Common questions" />
        <Card className="overflow-hidden">
          {QUESTIONS.map((item, index) => (
            <div
              key={item.id}
              id={questionAnchor(item.id)}
              className={index > 0 ? 'border-t border-border' : undefined}
            >
              <Disclosure
                title={item.question}
                defaultOpen={openQuestion === questionAnchor(item.id)}
              >
                <div className="flex max-w-[760px] flex-col gap-2 text-sm leading-normal text-text2">
                  {item.answer.map((paragraph) => (
                    <p key={paragraph}>{paragraph}</p>
                  ))}
                </div>
              </Disclosure>
            </div>
          ))}
        </Card>
      </section>
    </PageColumn>
  )
}

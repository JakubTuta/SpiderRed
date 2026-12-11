import { useId, useState } from 'react'

import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { NameCheck } from '@/api/generated/NameCheck'
import { Button } from '@/components/kit/button'
import { Chip } from '@/components/kit/labels'
import { TextField } from '@/components/kit/controls'
import { ErrorState } from '@/components/kit/states'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { useBlockLists } from '@/features/blocking/use-block-lists'
import { useCreateRule, useRules } from '@/features/blocking/use-blocking'
import { ruleSentence } from '@/features/blocking/rule-text'

import { checkSentence } from './ad-blocker-text'
import { useNameCheck } from './use-ad-blocker'

const OUTCOMES = {
  blocked: { word: 'Blocked', tone: 'warn', icon: 'ban' },
  watched: { word: 'Watched', tone: 'line', icon: 'eye' },
  allowed: { word: 'Allowed', tone: 'good', icon: 'check' },
  spared: { word: 'Spared', tone: 'good', icon: 'shieldOk' },
  open: { word: 'Open', tone: 'neutral', icon: 'globe' },
} as const satisfies Record<
  NameCheck['outcome'],
  {
    word: string
    tone: 'warn' | 'line' | 'good' | 'neutral'
    icon: 'ban' | 'eye' | 'check' | 'shieldOk' | 'globe'
  }
>

/**
 * A box to type a website and see what stops it, with a button to always allow it (ADR-045). It
 * checks the whole home: a rule for one device is not part of it.
 */
export function WhyBlocked({ status }: { status: BlockingStatus }) {
  const nameId = useId()
  const [typed, setTyped] = useState('')
  const [asked, setAsked] = useState('')
  const check = useNameCheck(asked)

  return (
    <Section aria-label="Why is this blocked?">
      <SectionHeader
        title="Why is this blocked?"
        hint="Type a website name or paste an address. SpiderRed says which rule or list stops it, if one does."
      />
      <form
        className="flex flex-wrap items-end gap-3"
        onSubmit={(event) => {
          event.preventDefault()
          setAsked(typed.trim())
        }}
      >
        <label htmlFor={nameId} className="flex min-w-[240px] flex-1 flex-col gap-1.5">
          <span className="text-sm font-semibold">Website to check</span>
          <TextField
            id={nameId}
            value={typed}
            placeholder="example.com"
            autoComplete="off"
            spellCheck={false}
            className="h-11"
            onChange={(event) => {
              setTyped(event.target.value)
            }}
          />
        </label>
        <Button type="submit" variant="primary" className="h-11" disabled={typed.trim() === ''}>
          Check
        </Button>
      </form>
      {check.isPending && asked !== '' ? (
        <p role="status" className="text-sm text-muted-foreground">
          Checking…
        </p>
      ) : null}
      {check.isError ? (
        <ErrorState message={check.error.message} onRetry={() => void check.refetch()} />
      ) : null}
      {check.isSuccess ? <Result check={check.data} status={status} /> : null}
    </Section>
  )
}

function Result({ check, status }: { check: NameCheck; status: BlockingStatus }) {
  const rules = useRules()
  const lists = useBlockLists()
  const allow = useCreateRule()
  const canChange = status.canChange && status.state !== 'needsService'

  const rule = rules.data?.find((other) => other.id === check.ruleId)
  const list = lists.data?.find((other) => other.id === check.listId)
  const source = rule
    ? `your rule "${ruleSentence(rule)}"`
    : list
      ? `the list ${list.title}`
      : check.ruleId !== null
        ? 'one of your rules'
        : check.listId !== null
          ? 'a block list'
          : null
  const look = OUTCOMES[check.outcome]

  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-3 rounded-2xl border border-border px-5 py-4">
      <Chip tone={look.tone} icon={look.icon}>
        {look.word}
      </Chip>
      <div className="min-w-[240px] flex-1">
        <p role="status" className="font-semibold">
          {checkSentence(check, source)}
        </p>
        {check.outcome === 'open' && status.state === 'paused' ? (
          <p className="text-sm text-muted-foreground">Blocking is paused right now.</p>
        ) : null}
        {check.outcome === 'blocked' && !canChange ? (
          <p className="text-sm text-muted-foreground">
            Only a Windows administrator can allow a website.
          </p>
        ) : null}
        {allow.isError ? (
          <p role="alert" className="text-sm font-medium text-warn">
            {allow.error.message}
          </p>
        ) : null}
        <p className="mt-1 text-xs text-muted-foreground">
          This checks the name for the whole home. A name that only points to a blocked name is
          checked when a device asks for it.
        </p>
      </div>
      {check.outcome === 'blocked' ? (
        <Button
          size="sm"
          disabled={!canChange || allow.isPending}
          onClick={() => {
            allow.mutate({
              subject: { kind: 'websites', names: [check.name], deviceId: null },
              action: 'allow',
              mode: 'enforce',
              timing: { kind: 'always' },
            })
          }}
        >
          Always allow {check.name}
        </Button>
      ) : null}
    </div>
  )
}

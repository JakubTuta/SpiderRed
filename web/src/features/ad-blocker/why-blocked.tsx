import { useId, useState } from 'react'

import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { NameCheck } from '@/api/generated/NameCheck'
import { ErrorState } from '@/components/layout/state-views'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { useBlockLists } from '@/features/blocking/use-block-lists'
import { useCreateRule, useRules } from '@/features/blocking/use-blocking'
import { ruleTitle } from '@/features/blocking/rule-text'

import { checkSentence } from './ad-blocker-text'
import { useNameCheck } from './use-ad-blocker'

/**
 * A box to type a website and see what stops it, with a button to always allow it (ADR-045). It
 * checks the whole home: a rule for one device is not part of it.
 */
export function WhyBlocked({ status }: { status: BlockingStatus }) {
  const inputId = useId()
  const [typed, setTyped] = useState('')
  const [asked, setAsked] = useState('')
  const check = useNameCheck(asked)

  return (
    <div className="space-y-3 border-t pt-4">
      <h3 className="font-medium">Why is a website blocked?</h3>
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(event) => {
          event.preventDefault()
          setAsked(typed.trim())
        }}
      >
        <div className="space-y-1">
          <Label htmlFor={inputId}>Website to check</Label>
          <Input
            id={inputId}
            value={typed}
            placeholder="example.com"
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => {
              setTyped(event.target.value)
            }}
          />
        </div>
        <Button type="submit" variant="outline" disabled={typed.trim() === ''}>
          Check
        </Button>
      </form>
      {asked === '' ? (
        <p className="text-sm text-muted-foreground">
          Type a website, or paste its address. SpiderRed says which rule or list stops it, if one
          does.
        </p>
      ) : null}
      {check.isPending && asked !== '' ? (
        <p role="status" className="text-sm text-muted-foreground">
          Checking…
        </p>
      ) : null}
      {check.isError ? (
        <ErrorState message={check.error.message} onRetry={() => void check.refetch()} />
      ) : null}
      {check.isSuccess ? <Result check={check.data} status={status} /> : null}
    </div>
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
    ? `your rule for ${ruleTitle(rule)}`
    : list
      ? `the list ${list.title}`
      : check.ruleId !== null
        ? 'one of your rules'
        : check.listId !== null
          ? 'a block list'
          : null

  return (
    <div className="space-y-2">
      <p role="status" className="text-sm font-medium">
        {checkSentence(check, source)}
      </p>
      {check.outcome === 'open' && status.state === 'paused' ? (
        <p className="text-sm text-muted-foreground">Blocking is paused right now.</p>
      ) : null}
      {check.outcome === 'blocked' ? (
        <div className="space-y-1">
          <Button
            variant="outline"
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
          {canChange ? null : (
            <p className="text-sm text-muted-foreground">
              Only a Windows administrator can allow a website.
            </p>
          )}
          {allow.isError ? (
            <p role="alert" className="text-sm text-destructive">
              {allow.error.message}
            </p>
          ) : null}
        </div>
      ) : null}
      <p className="text-xs text-muted-foreground">
        This checks the name you typed for the whole home. A name that only points to a blocked name
        is checked when a device asks for it.
      </p>
    </div>
  )
}

import { useState, type SyntheticEvent } from 'react'

import type { CreateRuleRequest } from '@/api/generated/CreateRuleRequest'

import { DEFAULT_DRAFT, draftToTiming, type TimingDraft } from './timing-draft'
import { useBlocking, useCreateRule } from './use-blocking'

/** How a rule that was just made acts. */
export type RuleOutcome = 'blocked' | 'watching' | 'allowed'

/** The part of a rule that the form itself decides. The hook adds the mode and the timing. */
export type RuleChoice = Pick<CreateRuleRequest, 'subject' | 'action'>

/**
 * What the three rule dialogs share: whether the person may change rules, the timing and
 * "watch first" fields, the check before sending, and what was made. `done` is set once the rule
 * exists, with the id of the change that made it so Undo takes back that change and no other.
 */
export function useRuleForm() {
  const status = useBlocking()
  const create = useCreateRule()
  const [watchFirst, setWatchFirst] = useState(false)
  const [draft, setDraft] = useState<TimingDraft>(DEFAULT_DRAFT)
  const [mistake, setMistake] = useState<string | null>(null)
  const [done, setDone] = useState<{ kind: RuleOutcome; changeId: number | null } | null>(null)

  const canChange = status.data?.canChange === true && status.data.state !== 'needsService'

  /**
   * Makes the rule. `rule` is a text when the form found a mistake of its own: it is shown and
   * nothing is sent.
   */
  const submit = (event: SyntheticEvent, rule: RuleChoice | string) => {
    event.preventDefault()
    if (typeof rule === 'string') {
      setMistake(rule)
      return
    }
    const timing = draftToTiming(draft, new Date())
    if (!timing.ok) {
      setMistake(timing.message)
      return
    }
    setMistake(null)
    const watching = rule.action === 'block' && watchFirst
    create.mutate(
      { ...rule, mode: watching ? 'watchOnly' : 'enforce', timing: timing.timing },
      {
        onSuccess: ({ changeId }) => {
          setDone({
            kind: rule.action === 'allow' ? 'allowed' : watching ? 'watching' : 'blocked',
            changeId,
          })
        },
      },
    )
  }

  return {
    status,
    canChange,
    create,
    watchFirst,
    setWatchFirst,
    draft,
    setDraft,
    mistake,
    done,
    submit,
  }
}

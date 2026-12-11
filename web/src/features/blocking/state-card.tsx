import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { BlockList } from '@/api/generated/BlockList'
import type { PauseChoice } from '@/api/generated/PauseChoice'
import type { Rule } from '@/api/generated/Rule'
import { Button } from '@/components/kit/button'
import { Tile } from '@/components/kit/labels'
import { AdminLock, Unavailable } from '@/components/kit/messages'
import { Section } from '@/components/kit/surfaces'

import { blockingOnSentence, pauseText } from './rule-text'
import { usePauseBlocking } from './use-blocking'

const PAUSES: { choice: PauseChoice; label: string; ariaLabel: string }[] = [
  { choice: 'fifteenMinutes', label: '15 minutes', ariaLabel: 'Pause for 15 minutes' },
  { choice: 'oneHour', label: '1 hour', ariaLabel: 'Pause for 1 hour' },
  {
    choice: 'untilResumed',
    label: 'Until I switch it on',
    ariaLabel: 'Pause until I switch it on',
  },
]

const HEADINGS = {
  on: 'Blocking is on',
  paused: 'Blocking is paused',
  notWorking: 'Blocking is not working',
  needsService: 'Blocking needs the helper',
} as const satisfies Record<BlockingStatus['state'], string>

function sentence(status: BlockingStatus, rules: Rule[], lists: BlockList[]): string {
  switch (status.state) {
    case 'needsService':
      return "Blocking needs SpiderRed's background helper. It is not running right now."
    case 'paused':
      return pauseText(status)
    case 'notWorking':
      return 'Windows did not accept the blocks. SpiderRed tries again every minute, and nothing stays blocked by accident.'
    case 'on':
      return `${blockingOnSentence(status, rules, lists).replace(/^Blocking is on\. /, '')} If SpiderRed ever stops working, blocking stops and the internet keeps working.`
  }
}

/** How blocking is doing, and the buttons that pause it or switch it on again. */
export function StateCard({
  status,
  rules,
  lists,
}: {
  status: BlockingStatus
  rules: Rule[]
  lists: BlockList[]
}) {
  const pause = usePauseBlocking()
  const canChange = status.canChange && status.state !== 'needsService'

  return (
    <Section aria-label="Blocking state" className="gap-3">
      <div className="flex flex-wrap items-center gap-x-5 gap-y-4">
        <Tile icon={status.state === 'on' ? 'shieldOk' : 'shield'} size={56} />
        <div className="min-w-[260px] flex-1">
          <h2 className="text-[21px] font-semibold tracking-tight">{HEADINGS[status.state]}</h2>
          <p role="status" className="mt-1 text-text2">
            {sentence(status, rules, lists)}
          </p>
        </div>
        {status.state === 'needsService' ? null : status.state === 'paused' ? (
          <Button
            variant="primary"
            icon="play"
            disabled={!canChange || pause.isPending}
            onClick={() => {
              pause.mutate('resume')
            }}
          >
            Switch blocking on
          </Button>
        ) : (
          <div
            role="group"
            aria-label="Pause blocking"
            className="flex flex-wrap items-center gap-2"
          >
            <span aria-hidden="true" className="text-sm text-muted-foreground">
              Pause:
            </span>
            {PAUSES.map((item) => (
              <Button
                key={item.choice}
                size="sm"
                aria-label={item.ariaLabel}
                disabled={!canChange || pause.isPending}
                onClick={() => {
                  pause.mutate(item.choice)
                }}
              >
                {item.label}
              </Button>
            ))}
          </div>
        )}
      </div>
      {status.state === 'needsService' ? (
        <Unavailable title="You can look at everything, but not change it">
          Blocking only works while SpiderRed&apos;s background helper runs.
        </Unavailable>
      ) : !status.canChange ? (
        <AdminLock />
      ) : null}
      {pause.isError ? (
        <p role="alert" className="text-sm font-medium text-warn">
          {pause.error.message}
        </p>
      ) : null}
    </Section>
  )
}

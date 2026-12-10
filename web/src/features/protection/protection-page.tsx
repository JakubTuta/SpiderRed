import type { ReactNode } from 'react'

import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { BlockList } from '@/api/generated/BlockList'
import type { Change } from '@/api/generated/Change'
import type { PauseChoice } from '@/api/generated/PauseChoice'
import type { Rule } from '@/api/generated/Rule'
import { EmptyState, Query } from '@/components/layout/state-views'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { Switch } from '@/components/ui/switch'
import { AdBlockerCard } from '@/features/ad-blocker/ad-blocker-card'
import { doesNotAskThisPc } from '@/features/blocking/block-device-dialog'
import { BlockListsCard } from '@/features/blocking/block-lists-card'
import { BlockWebsitesDialog } from '@/features/blocking/block-websites-dialog'
import { ReadOnlyNote } from '@/features/blocking/read-only-note'
import {
  blockingOnSentence,
  hitsText,
  pauseText,
  ruleStateText,
  ruleTitle,
  timingText,
  websitesText,
} from '@/features/blocking/rule-text'
import { useBlockLists } from '@/features/blocking/use-block-lists'
import {
  useBlocking,
  useChanges,
  useDeleteRule,
  usePauseBlocking,
  useRules,
  useUndoChange,
  useUpdateRule,
} from '@/features/blocking/use-blocking'
import { useDevices } from '@/features/devices/use-devices'
import { LookupsSection } from '@/features/lookups/lookups-section'
import { NameServerCard } from '@/features/lookups/name-server-card'
import { useLookupSensor } from '@/features/lookups/use-lookups'
import { timeAgo } from '@/lib/format'

/**
 * Everything about stopping programs, devices and websites: how it is going, the home name
 * server that website rules and lists need, the rules, the block lists, which devices ask this PC
 * for names and what changed (ADR-030, ADR-032, ADR-033, ADR-034).
 */
export function ProtectionPage() {
  const status = useBlocking()
  const rules = useRules()
  const lists = useBlockLists()

  return (
    <section aria-labelledby="protection-heading" className="space-y-4">
      <div>
        <h2 id="protection-heading" className="text-2xl font-semibold tracking-tight">
          Protection
        </h2>
        <p className="text-sm text-muted-foreground">
          Stop a program on this PC from using the network, stop a device at home from using the
          internet, or stop devices from opening a website. Every rule can be watched first, paused
          and undone. SpiderRed will not block what Windows and SpiderRed need to work.
        </p>
      </div>

      <Query result={status}>
        {(current) => (
          <>
            <StatusCard status={current} rules={rules.data ?? []} lists={lists.data ?? []} />
            <AdBlockerCard status={current} />
            <NameServerCard />
            <Query result={rules}>
              {(all) => (
                <>
                  <RulesCard
                    title="Programs"
                    rules={all.filter((rule) => rule.subject.kind === 'program')}
                    status={current}
                    empty="No program is blocked. To block one, press Block… next to it on the Usage page."
                  />
                  <RulesCard
                    title="Devices"
                    rules={all.filter((rule) => rule.subject.kind === 'device')}
                    status={current}
                    empty="No device is blocked. To block one, press Block internet… next to it on the Devices page."
                  />
                  <RulesCard
                    title="Websites"
                    rules={all.filter((rule) => rule.subject.kind === 'websites')}
                    status={current}
                    empty="No website is blocked. Press Block websites… to add one."
                    actions={
                      <BlockWebsitesDialog label="Block websites…" ariaLabel="Block websites" />
                    }
                  />
                </>
              )}
            </Query>
            <BlockListsCard status={current} />
            <LookupsSection />
            <ChangesCard status={current} />
          </>
        )}
      </Query>
    </section>
  )
}

function stateSentence(status: BlockingStatus, rules: Rule[], lists: BlockList[]): string {
  switch (status.state) {
    case 'needsService':
      return "Blocking needs SpiderRed's background helper. It is not running right now."
    case 'paused':
      return pauseText(status)
    case 'notWorking':
      return 'Blocking is not working. Windows did not accept the blocks. SpiderRed tries again every minute, and nothing stays blocked by accident.'
    case 'on':
      return blockingOnSentence(status, rules, lists)
  }
}

const PAUSES: { choice: PauseChoice; label: string }[] = [
  { choice: 'fifteenMinutes', label: 'Pause for 15 minutes' },
  { choice: 'oneHour', label: 'Pause for 1 hour' },
  { choice: 'untilResumed', label: 'Pause until I switch it on' },
]

function StatusCard({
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
    <Card>
      <CardHeader>
        <CardTitle>How it is going</CardTitle>
      </CardHeader>
      <CardContent className="space-y-3">
        <p role="status" className="text-sm font-medium">
          {stateSentence(status, rules, lists)}
        </p>
        {status.state === 'needsService' ? null : (
          <div className="flex flex-wrap gap-2">
            {status.state === 'paused' ? (
              <Button
                disabled={!canChange || pause.isPending}
                onClick={() => {
                  pause.mutate('resume')
                }}
              >
                Switch blocking on
              </Button>
            ) : (
              PAUSES.map((item) => (
                <Button
                  key={item.choice}
                  variant="outline"
                  size="sm"
                  disabled={!canChange || pause.isPending}
                  onClick={() => {
                    pause.mutate(item.choice)
                  }}
                >
                  {item.label}
                </Button>
              ))
            )}
          </div>
        )}
        {!canChange ? <ReadOnlyNote status={status} /> : null}
        {pause.isError ? (
          <p role="alert" className="text-sm text-destructive">
            {pause.error.message}
          </p>
        ) : null}
      </CardContent>
    </Card>
  )
}

function RulesCard({
  title,
  rules,
  status,
  empty,
  actions = null,
}: {
  title: string
  rules: Rule[]
  status: BlockingStatus
  empty: string
  actions?: ReactNode
}) {
  return (
    <Card>
      <CardHeader className="flex flex-row items-center justify-between gap-2">
        <CardTitle>{title}</CardTitle>
        {actions}
      </CardHeader>
      <CardContent>
        {rules.length === 0 ? (
          <EmptyState title="Nothing here yet">{empty}</EmptyState>
        ) : (
          <ul aria-label={`${title} that have a rule`} className="divide-y">
            {rules.map((rule) => (
              <li key={rule.id}>
                <RuleRow rule={rule} status={status} />
              </li>
            ))}
          </ul>
        )}
      </CardContent>
    </Card>
  )
}

function RuleRow({ rule, status }: { rule: Rule; status: BlockingStatus }) {
  const update = useUpdateRule()
  const remove = useDeleteRule()
  const devices = useDevices()
  const canChange = status.canChange && status.state !== 'needsService'
  const sensor = useLookupSensor()
  const deviceId = rule.subject.kind === 'program' ? null : rule.subject.deviceId
  const device = devices.data?.find((other) => other.id === deviceId)
  const deviceName = device?.name ?? null
  const name = ruleTitle(rule, deviceName)
  const notAsking =
    rule.subject.kind === 'device' &&
    device !== undefined &&
    device.online &&
    doesNotAskThisPc(sensor.data, device)
  const hits = hitsText(rule)
  const busy = update.isPending || remove.isPending
  const error = update.error ?? remove.error

  return (
    <div className="space-y-2 py-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0">
          <h3 className="font-medium break-all">{name}</h3>
          {rule.subject.kind === 'websites' ? (
            <p className="text-sm break-all text-muted-foreground">
              {websitesText(rule, deviceName)}
            </p>
          ) : null}
          <p className="text-sm text-muted-foreground">{timingText(rule.timing)}</p>
          {hits === '' ? null : <p className="text-sm text-muted-foreground">{hits}</p>}
          {notAsking ? (
            <p role="note" className="text-sm font-medium">
              This device does not ask this PC for names, so the block does nothing yet.
            </p>
          ) : null}
        </div>
        <Badge variant={rule.enabled && rule.mode === 'enforce' ? 'default' : 'secondary'}>
          {ruleStateText(rule, status)}
        </Badge>
      </div>
      <div className="flex flex-wrap items-center gap-3">
        <div className="flex items-center gap-2">
          <Switch
            checked={rule.enabled}
            disabled={!canChange || busy}
            aria-label={`Rule for ${name} is on`}
            onCheckedChange={(enabled) => {
              update.mutate({ id: rule.id, change: { enabled } })
            }}
          />
          <span className="text-sm">{rule.enabled ? 'On' : 'Off'}</span>
        </div>
        {rule.action === 'allow' ? null : (
          <Button
            variant="outline"
            size="sm"
            disabled={!canChange || busy}
            onClick={() => {
              update.mutate({
                id: rule.id,
                change: { mode: rule.mode === 'enforce' ? 'watchOnly' : 'enforce' },
              })
            }}
          >
            {rule.mode === 'enforce' ? `Only watch ${name}` : `Start blocking ${name}`}
          </Button>
        )}
        <Button
          variant="ghost"
          size="sm"
          disabled={!canChange || busy}
          onClick={() => {
            remove.mutate(rule.id)
          }}
        >
          Remove the rule for {name}
        </Button>
      </div>
      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error.message}
        </p>
      ) : null}
    </div>
  )
}

function ChangesCard({ status }: { status: BlockingStatus }) {
  const changes = useChanges()
  return (
    <Card>
      <CardHeader>
        <CardTitle>What changed lately</CardTitle>
      </CardHeader>
      <CardContent>
        <Query result={changes}>
          {(items) =>
            items.length === 0 ? (
              <EmptyState title="Nothing has changed yet">
                Every change to a rule shows up here, and the newest one can be undone.
              </EmptyState>
            ) : (
              <ul aria-label="Recent changes" className="divide-y">
                {items.map((change) => (
                  <li key={change.id}>
                    <ChangeRow
                      change={change}
                      canChange={status.canChange && status.state !== 'needsService'}
                    />
                  </li>
                ))}
              </ul>
            )
          }
        </Query>
      </CardContent>
    </Card>
  )
}

function ChangeRow({ change, canChange }: { change: Change; canChange: boolean }) {
  const undo = useUndoChange()
  return (
    <div className="flex flex-wrap items-center justify-between gap-2 py-2">
      <div className="min-w-0">
        <p className="text-sm">{change.text}</p>
        <p className="text-xs text-muted-foreground">{timeAgo(change.at)}</p>
        {undo.isError ? (
          <p role="alert" className="text-sm text-destructive">
            {undo.error.message}
          </p>
        ) : null}
      </div>
      {change.canUndo ? (
        <Button
          variant="outline"
          size="sm"
          disabled={!canChange || undo.isPending}
          onClick={() => {
            undo.mutate(change.id)
          }}
        >
          Undo
        </Button>
      ) : null}
    </div>
  )
}

import { useState } from 'react'

import type { BlockingStatus } from '@/api/generated/BlockingStatus'
import type { Rule } from '@/api/generated/Rule'
import { Button } from '@/components/kit/button'
import { OnOffSwitch } from '@/components/kit/controls'
import type { IconName } from '@/components/kit/icon'
import { Chip, Tile } from '@/components/kit/labels'
import { ConfirmDialog } from '@/components/kit/modal'
import { EmptyState } from '@/components/kit/states'
import { Section, SectionHeader } from '@/components/kit/surfaces'
import { useDevices } from '@/features/devices/use-devices'
import { useLookupSensor } from '@/features/lookups/use-lookups'

import { NewRuleModal } from './new-rule-modal'
import { doesNotAskThisPc } from './rule-preview-text'
import { hitsText, ruleSentence, ruleWhenText, timingText } from './rule-text'
import { useDeleteRule, useUpdateRule } from './use-blocking'

const SUBJECT_ICONS = {
  program: 'programs',
  device: 'devices',
  websites: 'globe',
} as const satisfies Record<Rule['subject']['kind'], IconName>

/** Every rule, with a switch, "Only watch" or "Start acting", and a way to remove it. */
export function RulesCard({ rules, status }: { rules: Rule[]; status: BlockingStatus }) {
  const [creating, setCreating] = useState(false)
  const canChange = status.canChange && status.state !== 'needsService'

  return (
    <Section aria-label="Rules" className="gap-3 px-0">
      <div className="px-7">
        <SectionHeader title="Rules" hint="Preview, watch, act, pause, undo.">
          <Button
            variant="primary"
            icon="plus"
            disabled={!canChange}
            onClick={() => {
              setCreating(true)
            }}
          >
            New rule
          </Button>
        </SectionHeader>
      </div>
      {rules.length === 0 ? (
        <div className="px-7">
          <EmptyState title="No rules yet">
            A rule can stop a device, a program on this PC, or some websites. Press New rule to add
            one. It can watch first, so nothing is stopped by surprise.
          </EmptyState>
        </div>
      ) : (
        <ul aria-label="Rules" className="divide-y divide-line">
          {rules.map((rule) => (
            <li key={rule.id}>
              <RuleRow rule={rule} status={status} canChange={canChange} />
            </li>
          ))}
        </ul>
      )}
      <NewRuleModal open={creating} onOpenChange={setCreating} />
    </Section>
  )
}

function RuleRow({
  rule,
  status,
  canChange,
}: {
  rule: Rule
  status: BlockingStatus
  canChange: boolean
}) {
  const update = useUpdateRule()
  const remove = useDeleteRule()
  const devices = useDevices()
  const sensor = useLookupSensor()
  const [confirming, setConfirming] = useState(false)

  const deviceId = rule.subject.kind === 'program' ? null : rule.subject.deviceId
  const device = devices.data?.find((other) => other.id === deviceId)
  const sentence = ruleSentence(rule, device?.name ?? null)
  const notAsking =
    rule.subject.kind === 'device' &&
    device !== undefined &&
    device.online &&
    doesNotAskThisPc(sensor.data, device)
  const hits = hitsText(rule)
  const busy = update.isPending || remove.isPending
  const error = update.error ?? remove.error
  const acting = rule.mode === 'enforce'

  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-3 px-7 py-[18px]">
      <Tile icon={SUBJECT_ICONS[rule.subject.kind]} size={44} />
      <div className="min-w-[260px] flex-1">
        <h3 className="font-semibold break-words">{sentence}</h3>
        <div className="mt-1 flex flex-wrap items-center gap-x-2.5 gap-y-1 text-sm text-text2">
          <span>{timingText(rule.timing)}</span>
          {rule.action === 'allow' ? (
            <Chip tone="good" icon="check">
              Always allowed
            </Chip>
          ) : acting ? (
            <Chip tone="brand" icon="shield">
              Acting
            </Chip>
          ) : (
            <Chip tone="line" icon="eye">
              Only watching
            </Chip>
          )}
          <span>{ruleWhenText(rule, status)}</span>
        </div>
        {hits === '' ? null : <p className="mt-1 text-sm text-muted-foreground">{hits}</p>}
        {notAsking ? (
          <p role="note" className="mt-1 text-sm font-medium text-warn">
            This device does not ask this PC for names, so the block does nothing yet.
          </p>
        ) : null}
        {error ? (
          <p role="alert" className="mt-1 text-sm font-medium text-warn">
            {error.message}
          </p>
        ) : null}
      </div>
      <div className="flex items-center gap-3">
        {rule.action === 'allow' ? null : (
          <Button
            size="sm"
            aria-label={`${acting ? 'Only watch' : 'Start acting on'}: ${sentence}`}
            disabled={!canChange || busy}
            onClick={() => {
              update.mutate({ id: rule.id, change: { mode: acting ? 'watchOnly' : 'enforce' } })
            }}
          >
            {acting ? 'Only watch' : 'Start acting'}
          </Button>
        )}
        <Button
          size="sm"
          variant="ghost"
          iconOnly
          icon="trash"
          aria-label={`Remove the rule: ${sentence}`}
          disabled={!canChange || busy}
          onClick={() => {
            setConfirming(true)
          }}
        />
        <OnOffSwitch
          checked={rule.enabled}
          label={`Rule is on: ${sentence}`}
          disabled={!canChange || busy}
          onCheckedChange={(enabled) => {
            update.mutate({ id: rule.id, change: { enabled } })
          }}
        />
      </div>
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        title="Remove this rule?"
        confirmLabel="Remove the rule"
        onConfirm={() => {
          remove.mutate(rule.id)
        }}
      >
        {sentence}. You can undo this under Recent changes.
      </ConfirmDialog>
    </div>
  )
}

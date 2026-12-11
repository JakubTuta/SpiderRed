import { useId, useState } from 'react'

import { ApiError, PROBLEM } from '@/api/client'
import type { Device } from '@/api/generated/Device'
import type { RuleAction } from '@/api/generated/RuleAction'
import type { RuleMode } from '@/api/generated/RuleMode'
import type { RuleSubject } from '@/api/generated/RuleSubject'
import { Button } from '@/components/kit/button'
import { OptionCard, Segmented, SelectField, TextField } from '@/components/kit/controls'
import { GlossaryTip } from '@/components/kit/help-tip'
import { Chip } from '@/components/kit/labels'
import { AdminLock, Notice, Unavailable } from '@/components/kit/messages'
import { Modal } from '@/components/kit/modal'
import { useToast } from '@/components/kit/toast'
import { groupByProgram } from '@/features/connections/group-connections'
import { useConnections } from '@/features/connections/use-connections'
import { useDevices } from '@/features/devices/use-devices'
import { useLookupSensor } from '@/features/lookups/use-lookups'

import { isBlockable } from './blockable'
import {
  devicePreviewSentence,
  doesNotAskThisPc,
  parseNames,
  programPreviewSentence,
  websitesPreviewSentence,
} from './rule-preview-text'
import { ruleSentence, timingText } from './rule-text'
import { TimingFields } from './timing-fields'
import { DEFAULT_DRAFT, draftToTiming, type TimingDraft } from './timing-draft'
import {
  useBlocking,
  useCreateRule,
  useDevicePreview,
  useProgramPreview,
  useUndoChange,
  useWebsitesPreview,
} from './use-blocking'

/** What a rule is about when it is made from a Block button next to a thing. */
export type RulePreset =
  | { kind: 'device'; deviceId: number }
  | { kind: 'program'; program: string; title: string }
  | { kind: 'websites'; names: string[]; deviceId: number | null }

type Kind = RulePreset['kind']

const STEPS = 3
const HEADINGS = ['What should be stopped?', 'When?', 'Check, then choose how it starts'] as const

/**
 * The window that makes a rule in three steps: what, when, and a look at the last week before it
 * starts. It is mounted only while it is open, so it starts fresh each time.
 */
export function NewRuleModal({
  open,
  onOpenChange,
  preset = null,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  preset?: RulePreset | null
}) {
  if (!open) return null
  return (
    <RuleWizard
      preset={preset}
      onClose={() => {
        onOpenChange(false)
      }}
    />
  )
}

function RuleWizard({ preset, onClose }: { preset: RulePreset | null; onClose: () => void }) {
  const fieldId = useId()
  const status = useBlocking()
  const devices = useDevices()
  const connections = useConnections()
  const sensor = useLookupSensor()
  const create = useCreateRule()
  const undo = useUndoChange()
  const toast = useToast()

  const [step, setStep] = useState(preset === null ? 1 : 2)
  const [kind, setKind] = useState<Kind>(preset?.kind ?? 'device')
  const [deviceId, setDeviceId] = useState<number | null>(
    preset?.kind === 'device' ? preset.deviceId : null,
  )
  const [program, setProgram] = useState(preset?.kind === 'program' ? preset.program : '')
  const [sites, setSites] = useState(preset?.kind === 'websites' ? preset.names.join(', ') : '')
  const [siteDeviceId, setSiteDeviceId] = useState<number | null>(
    preset?.kind === 'websites' ? preset.deviceId : null,
  )
  const [action, setAction] = useState<RuleAction>('block')
  const [draft, setDraft] = useState<TimingDraft>(DEFAULT_DRAFT)
  const [mode, setMode] = useState<RuleMode>('watchOnly')

  const canChange = status.data?.canChange === true && status.data.state !== 'needsService'
  const everyDevice: Device[] = devices.data ?? []
  const pickable = everyDevice.filter((device) => !device.isRouter && !device.isThisPc)
  const deviceName = (id: number | null) =>
    id === null ? null : (everyDevice.find((device) => device.id === id)?.name ?? null)

  const programChoices = [
    ...new Set([
      ...groupByProgram(connections.data?.items ?? [], connections.data?.about)
        .map((activity) => activity.program)
        .filter(isBlockable),
      ...(preset?.kind === 'program' ? [preset.program] : []),
    ]),
  ].sort((a, b) => a.localeCompare(b))

  const names = parseNames(sites)
  const subject = ((): RuleSubject | null => {
    if (kind === 'device') return deviceId === null ? null : { kind: 'device', deviceId }
    if (kind === 'program') {
      return program.trim() === '' ? null : { kind: 'program', program: program.trim() }
    }
    return names.length === 0 ? null : { kind: 'websites', names, deviceId: siteDeviceId }
  })()
  const effectiveAction: RuleAction = kind === 'websites' ? action : 'block'

  const timing = draftToTiming(draft, new Date())
  const presetProgram = preset?.kind === 'program' ? preset : null
  const summarySubject: RuleSubject | null =
    subject?.kind === 'program' &&
    presetProgram !== null &&
    subject.program === presetProgram.program
      ? { kind: 'program', program: presetProgram.title }
      : subject
  const summary =
    summarySubject === null
      ? ''
      : ruleSentence(
          { subject: summarySubject, action: effectiveAction },
          deviceName(
            summarySubject.kind === 'device' || summarySubject.kind === 'websites'
              ? summarySubject.deviceId
              : null,
          ),
        )

  const onStepThree = step === STEPS
  const devicePreview = useDevicePreview(
    deviceId ?? 0,
    onStepThree && kind === 'device' && deviceId !== null,
  )
  const programPreview = useProgramPreview(
    program.trim(),
    onStepThree && kind === 'program' && program.trim() !== '',
  )
  const websitesPreview = useWebsitesPreview(
    names,
    siteDeviceId,
    onStepThree && kind === 'websites' && effectiveAction === 'block' && names.length > 0,
  )
  const preview =
    kind === 'device' ? devicePreview : kind === 'program' ? programPreview : websitesPreview
  const refused = preview.error instanceof ApiError && preview.error.type === PROBLEM.protected
  const chosenDevice = pickable.find((device) => device.id === deviceId)
  const nameServerOff = sensor.isSuccess && sensor.data.state === 'off'
  const notAsking =
    kind === 'device' && chosenDevice !== undefined && doesNotAskThisPc(sensor.data, chosenDevice)

  const previewSentence = (): string => {
    if (effectiveAction === 'allow') {
      return 'These names will be let through, even when a rule or a block list would stop them.'
    }
    if (preview.isError) {
      return preview.error instanceof ApiError && !refused
        ? preview.error.message
        : 'We could not look at last week.'
    }
    if (!preview.isSuccess) return 'Looking at the last week…'
    if (kind === 'device') {
      return devicePreviewSentence(preview.data, chosenDevice?.name ?? 'This device')
    }
    return kind === 'program'
      ? programPreviewSentence(preview.data)
      : websitesPreviewSentence(preview.data)
  }

  const next = () => {
    if (step < STEPS) {
      setStep(step + 1)
      return
    }
    if (subject === null || !timing.ok) return
    const watching = effectiveAction === 'block' && mode === 'watchOnly'
    const request = {
      subject,
      action: effectiveAction,
      mode: watching ? ('watchOnly' as const) : ('enforce' as const),
      timing: timing.timing,
    }
    create.mutate(request, {
      onSuccess: ({ changeId }) => {
        const what = summary.replace(/^(Stop|Always allow) /, '')
        toast(
          effectiveAction === 'allow'
            ? `Always allowing ${what}.`
            : watching
              ? `SpiderRed now watches ${what}. Nothing is blocked yet.`
              : `${summary}. The rule is on.`,
          changeId === null
            ? undefined
            : {
                onUndo: () => {
                  undo.mutate(changeId)
                },
              },
        )
        onClose()
      },
    })
  }

  const back = () => {
    if (step === 1) onClose()
    else setStep(step - 1)
  }

  // Step 1 needs a choice. Step 2 needs a timing that makes sense, said in words when it does not.
  const mistake = step >= 2 && !timing.ok ? timing.message : null
  const nextOff =
    (step === 1 && subject === null) ||
    (step === 2 && !timing.ok) ||
    (step === STEPS && (!canChange || refused || create.isPending))

  const nextLabel =
    step < STEPS ? 'Next' : effectiveAction === 'allow' ? 'Allow them' : 'Create rule'

  return (
    <Modal
      open
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
      title={HEADINGS[step - 1] ?? ''}
      description={step > 1 && summary !== '' ? summary : undefined}
      step={step}
      steps={STEPS}
      footer={
        <>
          <Button variant="ghost" onClick={back} className="mr-auto">
            {step === 1 ? 'Cancel' : 'Back'}
          </Button>
          <Button onClick={next} disabled={nextOff}>
            {nextLabel}
          </Button>
        </>
      }
    >
      {status.isSuccess && !canChange ? (
        status.data.state === 'needsService' ? (
          <Unavailable title="Blocking needs SpiderRed's background helper">
            It is not running right now. You can look at everything, but not change it.
          </Unavailable>
        ) : (
          <AdminLock />
        )
      ) : null}

      {step === 1 ? (
        <>
          <div className="flex flex-col gap-2.5">
            <OptionCard
              selected={kind === 'device'}
              onSelect={() => {
                setKind('device')
              }}
              icon="devices"
              title="A device"
            >
              Stop one device at home from reaching the internet.
            </OptionCard>
            <OptionCard
              selected={kind === 'program'}
              onSelect={() => {
                setKind('program')
              }}
              icon="programs"
              title="A program on this PC"
            >
              Stop a program from using the network.
            </OptionCard>
            <OptionCard
              selected={kind === 'websites'}
              onSelect={() => {
                setKind('websites')
              }}
              icon="globe"
              title="Websites"
            >
              Stop devices from opening some websites, or always let them through.
            </OptionCard>
          </div>

          {kind === 'device' ? (
            <label className="flex flex-col gap-1.5">
              <span className="text-sm font-semibold">Which device?</span>
              <SelectField
                value={deviceId === null ? '' : String(deviceId)}
                onChange={(event) => {
                  setDeviceId(event.target.value === '' ? null : Number(event.target.value))
                }}
              >
                <option value="">Pick a device</option>
                {pickable.map((device) => (
                  <option key={device.id} value={device.id}>
                    {device.name}
                  </option>
                ))}
              </SelectField>
            </label>
          ) : null}

          {kind === 'program' ? (
            programChoices.length > 0 ? (
              <label className="flex flex-col gap-1.5">
                <span className="text-sm font-semibold">Which program?</span>
                <SelectField
                  value={program}
                  onChange={(event) => {
                    setProgram(event.target.value)
                  }}
                >
                  <option value="">Pick a program</option>
                  {programChoices.map((name) => (
                    <option key={name} value={name}>
                      {name}
                    </option>
                  ))}
                </SelectField>
              </label>
            ) : (
              <label htmlFor={`${fieldId}-program`} className="flex flex-col gap-1.5">
                <span className="text-sm font-semibold">Which program?</span>
                <TextField
                  id={`${fieldId}-program`}
                  value={program}
                  placeholder="The name on the Programs page"
                  onChange={(event) => {
                    setProgram(event.target.value)
                  }}
                />
              </label>
            )
          ) : null}

          {kind === 'websites' ? (
            <>
              <Segmented
                label="What should happen"
                value={action}
                onChange={setAction}
                options={[
                  { value: 'block', label: 'Block these websites' },
                  { value: 'allow', label: 'Always allow them' },
                ]}
              />
              <label htmlFor={`${fieldId}-sites`} className="flex flex-col gap-1.5">
                <span className="text-sm font-semibold">Website names</span>
                <TextField
                  id={`${fieldId}-sites`}
                  value={sites}
                  placeholder="example.com, games.example.org"
                  onChange={(event) => {
                    setSites(event.target.value)
                  }}
                />
                <span className="text-sm text-muted-foreground">
                  Separate names with commas. A name also covers every name below it, so example.com
                  covers www.example.com.
                </span>
              </label>
              <label className="flex flex-col gap-1.5">
                <span className="text-sm font-semibold">For whom?</span>
                <SelectField
                  value={siteDeviceId === null ? '' : String(siteDeviceId)}
                  onChange={(event) => {
                    setSiteDeviceId(event.target.value === '' ? null : Number(event.target.value))
                  }}
                >
                  <option value="">Every device at home</option>
                  {pickable.map((device) => (
                    <option key={device.id} value={device.id}>
                      Only {device.name}
                    </option>
                  ))}
                </SelectField>
              </label>
            </>
          ) : null}
        </>
      ) : null}

      {step === 2 ? (
        <>
          <TimingFields value={draft} onChange={setDraft} disabled={!canChange} />
          {mistake ? (
            <p role="alert" className="text-sm font-medium text-warn">
              {mistake}
            </p>
          ) : null}
        </>
      ) : null}

      {step === STEPS ? (
        <>
          <div className="flex flex-col gap-1.5 rounded-2xl bg-surface2 px-[18px] py-[18px]">
            <span className="text-sm text-muted-foreground">
              {effectiveAction === 'allow'
                ? 'What this rule does'
                : 'If this rule had been on for the last 7 days'}
            </span>
            <p role="status" className="text-base font-semibold">
              {previewSentence()}
            </p>
            <span className="text-sm text-text2">
              {summary}
              {timing.ok ? `. ${timingText(timing.timing)}.` : '.'}
            </span>
          </div>

          {refused && preview.error instanceof ApiError ? (
            <Notice tone="warn" title="SpiderRed will not block this">
              {preview.error.message}
            </Notice>
          ) : null}

          {effectiveAction === 'block' && !refused ? (
            <div className="flex flex-col gap-2.5">
              <OptionCard
                selected={mode === 'watchOnly'}
                onSelect={() => {
                  setMode('watchOnly')
                }}
                icon="eye"
                title={
                  <>
                    Watch first <Chip tone="good">Recommended</Chip>
                  </>
                }
              >
                Nothing is stopped. SpiderRed counts what it would have stopped, so you can check
                first.
              </OptionCard>
              <OptionCard
                selected={mode === 'enforce'}
                onSelect={() => {
                  setMode('enforce')
                }}
                icon="shield"
                title="Stop it now"
              >
                The rule acts straight away. You can pause or undo it any time.
              </OptionCard>
            </div>
          ) : null}

          {notAsking ? (
            <Notice tone="warn">
              {chosenDevice.name} does not ask this PC for names right now, so this block does
              nothing yet. Set the device to use this PC for names first.{' '}
              <GlossaryTip term="device-name-server" />
            </Notice>
          ) : null}
          {nameServerOff && kind !== 'program' ? (
            <Notice tone="warn">
              The home name server is off. A rule about websites or a device only works for devices
              that ask this PC for names, so it does nothing until you switch the name server on.
            </Notice>
          ) : null}
          {kind === 'device' ? (
            <p className="text-sm text-muted-foreground">
              This PC has to stay on for the block to work, also at night. An app that is already
              open can keep working for a few minutes.
            </p>
          ) : null}
        </>
      ) : null}

      {create.isError ? (
        <p role="alert" className="text-sm font-medium text-warn">
          {create.error.message}
        </p>
      ) : null}
    </Modal>
  )
}

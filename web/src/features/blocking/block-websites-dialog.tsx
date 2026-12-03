import { useId, useState, type SyntheticEvent } from 'react'

import { ApiError, PROBLEM } from '@/api/client'
import type { RuleAction } from '@/api/generated/RuleAction'
import type { RulePreview } from '@/api/generated/RulePreview'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { Switch } from '@/components/ui/switch'
import { useLookupSensor } from '@/features/lookups/use-lookups'
import { plural } from '@/lib/format'

import { ReadOnlyNote } from './read-only-note'
import { DEFAULT_DRAFT, draftToTiming, type TimingDraft } from './timing-draft'
import { TimingFields } from './timing-fields'
import { useBlocking, useCreateRule, useUndoChange, useWebsitesPreview } from './use-blocking'

/** The device a rule is for. */
export interface DeviceChoice {
  id: number
  name: string
}

/** The names in a text that a person typed: separated by commas, spaces or new lines. */
export function parseNames(text: string): string[] {
  return text.split(/[\s,;]+/).filter((name) => name !== '')
}

/** What the devices asked for last week, in a sentence. */
export function websitesPreviewSentence(preview: RulePreview): string {
  if (preview.lookupsLastWeek === null) {
    return 'SpiderRed cannot say how often these names were asked for last week. The home name server was not listening.'
  }
  if (preview.lookupsLastWeek === 0) {
    return 'No device asked for these names in the last week.'
  }
  return `In the last week devices asked for these names ${plural(preview.lookupsLastWeek, 'time')}, on ${plural(preview.daysSeen, 'day')}.`
}

/**
 * A button that opens a form for blocking website names, or for always allowing them. `names`
 * fills in the names. With `device` the rule can be for that one device and not for the home.
 */
export function BlockWebsitesDialog({
  names = [],
  device = null,
  label = 'Block…',
  ariaLabel,
}: {
  names?: string[]
  device?: DeviceChoice | null
  label?: string
  ariaLabel: string
}) {
  const [open, setOpen] = useState(false)
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button variant="outline" size="sm" aria-label={ariaLabel}>
          {label}
        </Button>
      </DialogTrigger>
      <DialogContent>
        {/* Mounted again each time the dialog opens, so the form starts fresh. */}
        <WebsitesForm
          names={names}
          device={device}
          onClose={() => {
            setOpen(false)
          }}
        />
      </DialogContent>
    </Dialog>
  )
}

function WebsitesForm({
  names,
  device,
  onClose,
}: {
  names: string[]
  device: DeviceChoice | null
  onClose: () => void
}) {
  const id = useId()
  const status = useBlocking()
  const sensor = useLookupSensor()
  const create = useCreateRule()
  const undo = useUndoChange()
  const [text, setText] = useState(names.join(', '))
  // The last week is looked at when the names are set, not after every key.
  const [checked, setChecked] = useState(names)
  const [action, setAction] = useState<RuleAction>('block')
  const [forDevice, setForDevice] = useState(device !== null)
  const [watchFirst, setWatchFirst] = useState(false)
  const [draft, setDraft] = useState<TimingDraft>(DEFAULT_DRAFT)
  const [mistake, setMistake] = useState<string | null>(null)
  const [done, setDone] = useState<'blocked' | 'watching' | 'allowed' | null>(null)

  const deviceId = forDevice && device !== null ? device.id : null
  const preview = useWebsitesPreview(checked, deviceId, action === 'block' && checked.length > 0)
  const refused = preview.error instanceof ApiError && preview.error.type === PROBLEM.protected
  const canChange = status.data?.canChange === true && status.data.state !== 'needsService'
  const nameServerOff = sensor.isSuccess && sensor.data.state === 'off'
  const who = deviceId === null || device === null ? 'everyone at home' : device.name

  const handleSubmit = (event: SyntheticEvent) => {
    event.preventDefault()
    const typed = parseNames(text)
    if (typed.length === 0) {
      setMistake('Type at least one website name, like example.com.')
      return
    }
    const timing = draftToTiming(draft, new Date())
    if (!timing.ok) {
      setMistake(timing.message)
      return
    }
    setMistake(null)
    const watching = action === 'block' && watchFirst
    create.mutate(
      {
        subject: { kind: 'websites', names: typed, deviceId },
        action,
        mode: watching ? 'watchOnly' : 'enforce',
        timing: timing.timing,
      },
      {
        onSuccess: () => {
          setDone(action === 'allow' ? 'allowed' : watching ? 'watching' : 'blocked')
        },
      },
    )
  }

  if (done !== null) {
    const undone = undo.isSuccess
    return (
      <>
        <DialogHeader>
          <DialogTitle>{undone ? 'Undone' : 'Done'}</DialogTitle>
          <DialogDescription>
            {undone
              ? 'The rule is gone again.'
              : done === 'blocked'
                ? `These websites are blocked for ${who}. You can change or remove the rule on the Blocking page.`
                : done === 'allowed'
                  ? `These websites are always allowed for ${who}, even when a rule or a list would block them.`
                  : `SpiderRed now watches these websites for ${who}. Nothing is blocked yet. Switch the rule to blocking on the Blocking page when you are sure.`}
          </DialogDescription>
        </DialogHeader>
        {undo.isError ? (
          <p role="alert" className="text-sm text-destructive">
            {undo.error.message}
          </p>
        ) : null}
        <DialogFooter>
          {undone ? null : (
            <Button
              type="button"
              variant="ghost"
              disabled={undo.isPending || status.data?.lastChangeId == null}
              onClick={() => {
                if (status.data?.lastChangeId != null) undo.mutate(status.data.lastChangeId)
              }}
            >
              Undo
            </Button>
          )}
          <Button type="button" onClick={onClose}>
            Close
          </Button>
        </DialogFooter>
      </>
    )
  }

  return (
    <form onSubmit={handleSubmit} className="space-y-4">
      <DialogHeader>
        <DialogTitle>
          {action === 'block' ? 'Block websites?' : 'Always allow websites?'}
        </DialogTitle>
        <DialogDescription>
          {action === 'block'
            ? 'When a device asks this PC for one of these names, SpiderRed answers that there is nothing there. The device cannot open the website. You can undo this at any time.'
            : 'These names are let through, even when another rule or a block list would stop them.'}
        </DialogDescription>
      </DialogHeader>

      <div className="space-y-1">
        <Label htmlFor={`${id}-names`}>Website names</Label>
        <Input
          id={`${id}-names`}
          value={text}
          disabled={!canChange}
          placeholder="example.com, ads.example.net"
          onChange={(event) => {
            setText(event.target.value)
          }}
          onBlur={() => {
            setChecked(parseNames(text))
          }}
        />
        <p className="text-sm text-muted-foreground">
          Separate names with commas. A name also covers every name below it, so example.com covers
          www.example.com.
        </p>
      </div>

      <fieldset className="space-y-2" disabled={!canChange}>
        <legend className="text-sm font-medium">What should happen?</legend>
        <RadioGroup
          value={action}
          onValueChange={(value) => {
            setAction(value === 'allow' ? 'allow' : 'block')
          }}
          aria-label="What should happen"
        >
          <div className="flex items-center gap-3">
            <RadioGroupItem value="block" id={`${id}-block`} />
            <Label htmlFor={`${id}-block`} className="font-normal">
              Block these websites
            </Label>
          </div>
          <div className="flex items-center gap-3">
            <RadioGroupItem value="allow" id={`${id}-allow`} />
            <Label htmlFor={`${id}-allow`} className="font-normal">
              Always allow these websites
            </Label>
          </div>
        </RadioGroup>
      </fieldset>

      {device !== null ? (
        <fieldset className="space-y-2" disabled={!canChange}>
          <legend className="text-sm font-medium">For whom?</legend>
          <RadioGroup
            value={forDevice ? 'device' : 'home'}
            onValueChange={(value) => {
              setForDevice(value === 'device')
            }}
            aria-label="For whom"
          >
            <div className="flex items-center gap-3">
              <RadioGroupItem value="device" id={`${id}-device`} />
              <Label htmlFor={`${id}-device`} className="font-normal">
                Only {device.name}
              </Label>
            </div>
            <div className="flex items-center gap-3">
              <RadioGroupItem value="home" id={`${id}-home`} />
              <Label htmlFor={`${id}-home`} className="font-normal">
                Every device at home
              </Label>
            </div>
          </RadioGroup>
        </fieldset>
      ) : null}

      {refused && preview.error instanceof ApiError ? (
        <Alert variant="destructive">
          <AlertTitle>SpiderRed will not block this</AlertTitle>
          <AlertDescription>{preview.error.message}</AlertDescription>
        </Alert>
      ) : null}

      {action === 'block' && !refused ? (
        <>
          <p role="status" className="text-sm text-muted-foreground">
            {checked.length === 0
              ? 'Type a name to see how often devices asked for it last week.'
              : preview.isSuccess
                ? websitesPreviewSentence(preview.data)
                : preview.isError
                  ? preview.error.message
                  : 'Looking at the last week…'}
          </p>

          <div className="flex items-start gap-3">
            <Switch
              id={`${id}-watch`}
              checked={watchFirst}
              onCheckedChange={setWatchFirst}
              disabled={!canChange}
            />
            <div className="space-y-1">
              <Label htmlFor={`${id}-watch`}>Watch first</Label>
              <p className="text-sm text-muted-foreground">
                Add the rule without blocking anything. SpiderRed counts what it would have blocked.
                Switch it to blocking later, when you are sure.
              </p>
            </div>
          </div>
        </>
      ) : null}

      <TimingFields value={draft} onChange={setDraft} disabled={!canChange} />

      {nameServerOff ? (
        <p role="note" className="text-sm text-muted-foreground">
          The home name server is off. A rule about websites only works for devices that ask this PC
          for names, so it does nothing until you switch the name server on, on the Name lookups
          page.
        </p>
      ) : (
        <p role="note" className="text-sm text-muted-foreground">
          This only stops devices that ask this PC for names. A device that uses another name
          server, or an app that connects to a fixed address, is not stopped.
        </p>
      )}

      {status.isSuccess && !canChange ? <ReadOnlyNote status={status.data} /> : null}
      {mistake ? (
        <p role="alert" className="text-sm text-destructive">
          {mistake}
        </p>
      ) : null}
      {create.isError ? (
        <p role="alert" className="text-sm text-destructive">
          {create.error.message}
        </p>
      ) : null}

      <DialogFooter>
        <Button type="button" variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" disabled={!canChange || refused || create.isPending}>
          {action === 'allow' ? 'Allow them' : watchFirst ? 'Add the rule' : 'Block them'}
        </Button>
      </DialogFooter>
    </form>
  )
}

import { useId, useState, type SyntheticEvent } from 'react'

import type { Device } from '@/api/generated/Device'
import type { DnsSensorStatus } from '@/api/generated/DnsSensorStatus'
import type { RulePreview } from '@/api/generated/RulePreview'
import { GlossaryTip } from '@/components/layout/glossary-tip'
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
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { useLookupSensor } from '@/features/lookups/use-lookups'
import { plural } from '@/lib/format'

import { ReadOnlyNote } from './read-only-note'
import { DEFAULT_DRAFT, draftToTiming, type TimingDraft } from './timing-draft'
import { TimingFields } from './timing-fields'
import { useBlocking, useCreateRule, useDevicePreview, useUndoChange } from './use-blocking'

/** What a device asked for last week, in a sentence. */
export function devicePreviewSentence(preview: RulePreview, name: string): string {
  if (preview.lookupsLastWeek === null) {
    return `SpiderRed cannot say how often ${name} was online last week. The home name server was not listening.`
  }
  if (preview.lookupsLastWeek === 0) {
    return `${name} did not ask this PC for any website in the last week.`
  }
  return `In the last week ${name} asked this PC for websites ${plural(preview.lookupsLastWeek, 'time')}, on ${plural(preview.daysSeen, 'day')}.`
}

/** Whether a device is online and does not ask this PC for names, so a block would do nothing. */
export function doesNotAskThisPc(sensor: DnsSensorStatus | undefined, device: Device): boolean {
  if (sensor === undefined || sensor.state === 'off') return false
  return sensor.coverage.notUsing.some((other) => other.id === device.id)
}

/**
 * A button that opens a form for blocking the whole internet of one device. It works through the
 * home name server, so the form says honestly what it can and cannot stop (ADR-034).
 */
export function BlockDeviceDialog({ device }: { device: Device }) {
  const [open, setOpen] = useState(false)
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button variant="outline" size="sm" aria-label={`Block internet for ${device.name}`}>
          Block internet…
        </Button>
      </DialogTrigger>
      <DialogContent>
        {/* Mounted again each time the dialog opens, so the form starts fresh. */}
        <DeviceForm
          device={device}
          onClose={() => {
            setOpen(false)
          }}
        />
      </DialogContent>
    </Dialog>
  )
}

function DeviceForm({ device, onClose }: { device: Device; onClose: () => void }) {
  const id = useId()
  const status = useBlocking()
  const sensor = useLookupSensor()
  const preview = useDevicePreview(device.id, true)
  const create = useCreateRule()
  const undo = useUndoChange()
  const [watchFirst, setWatchFirst] = useState(false)
  const [draft, setDraft] = useState<TimingDraft>(DEFAULT_DRAFT)
  const [mistake, setMistake] = useState<string | null>(null)
  const [done, setDone] = useState<'blocked' | 'watching' | null>(null)

  const canChange = status.data?.canChange === true && status.data.state !== 'needsService'
  const nameServerOff = sensor.isSuccess && sensor.data.state === 'off'
  const notAsking = doesNotAskThisPc(sensor.data, device)

  const handleSubmit = (event: SyntheticEvent) => {
    event.preventDefault()
    const timing = draftToTiming(draft, new Date())
    if (!timing.ok) {
      setMistake(timing.message)
      return
    }
    setMistake(null)
    create.mutate(
      {
        subject: { kind: 'device', deviceId: device.id },
        action: 'block',
        mode: watchFirst ? 'watchOnly' : 'enforce',
        timing: timing.timing,
      },
      {
        onSuccess: () => {
          setDone(watchFirst ? 'watching' : 'blocked')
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
                ? `${device.name} cannot open websites through this PC now. You can change or remove the rule on the Blocking page.`
                : `SpiderRed now watches ${device.name}. Nothing is blocked yet. Switch the rule to blocking on the Blocking page when you are sure.`}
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
        <DialogTitle>Block the internet for {device.name}?</DialogTitle>
        <DialogDescription>
          When {device.name} asks this PC for a website name, SpiderRed answers that there is
          nothing there. Most apps and websites on it stop working. You can undo this at any time.
        </DialogDescription>
      </DialogHeader>

      <p role="status" className="text-sm text-muted-foreground">
        {preview.isSuccess
          ? devicePreviewSentence(preview.data, device.name)
          : preview.isError
            ? preview.error.message
            : 'Looking at the last week…'}
      </p>

      {notAsking ? (
        <p role="note" className="text-sm font-medium">
          {device.name} does not ask this PC for names right now, so this block does nothing yet.
          Set the device to use this PC for names first. The steps are in the Name lookups setup.{' '}
          <GlossaryTip term="device-name-server" />
        </p>
      ) : null}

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

      <TimingFields value={draft} onChange={setDraft} disabled={!canChange} />

      {nameServerOff ? (
        <p role="note" className="text-sm text-muted-foreground">
          The home name server is off. A block only works for devices that ask this PC for names, so
          it does nothing until you switch the name server on, on the Name lookups page.
        </p>
      ) : (
        <p role="note" className="text-sm text-muted-foreground">
          This only stops what {device.name} asks this PC for. An app that is already open, or an
          answer the device remembers, can keep working for a few minutes. A device that uses
          another name server, or an app that connects to a fixed address, is not stopped. A device
          with a private address that changes shows up as a new device.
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
        <Button type="submit" disabled={!canChange || create.isPending}>
          {watchFirst ? 'Add the rule' : `Block ${device.name}`}
        </Button>
      </DialogFooter>
    </form>
  )
}

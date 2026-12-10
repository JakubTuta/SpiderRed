import { useId } from 'react'

import type { Device } from '@/api/generated/Device'
import type { DnsSensorStatus } from '@/api/generated/DnsSensorStatus'
import type { RulePreview } from '@/api/generated/RulePreview'
import { GlossaryTip } from '@/components/layout/glossary-tip'
import { DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { useLookupSensor } from '@/features/lookups/use-lookups'
import { plural } from '@/lib/format'

import { RuleDone } from './rule-done'
import { RuleDialog, RuleFormFooter, RuleFormMessages, WatchFirstSwitch } from './rule-form'
import { TimingFields } from './timing-fields'
import { useDevicePreview } from './use-blocking'
import { useRuleForm } from './use-rule-form'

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
  return (
    <RuleDialog label="Block internet…" ariaLabel={`Block internet for ${device.name}`}>
      {(close) => <DeviceForm device={device} onClose={close} />}
    </RuleDialog>
  )
}

function DeviceForm({ device, onClose }: { device: Device; onClose: () => void }) {
  const id = useId()
  const form = useRuleForm()
  const sensor = useLookupSensor()
  const preview = useDevicePreview(device.id, true)
  const nameServerOff = sensor.isSuccess && sensor.data.state === 'off'
  const notAsking = doesNotAskThisPc(sensor.data, device)

  if (form.done !== null) {
    return (
      <RuleDone
        message={
          form.done.kind === 'blocked'
            ? `${device.name} cannot open websites through this PC now. You can change or remove the rule on the Protection page.`
            : `SpiderRed now watches ${device.name}. Nothing is blocked yet. Switch the rule to blocking on the Protection page when you are sure.`
        }
        undoneMessage="The rule is gone again."
        changeId={form.done.changeId}
        onClose={onClose}
      />
    )
  }

  return (
    <form
      onSubmit={(event) => {
        form.submit(event, { subject: { kind: 'device', deviceId: device.id }, action: 'block' })
      }}
      className="space-y-4"
    >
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
          Set the device to use this PC for names first. The steps are on the Protection page, under
          Home name server. <GlossaryTip term="device-name-server" />
        </p>
      ) : null}

      <WatchFirstSwitch
        id={`${id}-watch`}
        checked={form.watchFirst}
        onChange={form.setWatchFirst}
        disabled={!form.canChange}
      >
        Add the rule without blocking anything. SpiderRed counts what it would have blocked. Switch
        it to blocking later, when you are sure.
      </WatchFirstSwitch>

      <TimingFields value={form.draft} onChange={form.setDraft} disabled={!form.canChange} />

      {nameServerOff ? (
        <p role="note" className="text-sm text-muted-foreground">
          The home name server is off. A block only works for devices that ask this PC for names, so
          it does nothing until you switch the name server on in Protection.
        </p>
      ) : (
        <p role="note" className="text-sm text-muted-foreground">
          This only stops what {device.name} asks this PC for. An app that is already open, or an
          answer the device remembers, can keep working for a few minutes. A device that uses
          another name server, or an app that connects to a fixed address, is not stopped. A device
          with a private address that changes shows up as a new device.
        </p>
      )}

      <p role="note" className="text-sm text-muted-foreground">
        This PC has to stay on for the block to work, also at night. While it is off, {device.name}{' '}
        asks its router for names and is not blocked.
      </p>

      <RuleFormMessages
        status={form.status.data}
        canChange={form.canChange}
        mistake={form.mistake}
        saveError={form.create.isError ? form.create.error.message : null}
      />
      <RuleFormFooter
        disabled={!form.canChange || form.create.isPending}
        submitLabel={form.watchFirst ? 'Add the rule' : `Block ${device.name}`}
        onClose={onClose}
      />
    </form>
  )
}

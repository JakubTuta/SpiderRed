import { useState, type ReactNode } from 'react'

import type { DnsSensorStatus } from '@/api/generated/DnsSensorStatus'
import { Button, LinkButton } from '@/components/kit/button'
import { GlossaryTip } from '@/components/kit/help-tip'
import { Notice } from '@/components/kit/messages'
import { Modal } from '@/components/kit/modal'
import { ErrorState, LoadingRows } from '@/components/kit/states'
import { useSettings, useUpdateSettings } from '@/features/settings/use-settings'
import { timeAgo } from '@/lib/format'

import { ByHandGuide } from './by-hand-guide'
import { statusSentence, tipsFor } from './sensor-text'
import { useLookupSensor } from './use-lookups'

/** The steps that make this PC the name server of the home. `onOpenChange(false)` closes it. */
export function SetupWizard({
  open,
  onOpenChange,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  // Mounted only while open, so the steps start at step 1 each time.
  if (!open) return null
  return (
    <WizardSteps
      onDone={() => {
        onOpenChange(false)
      }}
    />
  )
}

interface Step {
  id: 'before' | 'turn-on' | 'router' | 'check'
  title: string
  /** Whether the person may go on. Every step may be left, except one that is not done yet. */
  canContinue: (status: DnsSensorStatus) => boolean
}

const STEPS: Step[] = [
  { id: 'before', title: 'Before you start', canContinue: () => true },
  {
    id: 'turn-on',
    title: 'Turn it on',
    canContinue: (status) => status.state === 'running' && status.answering === true,
  },
  { id: 'router', title: 'Tell your router', canContinue: () => true },
  { id: 'check', title: 'Check that it works', canContinue: () => true },
]

function WizardSteps({ onDone }: { onDone: () => void }) {
  const [index, setIndex] = useState(0)
  const sensor = useLookupSensor()
  const step = STEPS[index]
  if (!step) return null
  const last = index === STEPS.length - 1
  const ready = sensor.isSuccess && step.canContinue(sensor.data)

  return (
    <Modal
      open
      wide
      onOpenChange={(open) => {
        if (!open) onDone()
      }}
      title={step.title}
      description={`Home name server · step ${String(index + 1)} of ${String(STEPS.length)}`}
      step={index + 1}
      steps={STEPS.length}
      footer={
        <>
          {index > 0 ? (
            <Button
              variant="ghost"
              className="mr-auto"
              onClick={() => {
                setIndex(index - 1)
              }}
            >
              Back
            </Button>
          ) : (
            <Button variant="ghost" className="mr-auto" onClick={onDone}>
              Close
            </Button>
          )}
          {last ? (
            <Button variant="primary" onClick={onDone}>
              Done
            </Button>
          ) : (
            <>
              {ready || index === 0 ? null : <Button onClick={onDone}>Finish later</Button>}
              <Button
                variant="primary"
                disabled={!ready}
                onClick={() => {
                  setIndex(index + 1)
                }}
              >
                Next
              </Button>
            </>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-3 text-[15px] leading-relaxed">
        {sensor.isPending ? <LoadingRows count={2} /> : null}
        {sensor.isError ? (
          <ErrorState message={sensor.error.message} onRetry={() => void sensor.refetch()} />
        ) : null}
        {sensor.isSuccess ? <StepBody step={step} status={sensor.data} /> : null}
      </div>
    </Modal>
  )
}

function StepBody({ step, status }: { step: Step; status: DnsSensorStatus }) {
  switch (step.id) {
    case 'before':
      return <Before />
    case 'turn-on':
      return <TurnOn status={status} />
    case 'router':
      return <TellRouter status={status} />
    case 'check':
      return <Check status={status} />
  }
}

function Bullets({ children }: { children: ReactNode }) {
  return <ul className="list-disc space-y-1 pl-5 text-text2">{children}</ul>
}

function Before() {
  return (
    <>
      <p>
        SpiderRed can make this PC the place where the devices at home ask for website names. It
        passes every question on and counts how often each device asked for which name.
      </p>
      <div>
        <p className="font-semibold">What it never does</p>
        <Bullets>
          <li>It never reads what a device sends or receives.</li>
          <li>It never changes an answer. It only passes it on.</li>
          <li>It sends nothing about you to the internet.</li>
        </Bullets>
      </div>
      <p>
        Please tell the people you live with. SpiderRed will count which website names their devices
        ask for. It keeps only the counts, for as long as you choose in the history settings.
      </p>
      <div>
        <p className="font-semibold">You will need</p>
        <Bullets>
          <li>SpiderRed installed with its background helper.</li>
          <li>A home network that Windows calls private.</li>
          <li>This PC switched on. When it sleeps, devices use their backup name server.</li>
          <li>Your router&apos;s settings page (or a few minutes per device).</li>
        </Bullets>
      </div>
    </>
  )
}

function TurnOn({ status }: { status: DnsSensorStatus }) {
  const settings = useSettings()
  const update = useUpdateSettings()

  if (settings.isPending) return <LoadingRows count={1} />
  if (settings.isError) {
    return <ErrorState message={settings.error.message} onRetry={() => void settings.refetch()} />
  }

  const tips = tipsFor(status).filter((tip) => tip.id !== 'router')

  return (
    <>
      {settings.data.dnsSensor ? (
        <>
          <p role="status" className="font-semibold">
            {statusSentence(status)}
          </p>
          {status.state === 'needsService' ? (
            <Notice tone="warn">
              SpiderRed&apos;s background helper is not running, so this cannot work yet. Restart
              SpiderRed. If it does not help, run the installer again. You can leave now and come
              back later.
            </Notice>
          ) : null}
          {tips.map((tip) => (
            <Notice key={tip.id} tone="warn">
              {tip.text}
            </Notice>
          ))}
        </>
      ) : (
        <>
          <p>
            This opens a way in on this PC for other devices at home. Windows may add two firewall
            rules for it. SpiderRed removes them when you turn it off.
          </p>
          <div>
            <Button
              variant="primary"
              disabled={update.isPending}
              onClick={() => {
                update.mutate({ dnsSensor: true })
              }}
            >
              Turn on the home name server
            </Button>
          </div>
        </>
      )}
      {update.isError ? (
        <Notice tone="warn" role="alert" title="We could not turn it on">
          {update.error.message}
        </Notice>
      ) : null}
    </>
  )
}

function TellRouter({ status }: { status: DnsSensorStatus }) {
  const [stuck, setStuck] = useState(false)
  const address = status.address ?? 'this PC'
  const backup = status.backup ?? "your router's address"

  return (
    <>
      <p>Now tell your router to send devices to this PC. You do this once, in the router.</p>
      <ol className="list-decimal space-y-2 pl-5">
        <li>
          Open your router&apos;s settings page in a browser.{' '}
          {status.backup === null
            ? 'Its address is often on a sticker on the router.'
            : `Your router is at ${status.backup}.`}
        </li>
        <li>
          Find the DHCP settings. Look for a line called &quot;DNS server&quot;.{' '}
          <GlossaryTip term="dhcp" />
        </li>
        <li>
          Set the first DNS server to <code className="font-mono font-semibold">{address}</code>.
          Set the second one to <code className="font-mono font-semibold">{backup}</code>, so
          devices keep working when this PC sleeps. <GlossaryTip term="backup-name-server" />
        </li>
        <li>Save. Devices pick up the change when they reconnect.</li>
      </ol>
      {status.checks.addressFromRouter !== false ? (
        <p className="text-text2">
          Also ask your router to always give this PC the same address. If the address changes,
          devices lose their first name server.
        </p>
      ) : null}
      <div>
        <LinkButton
          aria-expanded={stuck}
          onClick={() => {
            setStuck(!stuck)
          }}
        >
          {stuck ? 'Back to the router steps' : 'My router does not let me do this'}
        </LinkButton>
      </div>
      {stuck ? <ByHandGuide address={address} backup={backup} /> : null}
    </>
  )
}

function Check({ status }: { status: DnsSensorStatus }) {
  const { checks, coverage } = status

  return (
    <>
      <p role="status" className="font-semibold">
        {status.lastLookupAt
          ? `Another device asked ${timeAgo(status.lastLookupAt)}. It works.`
          : 'Waiting for another device to ask…'}
      </p>
      {status.lastLookupAt ? null : (
        <p className="text-text2">
          Devices pick up the new setting when they reconnect. Turning Wi-Fi off and on again on a
          phone is the quickest way.
        </p>
      )}
      {coverage.using.length > 0 ? (
        <div>
          <p className="font-semibold">Devices that asked</p>
          <Bullets>
            {coverage.using.map((device) => (
              <li key={device.id}>{device.name}</li>
            ))}
          </Bullets>
        </div>
      ) : null}
      <ul className="space-y-1">
        <CheckLine
          value={checks.pcUsesItself}
          yes="Your router hands out this PC as the name server."
          no="Not yet. This PC still uses another name server. Check the router steps."
        />
        <CheckLine
          value={checks.backupNameServer}
          yes="Devices have a backup name server."
          no="There is no backup name server. Add your router as the second one."
        />
      </ul>
    </>
  )
}

/** One result of a check. Nothing is said when SpiderRed cannot tell. */
function CheckLine({ value, yes, no }: { value: boolean | null; yes: string; no: string }) {
  if (value === null) return null
  return (
    <li className="flex gap-2">
      <span aria-hidden="true">{value ? '✓' : '•'}</span>
      <span className={value ? '' : 'text-text2'}>{value ? yes : no}</span>
    </li>
  )
}

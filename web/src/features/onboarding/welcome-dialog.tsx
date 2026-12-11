import { useState, type ReactNode } from 'react'

import { Button } from '@/components/kit/button'
import { OnOffSwitch } from '@/components/kit/controls'
import { Icon } from '@/components/kit/icon'
import { Notice } from '@/components/kit/messages'
import { Modal } from '@/components/kit/modal'
import { ErrorState, LoadingRows } from '@/components/kit/states'
import { useSettings, useUpdateSettings } from '@/features/settings/use-settings'

/** The short tour for people who are new to SpiderRed. `onOpenChange(false)` closes it. */
export function WelcomeDialog({
  open,
  onOpenChange,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  // Mounted again each time the tour opens, so it starts at step 1.
  if (!open) return null
  return (
    <WelcomeSteps
      onClose={() => {
        onOpenChange(false)
      }}
    />
  )
}

interface Step {
  title: string
  body: ReactNode
}

const STEPS: Step[] = [
  { title: 'Welcome to SpiderRed', body: <WhatItDoes /> },
  { title: 'What it never does', body: <WhatItNeverDoes /> },
  { title: 'Three first choices', body: <Choices /> },
  { title: 'Where things are', body: <WhereThingsAre /> },
]

function WelcomeSteps({ onClose }: { onClose: () => void }) {
  const [index, setIndex] = useState(0)
  const step = STEPS[index]
  if (!step) return null
  const last = index === STEPS.length - 1

  return (
    <Modal
      open
      onOpenChange={(open) => {
        if (!open) onClose()
      }}
      title={step.title}
      step={index + 1}
      steps={STEPS.length}
      footer={
        <>
          {last ? null : (
            <Button variant="ghost" onClick={onClose} className="mr-auto">
              Skip
            </Button>
          )}
          {index > 0 ? (
            <Button
              onClick={() => {
                setIndex(index - 1)
              }}
            >
              Back
            </Button>
          ) : null}
          <Button
            variant="primary"
            onClick={() => {
              if (last) onClose()
              else setIndex(index + 1)
            }}
          >
            {last ? 'Start using SpiderRed' : 'Next'}
          </Button>
        </>
      }
    >
      {step.body}
    </Modal>
  )
}

function Points({ items }: { items: string[] }) {
  return (
    <ul className="m-0 flex list-none flex-col gap-2.5 p-0">
      {items.map((item) => (
        <li key={item} className="flex items-start gap-3 leading-snug">
          <Icon name="check" size={18} className="mt-0.5 shrink-0 text-brand-text" />
          {item}
        </li>
      ))}
    </ul>
  )
}

function WhatItDoes() {
  return (
    <>
      <p className="leading-relaxed text-text2">
        SpiderRed shows you, in plain words, what is happening on your home network.
      </p>
      <Points
        items={[
          'Which devices are at home, and which are new',
          'Which programs on this PC use the internet, and how much',
          'How fast and how healthy your connection is',
          'What happened in the past',
        ]}
      />
    </>
  )
}

function WhatItNeverDoes() {
  return (
    <>
      <p className="leading-relaxed text-text2">
        Everything stays on this PC. No account, no cloud.
      </p>
      <Points
        items={[
          'It never reads what you send or receive. It only sees who talked to whom',
          'It never sends anything about you. Once a day it asks GitHub whether a newer version exists, and you can turn that off in Settings',
          'It never blocks anything unless a Windows administrator asks',
          'Use it only on a network you own or look after, and tell the people you live with. It can show which of their devices are online',
        ]}
      />
    </>
  )
}

function Choices() {
  const settings = useSettings()
  const update = useUpdateSettings()

  if (settings.isPending) return <LoadingRows count={3} />
  if (settings.isError) {
    return <ErrorState message={settings.error.message} onRetry={() => void settings.refetch()} />
  }

  const saved = settings.data
  // While a change is being saved, show the new choice right away.
  const pending = update.isPending ? update.variables : undefined
  const value = {
    discoveryEnabled: pending?.discoveryEnabled ?? saved.discoveryEnabled,
    notifyNewDevices: pending?.notifyNewDevices ?? saved.notifyNewDevices,
    weeklyDigest: pending?.weeklyDigest ?? saved.weeklyDigest,
  }

  return (
    <>
      <p className="leading-relaxed text-text2">You can change these any time in Settings.</p>
      <div className="flex flex-col divide-y divide-border">
        <Choice
          label="Search my network"
          checked={value.discoveryEnabled}
          disabled={update.isPending}
          onChange={(checked) => {
            update.mutate({ discoveryEnabled: checked })
          }}
        >
          SpiderRed asks every address at home who is there, so you see all your devices. The
          messages stay inside your home. This is on from the start.
        </Choice>
        <Choice
          label="Tell me about new devices"
          checked={value.notifyNewDevices}
          disabled={update.isPending}
          onChange={(checked) => {
            update.mutate({ notifyNewDevices: checked })
          }}
        >
          Windows shows a note when a device you have not seen before joins your network.
        </Choice>
        <Choice
          label="Send me a weekly summary"
          checked={value.weeklyDigest}
          disabled={update.isPending}
          onChange={(checked) => {
            update.mutate({ weeklyDigest: checked })
          }}
        >
          Once a week, Windows shows a short note about your network.
        </Choice>
      </div>
      {update.isError ? (
        <Notice tone="warn" role="alert" title="We could not save this">
          {update.error.message}
        </Notice>
      ) : null}
    </>
  )
}

function Choice({
  label,
  checked,
  disabled,
  onChange,
  children,
}: {
  label: string
  checked: boolean
  disabled: boolean
  onChange: (checked: boolean) => void
  children: ReactNode
}) {
  return (
    <div className="flex items-start justify-between gap-4 py-3.5 first:pt-0 last:pb-0">
      <div className="min-w-0">
        <p className="font-semibold">{label}</p>
        <p className="mt-0.5 text-sm leading-relaxed text-muted-foreground">{children}</p>
      </div>
      <OnOffSwitch checked={checked} disabled={disabled} onCheckedChange={onChange} label={label} />
    </div>
  )
}

const PLACES: { name: string; what: string }[] = [
  { name: 'Home', what: 'your week, and how this PC is connected.' },
  { name: 'Devices', what: 'everything on your network. You can give devices names.' },
  { name: 'Programs', what: 'which programs on this PC use the internet right now.' },
  { name: 'Speed and quality', what: 'how fast and how steady your connection is.' },
  { name: 'Live feed', what: 'what is happening right now, line by line. Nothing is saved.' },
  { name: 'The past', what: 'how much data was used before, and who was home.' },
  { name: 'Blocking', what: 'ways to stop a program, a device or a website. You can undo them.' },
  { name: 'Learn', what: 'the words you see, explained. You can see this tour again there.' },
  { name: 'Settings', what: 'alerts, history, updates and your router.' },
]

function WhereThingsAre() {
  return (
    <>
      <p className="leading-relaxed text-text2">
        The menu on the left has everything. The bar at the bottom shows speed, devices and alerts
        at a glance.
      </p>
      <ul className="m-0 flex list-none flex-col gap-1.5 p-0 text-sm">
        {PLACES.map((place) => (
          <li key={place.name}>
            <span className="font-semibold">{place.name}</span>
            <span className="text-muted-foreground"> shows {place.what}</span>
          </li>
        ))}
      </ul>
      <Points
        items={[
          'Closing the window keeps SpiderRed running in the tray, next to the clock',
          'The sun and moon button at the bottom switches between light and dark',
        ]}
      />
    </>
  )
}

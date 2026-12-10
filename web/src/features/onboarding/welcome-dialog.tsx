import { useState, type ReactNode } from 'react'

import { ErrorState, LoadingRows } from '@/components/layout/state-views'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Label } from '@/components/ui/label'
import { Switch } from '@/components/ui/switch'
import { useSettings, useUpdateSettings } from '@/features/settings/use-settings'

/** The short tour for people who are new to SpiderRed. `onOpenChange(false)` closes it. */
export function WelcomeDialog({
  open,
  onOpenChange,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        {/* Mounted again each time the dialog opens, so the tour starts at step 1. */}
        <WelcomeSteps
          onDone={() => {
            onOpenChange(false)
          }}
        />
      </DialogContent>
    </Dialog>
  )
}

interface Step {
  title: string
  body: ReactNode
}

const STEPS: Step[] = [
  { title: 'Welcome to SpiderRed', body: <WhatItDoes /> },
  { title: 'Use it on your own network', body: <OwnNetwork /> },
  { title: 'Your choices', body: <Choices /> },
  { title: 'Where to find things', body: <WhereThingsAre /> },
]

function WelcomeSteps({ onDone }: { onDone: () => void }) {
  const [index, setIndex] = useState(0)
  const step = STEPS[index]
  if (!step) return null
  const last = index === STEPS.length - 1

  return (
    <>
      <DialogHeader>
        <DialogTitle>{step.title}</DialogTitle>
        <DialogDescription>
          Step {index + 1} of {STEPS.length}
        </DialogDescription>
      </DialogHeader>
      <div className="space-y-3 text-sm">{step.body}</div>
      <DialogFooter>
        {index > 0 ? (
          <Button
            variant="outline"
            onClick={() => {
              setIndex(index - 1)
            }}
          >
            Back
          </Button>
        ) : null}
        {last ? (
          <Button onClick={onDone}>Start using SpiderRed</Button>
        ) : (
          <Button
            onClick={() => {
              setIndex(index + 1)
            }}
          >
            Next
          </Button>
        )}
      </DialogFooter>
    </>
  )
}

function WhatItDoes() {
  return (
    <>
      <p>SpiderRed shows you what happens on your home network, in plain words.</p>
      <div>
        <p className="font-medium">What it does</p>
        <ul className="mt-1 list-disc space-y-1 pl-5 text-muted-foreground">
          <li>It lists the devices on your network.</li>
          <li>It shows which programs on this PC use the internet.</li>
          <li>It keeps a history of how much data was used, and sums up your week.</li>
          <li>
            It can stop a program on this PC from using the network, but only when a Windows
            administrator asks. You can watch first, pause, and undo.
          </li>
        </ul>
      </div>
      <div>
        <p className="font-medium">What it never does</p>
        <ul className="mt-1 list-disc space-y-1 pl-5 text-muted-foreground">
          <li>It never reads what you send or receive. It only sees who talked to whom.</li>
          <li>
            It keeps everything on this PC. Once a day it asks GitHub whether a newer version
            exists, and sends nothing about you. You can turn that off in Settings.
          </li>
          <li>It never blocks anything by itself. Without a rule from you, nothing is stopped.</li>
        </ul>
      </div>
    </>
  )
}

function OwnNetwork() {
  return (
    <>
      <p>
        SpiderRed is for networks that you own or look after, like the one at your home. Please do
        not use it on a network that belongs to someone else.
      </p>
      <p className="text-muted-foreground">
        If other people live with you, it is kind to tell them. SpiderRed can show which of their
        devices are online and how much data they use.
      </p>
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
      <p>
        You can change these any time. Search my network is on the Devices page. The others are in
        Settings.
      </p>
      <Choice
        id="welcome-search"
        label="Search my network"
        checked={value.discoveryEnabled}
        disabled={update.isPending}
        onChange={(checked) => {
          update.mutate({ discoveryEnabled: checked })
        }}
      >
        SpiderRed asks every address at home who is there, so you see all your devices. The messages
        stay inside your home. This is on from the start. Turn it off here if you do not want it.
      </Choice>
      <Choice
        id="welcome-notify"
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
        id="welcome-digest"
        label="Send me a weekly summary"
        checked={value.weeklyDigest}
        disabled={update.isPending}
        onChange={(checked) => {
          update.mutate({ weeklyDigest: checked })
        }}
      >
        Once a week, Windows shows a short note about your network.
      </Choice>
      {update.isError ? (
        <Alert variant="destructive">
          <AlertTitle>We could not save this</AlertTitle>
          <AlertDescription>{update.error.message}</AlertDescription>
        </Alert>
      ) : null}
    </>
  )
}

function Choice({
  id,
  label,
  checked,
  disabled,
  onChange,
  children,
}: {
  id: string
  label: string
  checked: boolean
  disabled: boolean
  onChange: (checked: boolean) => void
  children: ReactNode
}) {
  return (
    <div className="flex items-start justify-between gap-4">
      <div className="space-y-0.5">
        <Label htmlFor={id} className="text-sm">
          {label}
        </Label>
        <p className="text-muted-foreground">{children}</p>
      </div>
      <Switch id={id} checked={checked} disabled={disabled} onCheckedChange={onChange} />
    </div>
  )
}

const PLACES: { name: string; what: string }[] = [
  { name: 'Home', what: 'your week, and how this PC is connected.' },
  { name: 'Devices', what: 'everything on your network. You can give devices names.' },
  {
    name: 'Usage',
    what: 'which programs use the internet now, and how much data was used before.',
  },
  {
    name: 'Live',
    what: 'what is happening on your network right now, line by line. Nothing is saved.',
  },
  { name: 'Protection', what: 'ways to stop a program, a device or a website. You can undo them.' },
  { name: 'Settings', what: 'alerts, updates and your router.' },
  { name: 'Help', what: 'the words you see, explained. You can see this tour again there.' },
]

function WhereThingsAre() {
  return (
    <>
      <ul className="space-y-1">
        {PLACES.map((place) => (
          <li key={place.name}>
            <span className="font-medium">{place.name}</span>
            <span className="text-muted-foreground"> shows {place.what}</span>
          </li>
        ))}
      </ul>
      <p className="text-muted-foreground">
        When you close the window, SpiderRed keeps watching from the tray, near the clock.
      </p>
    </>
  )
}

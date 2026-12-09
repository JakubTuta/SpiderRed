import { useState, type SyntheticEvent } from 'react'

import type { Device } from '@/api/generated/Device'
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
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { timeAgo } from '@/lib/format'

import { useDevices, useMergeDevice } from './use-devices'

/** A button that opens a list of the other devices, to say that one of them is this device too. */
export function MergeDeviceDialog({ device }: { device: Device }) {
  const [open, setOpen] = useState(false)
  const [otherId, setOtherId] = useState('')
  const [confirming, setConfirming] = useState(false)
  const devices = useDevices()
  const merge = useMergeDevice()

  const candidates = mergeCandidates(devices.data ?? [], device)
  const other = candidates.find((candidate) => String(candidate.id) === otherId)

  const handleOpenChange = (next: boolean) => {
    if (next) {
      setOtherId('')
      setConfirming(false)
      merge.reset()
    }
    setOpen(next)
  }

  const handleSubmit = (event: SyntheticEvent) => {
    event.preventDefault()
    if (other === undefined || !confirming) return
    merge.mutate(
      { keepId: device.id, otherId: other.id },
      {
        onSuccess: () => {
          setOpen(false)
        },
      },
    )
  }

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogTrigger asChild>
        <Button variant="outline" size="sm" aria-label={`Same device as… (${device.name})`}>
          Same device as…
        </Button>
      </DialogTrigger>
      <DialogContent>
        <form onSubmit={handleSubmit} className="space-y-4">
          {confirming && other !== undefined ? (
            <>
              <DialogHeader>
                <DialogTitle>Combine these two?</DialogTitle>
                <DialogDescription>
                  SpiderRed will list them as one device, with the history of both. You cannot undo
                  this yet.
                </DialogDescription>
              </DialogHeader>
              <ul className="space-y-3">
                {[device, other].map((entry) => (
                  <li key={entry.id} className="rounded-md border p-3">
                    <p className="font-medium">{entry.name}</p>
                    <DeviceFacts device={entry} />
                  </li>
                ))}
              </ul>
            </>
          ) : (
            <>
              <DialogHeader>
                <DialogTitle>Is this the same device?</DialogTitle>
                <DialogDescription>
                  Some phones and laptops change their hardware address on purpose, so one device
                  can be listed twice. Pick the entry that is also {device.name}. You will see both
                  before anything is combined.
                </DialogDescription>
              </DialogHeader>

              {candidates.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                  There are no other devices to combine this one with.
                </p>
              ) : (
                <RadioGroup
                  value={otherId}
                  onValueChange={setOtherId}
                  aria-label="Other devices"
                  className="max-h-72 overflow-y-auto"
                >
                  {candidates.map((candidate) => (
                    <div key={candidate.id} className="flex items-start gap-3">
                      <RadioGroupItem
                        value={String(candidate.id)}
                        id={`merge-${device.id}-${candidate.id}`}
                        className="mt-1"
                      />
                      <Label
                        htmlFor={`merge-${device.id}-${candidate.id}`}
                        className="flex-col items-start gap-0 font-normal"
                      >
                        <span className="font-medium">{candidate.name}</span>
                        <DeviceFacts device={candidate} />
                      </Label>
                    </div>
                  ))}
                </RadioGroup>
              )}
            </>
          )}

          {merge.isError ? (
            <p role="alert" className="text-sm text-destructive">
              {merge.error.message}
            </p>
          ) : null}
          <DialogFooter>
            {confirming ? (
              <>
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => {
                    setConfirming(false)
                    merge.reset()
                  }}
                >
                  Back
                </Button>
                <Button type="submit" disabled={merge.isPending}>
                  Yes, combine
                </Button>
              </>
            ) : (
              <Button
                type="button"
                disabled={other === undefined}
                onClick={() => {
                  setConfirming(true)
                }}
              >
                Combine…
              </Button>
            )}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

/** What tells two entries apart: who made it, when it was seen, its addresses. */
function DeviceFacts({ device }: { device: Device }) {
  const seen = device.online ? 'Online now' : `Last seen ${timeAgo(device.lastSeen)}`
  const made = device.vendor === null ? seen : `Made by ${device.vendor} · ${seen}`
  return (
    <span className="block text-xs break-all text-muted-foreground">
      {made}
      <br />
      {device.ips.length > 0 ? device.ips.join(', ') : 'No address known'}
      {device.usesPrivateAddress ? ' · Private address' : ''}
      <br />
      Hardware address: {device.mac}
    </span>
  )
}

/** The devices this one could be the same as: devices with a private address come first. */
function mergeCandidates(devices: Device[], device: Device): Device[] {
  return devices
    .filter((other) => other.id !== device.id && !other.isRouter && !other.isThisPc)
    .sort((a, b) => Number(b.usesPrivateAddress) - Number(a.usesPrivateAddress))
}

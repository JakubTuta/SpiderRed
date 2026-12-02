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

import { useDevices, useMergeDevice } from './use-devices'

/** A button that opens a list of the other devices, to say that one of them is this device too. */
export function MergeDeviceDialog({ device }: { device: Device }) {
  const [open, setOpen] = useState(false)
  const [otherId, setOtherId] = useState('')
  const devices = useDevices()
  const merge = useMergeDevice()

  const candidates = mergeCandidates(devices.data ?? [], device)

  const handleOpenChange = (next: boolean) => {
    if (next) {
      setOtherId('')
      merge.reset()
    }
    setOpen(next)
  }

  const handleSubmit = (event: SyntheticEvent) => {
    event.preventDefault()
    if (otherId === '') return
    merge.mutate(
      { keepId: device.id, otherId: Number(otherId) },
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
        <Button variant="outline" size="sm" aria-label={`Merge ${device.name} with another device`}>
          Same device as…
        </Button>
      </DialogTrigger>
      <DialogContent>
        <form onSubmit={handleSubmit} className="space-y-4">
          <DialogHeader>
            <DialogTitle>Is this the same device?</DialogTitle>
            <DialogDescription>
              Some phones and laptops change their hardware address on purpose, so one device can be
              listed twice. Pick the entry that is also {device.name}. SpiderRed will combine them.
              You cannot undo this yet.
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
                    <span className="text-xs break-all text-muted-foreground">
                      {candidate.ips.length > 0 ? candidate.ips.join(', ') : 'No address known'}
                      {candidate.usesPrivateAddress ? ' · Private address' : ''}
                    </span>
                  </Label>
                </div>
              ))}
            </RadioGroup>
          )}

          {merge.isError ? (
            <p role="alert" className="text-sm text-destructive">
              {merge.error.message}
            </p>
          ) : null}
          <DialogFooter>
            <Button type="submit" disabled={otherId === '' || merge.isPending}>
              Combine
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

/** The devices this one could be the same as: devices with a private address come first. */
function mergeCandidates(devices: Device[], device: Device): Device[] {
  return devices
    .filter((other) => other.id !== device.id && !other.isRouter && !other.isThisPc)
    .sort((a, b) => Number(b.usesPrivateAddress) - Number(a.usesPrivateAddress))
}

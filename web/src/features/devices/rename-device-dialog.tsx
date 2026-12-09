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
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'

import { useRenameDevice } from './use-devices'

/** A button that opens a small form for naming a device. */
export function RenameDeviceDialog({ device }: { device: Device }) {
  const [open, setOpen] = useState(false)
  const [name, setName] = useState('')
  const rename = useRenameDevice()

  const handleOpenChange = (next: boolean) => {
    if (next) {
      setName(device.userName ?? '')
      rename.reset()
    }
    setOpen(next)
  }

  const save = (newName: string | null) => {
    rename.mutate(
      { id: device.id, name: newName },
      {
        onSuccess: () => {
          setOpen(false)
        },
      },
    )
  }

  const handleSubmit = (event: SyntheticEvent) => {
    event.preventDefault()
    const trimmed = name.trim()
    save(trimmed === '' ? null : trimmed)
  }

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogTrigger asChild>
        <Button variant="outline" size="sm" aria-label={`Rename ${device.name}`}>
          Rename
        </Button>
      </DialogTrigger>
      <DialogContent>
        <form onSubmit={handleSubmit} className="space-y-4">
          <DialogHeader>
            <DialogTitle>Name this device</DialogTitle>
            <DialogDescription>
              Pick a name you will recognise, like "Living room TV". Only you can see it, and it is
              saved on this PC.
            </DialogDescription>
          </DialogHeader>
          <div className="space-y-2">
            <Label htmlFor={`device-name-${device.id}`}>Device name</Label>
            <Input
              id={`device-name-${device.id}`}
              value={name}
              maxLength={64}
              autoComplete="off"
              onChange={(event) => {
                setName(event.target.value)
              }}
            />
            {rename.isError ? (
              <p role="alert" className="text-sm text-destructive">
                {rename.error.message}
              </p>
            ) : null}
          </div>
          <DialogFooter>
            {device.userName ? (
              <Button
                type="button"
                variant="ghost"
                disabled={rename.isPending}
                onClick={() => {
                  save(null)
                }}
              >
                Remove name
              </Button>
            ) : null}
            <Button type="submit" disabled={rename.isPending}>
              Save
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

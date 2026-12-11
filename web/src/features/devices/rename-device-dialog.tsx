import { useState, type SyntheticEvent } from 'react'

import type { Device } from '@/api/generated/Device'
import { Button } from '@/components/kit/button'
import { TextField } from '@/components/kit/controls'
import { Modal } from '@/components/kit/modal'

import { useRenameDevice } from './use-devices'

/** The longest name the server keeps. */
export const NAME_MAX = 64

/** The text to save from what was typed: nothing at all means "use the device's own name". */
export function nameToSave(typed: string): string | null {
  const trimmed = typed.trim()
  return trimmed === '' ? null : trimmed
}

/** A window for naming a device. It starts with the name the person gave before. */
export function RenameDeviceDialog({
  device,
  open,
  onOpenChange,
}: {
  device: Device
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  return (
    <Modal
      open={open}
      onOpenChange={onOpenChange}
      title="Name this device"
      description={`Pick a name you will recognise, like "Living room TV". Only you can see it, and it is saved on this PC.`}
    >
      {open ? (
        <RenameForm
          device={device}
          onDone={() => {
            onOpenChange(false)
          }}
        />
      ) : null}
    </Modal>
  )
}

function RenameForm({ device, onDone }: { device: Device; onDone: () => void }) {
  const [name, setName] = useState(device.userName ?? '')
  const rename = useRenameDevice()

  const save = (newName: string | null) => {
    rename.mutate({ id: device.id, name: newName }, { onSuccess: onDone })
  }

  const submit = (event: SyntheticEvent) => {
    event.preventDefault()
    save(nameToSave(name))
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <div className="flex flex-col gap-2">
        <label htmlFor={`device-name-${String(device.id)}`} className="text-sm font-semibold">
          Device name
        </label>
        <TextField
          id={`device-name-${String(device.id)}`}
          value={name}
          maxLength={NAME_MAX}
          autoComplete="off"
          onChange={(event) => {
            setName(event.target.value)
          }}
        />
        {rename.isError ? (
          <p role="alert" className="text-sm text-warn">
            {rename.error.message}
          </p>
        ) : null}
      </div>
      <div className="flex flex-wrap justify-end gap-3">
        {device.userName === null ? null : (
          <Button
            variant="ghost"
            disabled={rename.isPending}
            onClick={() => {
              save(null)
            }}
          >
            Use the device&apos;s own name
          </Button>
        )}
        <Button type="submit" variant="primary" disabled={rename.isPending}>
          Save
        </Button>
      </div>
    </form>
  )
}

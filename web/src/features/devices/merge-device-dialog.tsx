import { useState } from 'react'

import { ApiError, PROBLEM } from '@/api/client'
import type { Device } from '@/api/generated/Device'
import { Button } from '@/components/kit/button'
import { Notice } from '@/components/kit/messages'
import { Modal } from '@/components/kit/modal'
import { timeAgo } from '@/lib/format'
import { cn } from '@/lib/utils'

import { useDevices, useMergeDevice } from './use-devices'

/** The devices this one could be the same as: devices with a private address come first. */
export function mergeCandidates(devices: readonly Device[], device: Device): Device[] {
  return devices
    .filter((other) => other.id !== device.id && !other.isRouter && !other.isThisPc)
    .sort((a, b) => Number(b.usesPrivateAddress) - Number(a.usesPrivateAddress))
}

/** A window for saying that one of the other devices is the same device as this one. */
export function MergeDeviceDialog({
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
      title="Is this the same device?"
      description={`Some phones and laptops change their hardware address on purpose, so one device can be listed twice. Pick the entry that is also ${device.name}. You will see both before anything is combined.`}
    >
      {open ? (
        <MergeForm
          device={device}
          onDone={() => {
            onOpenChange(false)
          }}
        />
      ) : null}
    </Modal>
  )
}

function MergeForm({ device, onDone }: { device: Device; onDone: () => void }) {
  const [otherId, setOtherId] = useState<number | null>(null)
  const [confirming, setConfirming] = useState(false)
  const devices = useDevices()
  const merge = useMergeDevice()

  const candidates = mergeCandidates(devices.data ?? [], device)
  const other = candidates.find((candidate) => candidate.id === otherId)

  const combine = () => {
    if (other === undefined) return
    merge.mutate({ keepId: device.id, otherId: other.id }, { onSuccess: onDone })
  }

  const needsAdmin = merge.error instanceof ApiError && merge.error.type === PROBLEM.needsAdmin

  return (
    <div className="flex flex-col gap-4">
      {confirming && other !== undefined ? (
        <>
          <Notice tone="warn" title="Combine these two?">
            SpiderRed will list them as one device, with the history of both. You cannot undo this
            yet.
          </Notice>
          <ul className="flex flex-col gap-3">
            {[device, other].map((entry) => (
              <li key={entry.id} className="rounded-2xl border border-border p-4">
                <p className="font-semibold">{entry.name}</p>
                <DeviceFacts device={entry} />
              </li>
            ))}
          </ul>
        </>
      ) : candidates.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          There are no other devices to combine this one with.
        </p>
      ) : (
        <fieldset className="flex max-h-72 flex-col gap-2 overflow-y-auto">
          <legend className="sr-only">Other devices</legend>
          {candidates.map((candidate) => (
            <label
              key={candidate.id}
              className={cn(
                'flex cursor-pointer items-start gap-3 rounded-2xl border-[1.5px] border-border px-4 py-3 hover:bg-hover',
                candidate.id === otherId && 'border-brand-text bg-brand-tint',
              )}
            >
              <input
                type="radio"
                name={`merge-${String(device.id)}`}
                className="mt-1 accent-[var(--brand-text)]"
                checked={candidate.id === otherId}
                onChange={() => {
                  setOtherId(candidate.id)
                }}
              />
              <span className="min-w-0">
                <span className="block font-semibold">{candidate.name}</span>
                <DeviceFacts device={candidate} />
              </span>
            </label>
          ))}
        </fieldset>
      )}

      {merge.isError ? (
        <Notice
          tone="warn"
          role="alert"
          title={needsAdmin ? 'Only a Windows administrator can do this' : undefined}
        >
          {merge.error.message}
        </Notice>
      ) : null}

      <div className="flex flex-wrap justify-end gap-3">
        {confirming ? (
          <>
            <Button
              onClick={() => {
                setConfirming(false)
                merge.reset()
              }}
            >
              Back
            </Button>
            <Button variant="primary" disabled={merge.isPending} onClick={combine}>
              Yes, combine
            </Button>
          </>
        ) : (
          <Button
            variant="primary"
            disabled={other === undefined}
            onClick={() => {
              setConfirming(true)
            }}
          >
            Combine…
          </Button>
        )}
      </div>
    </div>
  )
}

/** What tells two entries apart: who made it, when it was seen, its addresses. */
function DeviceFacts({ device }: { device: Device }) {
  const seen = device.online ? 'Online now' : `Last seen ${timeAgo(device.lastSeen)}`
  const made = device.vendor === null ? seen : `Made by ${device.vendor} · ${seen}`
  return (
    <span className="mt-0.5 block text-[13px] break-all text-muted-foreground">
      {made}
      <br />
      {device.ips.length > 0 ? device.ips.join(', ') : 'No address known'}
      {device.usesPrivateAddress ? ' · Private address' : ''}
      <br />
      Hardware address: {device.mac}
    </span>
  )
}
